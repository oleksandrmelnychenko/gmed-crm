use super::*;

#[derive(Deserialize, Serialize, Default, Clone)]
pub(super) struct DocumentBindingOverrides {
    pub(super) party_address_supplement: Option<String>,
    pub(super) party_street: Option<String>,
    pub(super) party_zip: Option<String>,
    pub(super) party_city: Option<String>,
    pub(super) party_country: Option<String>,
    pub(super) party_email: Option<String>,
    pub(super) party_phone: Option<String>,
    pub(super) payer_name: Option<String>,
    pub(super) payer_salutation: Option<String>,
    pub(super) payer_birth_date: Option<NaiveDate>,
    pub(super) payer_address_supplement: Option<String>,
    pub(super) payer_street: Option<String>,
    pub(super) payer_zip: Option<String>,
    pub(super) payer_city: Option<String>,
    pub(super) payer_country: Option<String>,
    pub(super) payer_email: Option<String>,
    pub(super) bank_holder: Option<String>,
    pub(super) bank_name: Option<String>,
    pub(super) bank_swift: Option<String>,
    pub(super) bank_iban: Option<String>,
    pub(super) contract_date: Option<NaiveDate>,
    pub(super) order_number: Option<String>,
    pub(super) order_sequence: Option<i64>,
    pub(super) order_date: Option<NaiveDate>,
    pub(super) quote_number: Option<String>,
    pub(super) doc_id: Option<String>,
    pub(super) sign_place: Option<String>,
    pub(super) sign_date: Option<NaiveDate>,
    pub(super) party_sign_place: Option<String>,
    pub(super) party_sign_date: Option<NaiveDate>,
    pub(super) agency_sign_place: Option<String>,
    pub(super) agency_sign_date: Option<NaiveDate>,
    pub(super) payer_sign_place: Option<String>,
    pub(super) payer_sign_date: Option<NaiveDate>,
    pub(super) cost_threshold: Option<String>,
    pub(super) order_components: Option<String>,
    pub(super) examination_purpose: Option<String>,
    pub(super) treatment_purpose: Option<String>,
    pub(super) specialties: Option<String>,
    pub(super) period_from: Option<NaiveDate>,
    pub(super) period_to: Option<NaiveDate>,
    pub(super) estimate_total: Option<String>,
    #[serde(default)]
    pub(super) service_lines: Vec<ServiceLineInput>,
    pub(super) passport_number: Option<String>,
    pub(super) passport_valid_until: Option<NaiveDate>,
    #[serde(default)]
    pub(super) clinics: Vec<ClinicInput>,
    pub(super) examination_weeks: Option<String>,
    pub(super) continuation_statement: Option<String>,
    pub(super) recipient_block: Option<String>,
    pub(super) contact_phones: Option<String>,
    pub(super) kt1: Option<String>,
    pub(super) kt2: Option<String>,
    pub(super) cost_code: Option<String>,
    pub(super) child_name: Option<String>,
    pub(super) child_birth_date: Option<NaiveDate>,
    pub(super) child_address: Option<String>,
    pub(super) guardian_name: Option<String>,
    pub(super) guardian_label: Option<String>,
    pub(super) guardian_birth_date: Option<NaiveDate>,
    pub(super) guardian_address: Option<String>,
    pub(super) guardian2_name: Option<String>,
    pub(super) guardian2_label: Option<String>,
    pub(super) guardian2_birth_date: Option<NaiveDate>,
    pub(super) extra_release_recipients: Option<String>,
    #[serde(default)]
    pub(super) aml_enhanced_due_diligence: Option<AmlEnhancedDueDiligenceBindings>,
    #[serde(default)]
    pub(super) gwg_identification: Option<GwgIdentificationBindings>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct GwgIdentificationBindings {
    pub(super) subject: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GwgSheetSubject {
    ContractPartner,
    Payer,
    Representative(Uuid),
}

pub(super) fn gwg_sheet_refusal(code: &str, message: &str) -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": code, "code": code, "message": message })),
    )
        .into_response()
}

impl GwgSheetSubject {
    #[allow(clippy::result_large_err)]
    pub(super) fn parse(subject: Option<&str>) -> Result<Self, axum::response::Response> {
        let subject = subject.map(str::trim).unwrap_or_default();
        if subject == "payer" {
            return Ok(Self::Payer);
        }
        if subject.starts_with("representative") {
            return crate::routes::lead_representatives::subject_representative(subject)
                .map(Self::Representative)
                .ok_or_else(|| {
                    gwg_sheet_refusal(
                        "representative_sheet_not_available",
                        "This sheet is generated for a person who acts for the lead",
                    )
                });
        }
        Ok(Self::ContractPartner)
    }
}

#[derive(Default, Clone)]
pub(super) struct GwgSheetActingPerson {
    pub(super) role: &'static str,
    pub(super) legal_guardian: bool,
    pub(super) name: String,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) address: Option<String>,
    pub(super) identity_document: Option<String>,
    pub(super) identity_document_valid_until: Option<NaiveDate>,
    pub(super) identity_document_on_file: bool,
    pub(super) authority_on_file: bool,
}

pub(super) fn gwg_adult_acting_role(legal_guardian: bool) -> &'static str {
    if legal_guardian {
        "Rechtliche/r Betreuer/in"
    } else {
        "Bevollmächtigte/r Vertreter/in"
    }
}

pub(super) fn gwg_other_representatives(
    representation: &crate::routes::lead_representatives::Representation,
    person_id: Uuid,
    acts_for_adult: bool,
) -> Vec<String> {
    representation
        .representatives
        .iter()
        .filter(|other| other.id != person_id && other.slot.is_some())
        .filter(|other| !other.name().is_empty())
        .map(|other| {
            if acts_for_adult {
                format!(
                    "{} ({})",
                    other.name(),
                    gwg_adult_acting_role(
                        other.role == crate::routes::lead_representatives::ROLE_LEGAL_GUARDIAN
                    )
                )
            } else {
                other.name()
            }
        })
        .collect()
}

#[derive(Debug, Default, Clone)]
pub(super) struct GwgPaymentRoute {
    pub(super) method: Option<String>,
    pub(super) details: Option<String>,
    pub(super) account_country: Option<String>,
    pub(super) account_holder: Option<String>,
    pub(super) bank_name: Option<String>,
    pub(super) via_third_party: Option<bool>,
    pub(super) via_third_party_details: Option<String>,
    pub(super) flags: Vec<&'static str>,
    pub(super) answered_by_payer: bool,
}

impl GwgPaymentRoute {
    pub(super) fn label(&self) -> &'static str {
        if self.answered_by_payer {
            "Angaben zum Zahlungsweg (Angaben der zahlenden Person)"
        } else {
            "Angaben zum Zahlungsweg (Patientenformular, Abschnitt „Rechnung und Zahlung“)"
        }
    }

    pub(super) fn from_declaration(declaration: &crate::routes::lead_payer::Declaration) -> Self {
        Self {
            answered_by_payer: false,
            method: declaration.payment_method.clone(),
            details: declaration.payment_method_details.clone(),
            account_country: declaration.account_country.clone(),
            account_holder: declaration.account_holder.clone(),
            bank_name: declaration.bank_name.clone(),
            via_third_party: declaration.via_third_party,
            via_third_party_details: declaration.via_third_party_details.clone(),
            flags: declaration.payment_route_flags(),
        }
    }

    pub(super) fn line(&self) -> String {
        let method = self.method.as_deref().map(|method| match method {
            "bank_transfer" => "Überweisung".to_string(),
            "card" => "Kartenzahlung".to_string(),
            "cash" => "Barzahlung".to_string(),
            "crypto" => "Kryptowährung".to_string(),
            "other" => match self.details.as_deref().map(str::trim) {
                Some(details) if !details.is_empty() => {
                    format!("Sonstiger Zahlungsweg: {details}")
                }
                _ => "Sonstiger Zahlungsweg".to_string(),
            },
            other => other.to_string(),
        });
        let value = |label: &str, value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| format!("{label}{value}"))
        };
        let parts = [
            method,
            self.account_country
                .as_deref()
                .map(|code| format!("Konto in {}", german_document_country(code))),
            value("Kontoinhaber/in: ", self.account_holder.as_deref()),
            value("Bank: ", self.bank_name.as_deref()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        if parts.is_empty() {
            "keine Angabe".to_string()
        } else {
            parts.join(" · ")
        }
    }

    pub(super) fn third_party_line(&self) -> String {
        match self.via_third_party {
            Some(true) => match self.via_third_party_details.as_deref().map(str::trim) {
                Some(details) if !details.is_empty() => format!("ja – {details}"),
                _ => "ja".to_string(),
            },
            Some(false) => "nein".to_string(),
            None => "keine Angabe".to_string(),
        }
    }

    pub(super) fn hint(&self) -> Option<String> {
        let labels = self
            .flags
            .iter()
            .map(|flag| match *flag {
                "cash_payment" => "Barzahlung",
                "crypto_payment" => "Kryptowährung",
                "other_method" => "sonstiger Zahlungsweg",
                "third_party_payment" => "Zahlung über Dritte",
                other => other,
            })
            .collect::<Vec<_>>();
        (!labels.is_empty()).then(|| format!("{} – gesonderte Prüfung", labels.join(" / ")))
    }
}

#[derive(Default, Clone)]
pub(super) struct GwgIdentificationSheet {
    pub(super) role: &'static str,
    pub(super) first_name: String,
    pub(super) last_name: String,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) birth_place: Option<String>,
    pub(super) birth_country: Option<String>,
    pub(super) citizenships: Vec<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street: Option<String>,
    pub(super) zip: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    pub(super) identity_document_type: Option<String>,
    pub(super) identity_document_number: Option<String>,
    pub(super) identity_document_authority: Option<String>,
    pub(super) identity_document_country: Option<String>,
    pub(super) identity_document_issued_on: Option<NaiveDate>,
    pub(super) identity_document_valid_until: Option<NaiveDate>,
    pub(super) identity_document_on_file: bool,
    pub(super) qualified_signature: Option<(NaiveDate, bool)>,
    pub(super) own_account_payment_confirmed_on: Option<NaiveDate>,
    pub(super) payment_route: Option<GwgPaymentRoute>,
    pub(super) acting_persons: Vec<GwgSheetActingPerson>,
    pub(super) treated_person: Option<String>,
    pub(super) acts_for_adult: bool,
    pub(super) legal_guardian: bool,
    pub(super) also_payer: bool,
    pub(super) other_representatives: Vec<String>,
    pub(super) authority_on_file: bool,
    pub(super) acts_on_own_account: Option<bool>,
    pub(super) beneficial_owner_name: Option<String>,
    pub(super) beneficial_owner_note: Option<String>,
    pub(super) beneficial_owner_measures: Option<String>,
    pub(super) third_party_payer: Option<String>,
    pub(super) funds_source: Option<String>,
    pub(super) increased_risk: bool,
    pub(super) politically_exposed: bool,
    pub(super) high_risk_third_country: bool,
    pub(super) unusual_transaction: bool,
    pub(super) person_answers: crate::services::pep_review::PersonAnswers,
    pub(super) pep_review: crate::services::pep_review::PepReview,
    pub(super) risk_level: Option<i16>,
    pub(super) review_open: bool,
    pub(super) reviewer_name: String,
    pub(super) review_date: NaiveDate,
}

impl GwgIdentificationSheet {
    pub(super) fn gmed_review_line(&self) -> String {
        if self.pep_review.reviewed() {
            return self.pep_review.line();
        }
        let claims = self.person_answers.pep_self == Some(true)
            || self.person_answers.pep_related == Some(true)
            || self.person_answers.sanctions_links == Some(true);
        match self.risk_level {
            Some(level)
                if !self.review_open
                    && !claims
                    && !self.increased_risk
                    && !self.politically_exposed
                    && !self.high_risk_third_country
                    && !self.unusual_transaction =>
            {
                format!(
                    "Risikostufe {level} – keine erhöhten Risiken (Risikobewertung, Stand {})",
                    self.review_date.format("%d.%m.%Y")
                )
            }
            _ => "noch nicht geprüft".to_string(),
        }
    }
}

pub(super) fn gwg_sheet_person_answers(
    subject: GwgSheetSubject,
    patient: &crate::services::pep_review::PersonAnswers,
    representative_fields: Option<&Value>,
    payer_statement: Option<&crate::services::pep_review::PersonAnswers>,
    representative_pays: bool,
) -> crate::services::pep_review::PersonAnswers {
    use crate::services::pep_review::PersonAnswers;
    match subject {
        GwgSheetSubject::ContractPartner => patient.clone(),
        GwgSheetSubject::Payer => payer_statement.cloned().unwrap_or_default(),
        GwgSheetSubject::Representative(_) => {
            let mut own = representative_fields
                .map(PersonAnswers::from_country_questions)
                .unwrap_or_default();
            if representative_pays && let Some(statement) = payer_statement {
                if own.pep_unanswered() {
                    own.pep_self = statement.pep_self;
                    own.pep_self_details = statement.pep_self_details.clone();
                    own.pep_related = statement.pep_related;
                    own.pep_related_details = statement.pep_related_details.clone();
                }
                if own.sanctions_links.is_none() {
                    own.sanctions_links = statement.sanctions_links;
                    own.sanctions_links_details = statement.sanctions_links_details.clone();
                }
            }
            own
        }
    }
}

pub(super) fn gwg_sheet_review_subject(subject: GwgSheetSubject) -> String {
    use crate::services::pep_review;
    match subject {
        GwgSheetSubject::ContractPartner => pep_review::SUBJECT_PATIENT.to_string(),
        GwgSheetSubject::Payer => pep_review::SUBJECT_PAYER.to_string(),
        GwgSheetSubject::Representative(id) => pep_review::representative_subject(id),
    }
}

pub(super) async fn load_gwg_payer_statement_answers(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
) -> Result<Option<crate::services::pep_review::PersonAnswers>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT pep_self, pep_self_details, pep_related, pep_related_details,
                  sanctions_links, sanctions_links_details
           FROM lead_payer_statements
           WHERE lead_id = $1 AND submitted_at IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    let flag = |column: &str| row.try_get::<Option<bool>, _>(column).ok().flatten();
    let text = |column: &str| {
        row.try_get::<Option<String>, _>(column)
            .ok()
            .flatten()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    Ok(Some(crate::services::pep_review::PersonAnswers {
        pep_self: flag("pep_self"),
        pep_self_details: text("pep_self_details"),
        pep_related: flag("pep_related"),
        pep_related_details: text("pep_related_details"),
        sanctions_links: flag("sanctions_links"),
        sanctions_links_details: text("sanctions_links_details"),
    }))
}

pub(super) fn gwg_address_line(
    address_supplement: Option<&str>,
    street: Option<&str>,
    zip: Option<&str>,
    city: Option<&str>,
    country: Option<&str>,
) -> String {
    [
        address_supplement.map(str::to_string),
        street.map(str::to_string),
        Some(
            [zip, city]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" "),
        )
        .filter(|value| !value.trim().is_empty()),
        country.map(german_document_country),
    ]
    .into_iter()
    .flatten()
    .map(|part| part.trim().to_string())
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(", ")
}

#[derive(Default, Clone, Copy)]
pub(super) struct GwgIdentityDocument<'a> {
    pub(super) kind: Option<&'a str>,
    pub(super) number: Option<&'a str>,
    pub(super) authority: Option<&'a str>,
    pub(super) country: Option<&'a str>,
    pub(super) issued_on: Option<NaiveDate>,
    pub(super) valid_until: Option<NaiveDate>,
}

pub(super) fn gwg_identity_copy_valid(
    on_file: bool,
    valid_until: Option<NaiveDate>,
    today: NaiveDate,
) -> bool {
    on_file && valid_until.is_some_and(|valid_until| valid_until >= today)
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct PaperIdentityNotes {
    pub(super) kind: Option<String>,
    pub(super) number: Option<String>,
    pub(super) country: Option<String>,
    pub(super) valid_until: Option<NaiveDate>,
}

pub(super) fn parse_payer_identity_notes(notes: &str) -> PaperIdentityNotes {
    let mut parsed = PaperIdentityNotes::default();
    for (index, part) in notes.split(", ").map(str::trim).enumerate() {
        if let Some(country) = part.strip_prefix("Ausstellungsstaat ") {
            let country = country.trim();
            if country.len() == 2 && country.chars().all(|c| c.is_ascii_alphabetic()) {
                parsed.country = Some(country.to_ascii_uppercase());
            }
        } else if let Some(day) = part.strip_prefix("gültig bis ") {
            parsed.valid_until = NaiveDate::parse_from_str(day.trim(), "%d.%m.%Y").ok();
        } else if index == 0 {
            let (kind, number) = match part.split_once(" Nr. ") {
                Some((kind, number)) => (kind.trim(), Some(number.trim())),
                None => (part, None),
            };
            let kind = match kind {
                "Reisepass" => Some("passport"),
                "Personalausweis" => Some("id_card"),
                "Aufenthaltstitel" => Some("residence_permit"),
                _ => None,
            };
            if kind.is_some() || part.starts_with("Ausweisdokument") {
                parsed.kind = kind.map(str::to_string);
                parsed.number = number
                    .filter(|number| !number.is_empty())
                    .map(str::to_string);
            }
        }
    }
    parsed
}

pub(super) fn gwg_payer_paper_measures(signed_on: Option<NaiveDate>) -> String {
    match signed_on {
        Some(day) => format!(
            "Befragung der zahlenden Person: Selbstauskunft auf Papier, unterschrieben am {} (Angaben zur Herkunft der Mittel dort)",
            day.format("%d.%m.%Y")
        ),
        None => "Befragung der zahlenden Person: Selbstauskunft steht aus".to_string(),
    }
}

pub(super) fn gwg_identity_document_line(document: GwgIdentityDocument<'_>) -> String {
    let date = |value: Option<NaiveDate>| value.map(|date| date.format("%d.%m.%Y").to_string());
    let issued = {
        let authority = document
            .authority
            .map(str::trim)
            .filter(|authority| !authority.is_empty());
        let country = document.country.map(german_document_country);
        let by = match (authority, country) {
            (Some(authority), Some(country)) => Some(format!("von {authority} ({country})")),
            (Some(authority), None) => Some(format!("von {authority}")),
            (None, Some(country)) => Some(format!("in {country}")),
            (None, None) => None,
        };
        let on = date(document.issued_on).map(|day| format!("am {day}"));
        let parts = [by, on].into_iter().flatten().collect::<Vec<_>>();
        (!parts.is_empty()).then(|| format!("ausgestellt {}", parts.join(" ")))
    };
    [
        document
            .kind
            .map(|kind| match kind {
                "passport" => "Reisepass",
                "id_card" => "Personalausweis",
                "residence_permit" => "Aufenthaltstitel",
                other => other,
            })
            .map(str::to_string),
        document
            .number
            .map(str::trim)
            .filter(|number| !number.is_empty())
            .map(|number| format!("Nr. {number}")),
        issued,
        date(document.valid_until).map(|day| format!("gültig bis {day}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

pub(super) async fn load_gwg_identification_sheet(
    state: &AppState,
    lead_id: Uuid,
    subject: GwgSheetSubject,
    reviewer: Uuid,
) -> Result<GwgIdentificationSheet, axum::response::Response> {
    let failed = |error: sqlx::Error, what: &'static str| {
        tracing::error!(%error, %lead_id, what, "load GwG identification sheet");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the identification sheet data",
        )
    };
    let row = sqlx::query(
        r#"SELECT l.first_name, l.last_name, l.date_of_birth, l.citizenships,
                  l.address_supplement, l.street_address, l.zip_code, l.city, l.country,
                  l.wizard_state,
                  -- The lead's own identity document. A scan of a
                  -- representative's document has a type of its own
                  -- (`representative_identity`) and never counts here.
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = l.id
                        AND d.file_deleted_at IS NULL
                        AND d.status <> 'archived'
                        AND (d.compliance_kind = 'identity'
                             OR lower(d.art) IN ('identity', 'passport', 'passport_scan', 'reisepass'))
                  ) AS identity_on_file,
                  (SELECT u.name FROM users u WHERE u.id = $2) AS reviewer_name
           FROM leads l
           WHERE l.id = $1"#,
    )
    .bind(lead_id)
    .bind(reviewer)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "lead"))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Lead not found"))?;
    let (
        declaration,
        identification,
        represented,
        enhanced_check,
        risk_level,
        risk_config,
        uncounted_parent_countries,
    ) = {
        let mut conn = state
            .db
            .acquire()
            .await
            .map_err(|error| failed(error, "connection"))?;
        let declaration = crate::routes::lead_payer::load_declaration(&mut conn, lead_id)
            .await
            .map_err(|error| failed(error, "payer declaration"))?;
        let enhanced_check =
            crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut conn, lead_id)
                .await
                .map_err(|error| failed(error, "enhanced check"))?;
        let risk_level = crate::risk::store::load(&mut conn, lead_id)
            .await
            .map_err(|error| failed(error, "risk assessment"))?
            .filter(crate::risk::store::Assessment::started)
            .map(|assessment| assessment.level());
        let risk_config = crate::risk::store::load_config(&mut conn)
            .await
            .map_err(|error| failed(error, "risk configuration"))?;
        let identification =
            crate::routes::lead_identification::load_identification_status(&mut conn, lead_id)
                .await
                .map_err(|error| failed(error, "identification status"))?;
        let represented = crate::routes::lead_representatives::load(&mut conn, lead_id)
            .await
            .map_err(|error| failed(error, "representation"))?
            .unwrap_or_default();
        let uncounted_parent_countries: Vec<String> =
            crate::risk::inputs::uncounted_parents(&mut conn, lead_id)
                .await
                .map_err(|error| failed(error, "uncounted parents"))?
                .iter()
                .flat_map(|parent| crate::routes::lead_risk::listed_countries(parent, &risk_config))
                .collect();
        (
            declaration,
            identification,
            represented,
            enhanced_check,
            risk_level,
            risk_config,
            uncounted_parent_countries,
        )
    };
    let enhanced_check_required = enhanced_check.required;
    let representation = &represented.representation;
    let representative = match subject {
        GwgSheetSubject::Representative(id) => {
            let acts_for_lead = |person: &&crate::routes::lead_representatives::Representative| {
                if representation.minor {
                    return person.slot.is_some()
                        || identification.payer_same_person_as == Some(person.id);
                }
                person.slot.is_some_and(|slot| {
                    slot == crate::routes::lead_representatives::SLOT_AGENT
                        || slot == crate::routes::lead_representatives::SLOT_GUARDIAN
                })
            };
            match representation.find(id).filter(acts_for_lead) {
                Some(person) => Some(person),
                None => {
                    return Err(gwg_sheet_refusal(
                        "representative_sheet_not_available",
                        "This person does not act for the lead",
                    ));
                }
            }
        }
        GwgSheetSubject::ContractPartner if representation.minor => {
            return Err(gwg_sheet_refusal(
                "minor_sheet_per_representative",
                "For a minor the sheet is generated for each legal representative",
            ));
        }
        _ => None,
    };
    let (statements, _) =
        crate::routes::lead_portal_intake::load_identification(&state.db, lead_id)
            .await
            .map_err(|error| failed(error, "lead statements"))?;
    let text = |column: &str| {
        row.try_get::<Option<String>, _>(column)
            .ok()
            .flatten()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let wizard_state = row
        .try_get::<Option<Value>, _>("wizard_state")
        .ok()
        .flatten()
        .unwrap_or(Value::Null);
    let aml = wizard_state
        .get("aml_enhanced_due_diligence")
        .cloned()
        .and_then(|value| serde_json::from_value::<AmlEnhancedDueDiligenceBindings>(value).ok())
        .unwrap_or_default();
    let today = crate::app_time::today();

    let mut sheet = GwgIdentificationSheet {
        reviewer_name: text("reviewer_name").unwrap_or_default(),
        review_date: today,
        unusual_transaction: aml.unusual_complex_or_large
            || aml.unusual_pattern
            || aml.no_lawful_purpose,
        ..GwgIdentificationSheet::default()
    };
    let mut risk_countries: Vec<String> = Vec::new();
    if subject == GwgSheetSubject::Payer {
        if crate::routes::lead_representatives::payer_same_person(
            representation,
            declaration.as_ref(),
        )
        .is_some()
        {
            return Err(gwg_sheet_refusal(
                "payer_is_representative",
                "The paying parent is identified on their representative sheet",
            ));
        }
        let Some(payer) = declaration.as_ref().filter(|declaration| {
            declaration.payer_kind == crate::routes::lead_payer::PAYER_KIND_THIRD_PARTY
        }) else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The lead has no third-party payer",
            ));
        };
        if payer.is_organisation() {
            return Err(gwg_sheet_refusal(
                "payer_is_not_a_natural_person",
                "The payer is not a natural person: this identification sheet is for natural persons only",
            ));
        }
        sheet.role = "Zahler/in (dritte Person)";
        sheet.first_name = payer.first_name.clone().unwrap_or_default();
        sheet.last_name = payer.last_name.clone().unwrap_or_default();
        sheet.birth_date = payer.date_of_birth;
        sheet.birth_place = payer.place_of_birth.clone();
        sheet.citizenships = payer.citizenships.clone();
        sheet.address_supplement = payer.address_supplement.clone();
        sheet.street = payer.street.clone();
        sheet.zip = payer.zip.clone();
        sheet.city = payer.city.clone();
        sheet.country = payer.country.clone();
        let payer_identity = sqlx::query(
            r#"SELECT s.birth_country, s.id_document_type, s.id_document_number,
                      s.id_issuing_authority, s.id_issuing_country, s.id_issued_on,
                      s.id_valid_until,
                      EXISTS (
                          SELECT 1 FROM documents d
                          WHERE d.lead_id = s.lead_id
                            AND d.file_deleted_at IS NULL
                            AND d.status <> 'archived'
                            AND d.art = 'payer_identity'
                      ) AS identity_on_file
               FROM lead_payer_statements s
               WHERE s.lead_id = $1 AND s.submitted_at IS NOT NULL"#,
        )
        .bind(lead_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| failed(error, "payer statement identity"))?;
        if let Some(statement) = payer_identity {
            let text = |column: &str| {
                statement
                    .try_get::<Option<String>, _>(column)
                    .ok()
                    .flatten()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
            };
            let date = |column: &str| {
                statement
                    .try_get::<Option<NaiveDate>, _>(column)
                    .ok()
                    .flatten()
            };
            if sheet.birth_country.is_none() {
                sheet.birth_country = text("birth_country");
            }
            sheet.identity_document_type = text("id_document_type");
            sheet.identity_document_number = text("id_document_number");
            sheet.identity_document_authority = text("id_issuing_authority");
            sheet.identity_document_country = text("id_issuing_country");
            sheet.identity_document_issued_on = date("id_issued_on");
            sheet.identity_document_valid_until = date("id_valid_until");
            sheet.identity_document_on_file = statement
                .try_get::<bool, _>("identity_on_file")
                .unwrap_or(false);
        }
        let paper = sqlx::query(
            r#"SELECT (SELECT d.notes FROM documents d
                       WHERE d.lead_id = $1
                         AND d.file_deleted_at IS NULL
                         AND d.status <> 'archived'
                         AND d.art = 'payer_identity'
                       ORDER BY d.created_at DESC
                       LIMIT 1) AS identity_notes,
                      EXISTS (
                          SELECT 1 FROM documents d
                          WHERE d.lead_id = $1
                            AND d.file_deleted_at IS NULL
                            AND d.status <> 'archived'
                            AND d.art = 'payer_identity'
                      ) AS identity_on_file,
                      (SELECT max(d.signed_at) FROM documents d
                       WHERE (d.lead_id = $1
                              OR d.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = $1))
                         AND (d.art = 'payer_self_disclosure'
                              OR d.generated_template_id = 'payer_self_disclosure')
                         AND d.file_deleted_at IS NULL
                         AND d.status <> 'archived') AS self_disclosure_signed_at"#,
        )
        .bind(lead_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| failed(error, "payer paper identity"))?;
        if paper
            .try_get::<bool, _>("identity_on_file")
            .unwrap_or(false)
        {
            sheet.identity_document_on_file = true;
            let stated = sheet.identity_document_type.is_some()
                || sheet.identity_document_number.is_some()
                || sheet.identity_document_country.is_some()
                || sheet.identity_document_valid_until.is_some();
            if !stated
                && let Some(notes) = paper
                    .try_get::<Option<String>, _>("identity_notes")
                    .ok()
                    .flatten()
            {
                let noted = parse_payer_identity_notes(&notes);
                sheet.identity_document_type = noted.kind;
                sheet.identity_document_number = noted.number;
                sheet.identity_document_country = noted.country;
                sheet.identity_document_valid_until = noted.valid_until;
            }
        }
        let paper_signed_on = paper
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("self_disclosure_signed_at")
            .ok()
            .flatten()
            .map(crate::app_time::date_of);
        if let Some(owner) =
            load_gwg_payer_beneficial_owner(&state.db, lead_id, GWG_PAYER_STATEMENT_SOURCE)
                .await
                .map_err(|error| failed(error, "payer statement beneficial owner"))?
        {
            sheet.acts_on_own_account = owner.acts_on_own_account;
            sheet.beneficial_owner_name = owner.name;
            sheet.beneficial_owner_note = owner.note;
            sheet.beneficial_owner_measures = Some(owner.measures);
        } else {
            sheet.beneficial_owner_measures = Some(gwg_payer_paper_measures(paper_signed_on));
        }
        risk_countries.extend(payer.country.clone());
        risk_countries.extend(payer.citizenships.iter().cloned());
    } else {
        let lead_name = format!(
            "{} {}",
            text("first_name").unwrap_or_default(),
            text("last_name").unwrap_or_default()
        )
        .trim()
        .to_string();
        let lead_birth_date = row
            .try_get::<Option<NaiveDate>, _>("date_of_birth")
            .ok()
            .flatten();
        let lead_citizenships = row
            .try_get::<Vec<String>, _>("citizenships")
            .unwrap_or_default();
        let lead_country = text("country");
        if let Some(person) = representative {
            let extras = &person.extras;
            let acts_for_adult = !representation.minor;
            let legal_guardian = acts_for_adult
                && person.role == crate::routes::lead_representatives::ROLE_LEGAL_GUARDIAN;
            sheet.acts_for_adult = acts_for_adult;
            sheet.legal_guardian = legal_guardian;
            sheet.role = if acts_for_adult {
                gwg_adult_acting_role(legal_guardian)
            } else if person.is_guardian_of_minor(representation.answers.custody()) {
                "Gesetzliche/r Vertreter/in (Vormund)"
            } else {
                "Gesetzliche/r Vertreter/in (Elternteil)"
            };
            sheet.first_name = person.first_name.clone();
            sheet.last_name = person.last_name.clone();
            sheet.birth_date = person.date_of_birth;
            sheet.birth_place = extras.birth_place.clone();
            sheet.birth_country = extras.birth_country.clone();
            sheet.citizenships = extras.citizenships.clone();
            sheet.address_supplement = extras.address_supplement.clone();
            sheet.street = extras.street.clone();
            sheet.zip = extras.zip.clone();
            sheet.city = extras.city.clone();
            sheet.country = extras.country.clone();
            sheet.identity_document_type = extras.id_document_type.clone();
            sheet.identity_document_number = extras.id_document_number.clone();
            sheet.identity_document_authority = extras.id_issuing_authority.clone();
            sheet.identity_document_country = extras.id_issuing_country.clone();
            sheet.identity_document_issued_on = extras.id_issued_on;
            sheet.identity_document_valid_until = extras.id_valid_until;
            sheet.identity_document_on_file = represented.has_upload(
                person.id,
                crate::routes::lead_representatives::UPLOAD_IDENTITY,
            );
            sheet.authority_on_file = represented.has_upload(
                person.id,
                crate::routes::lead_representatives::UPLOAD_AUTHORITY,
            );
            sheet.treated_person = Some(match lead_birth_date {
                Some(date) => format!("{lead_name}, geb. {}", date.format("%d.%m.%Y")),
                None => lead_name.clone(),
            });
            sheet.also_payer = crate::routes::lead_representatives::payer_same_person(
                representation,
                declaration.as_ref(),
            ) == Some(person.id);
            sheet.other_representatives =
                gwg_other_representatives(representation, person.id, acts_for_adult);
            risk_countries.extend(extras.country.clone());
            risk_countries.extend(extras.citizenships.iter().cloned());
        } else {
            sheet.role = "Patient/in";
            sheet.first_name = text("first_name").unwrap_or_default();
            sheet.last_name = text("last_name").unwrap_or_default();
            sheet.birth_date = lead_birth_date;
            sheet.citizenships = lead_citizenships.clone();
            sheet.address_supplement = text("address_supplement");
            sheet.street = text("street_address");
            sheet.zip = text("zip_code");
            sheet.city = text("city");
            sheet.country = lead_country.clone();
            sheet.birth_place = statements.birth_place.clone();
            sheet.birth_country = statements.birth_country.clone();
            sheet.identity_document_type = statements.id_document_type.clone();
            sheet.identity_document_number = statements.id_document_number.clone();
            sheet.identity_document_authority = statements.id_issuing_authority.clone();
            sheet.identity_document_country = statements.id_issuing_country.clone();
            sheet.identity_document_issued_on = statements.id_issued_on;
            sheet.identity_document_valid_until = statements.id_valid_until.or_else(|| {
                wizard_state
                    .get("passport_expiry")
                    .and_then(Value::as_str)
                    .and_then(|value| NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok())
            });
            sheet.identity_document_on_file =
                row.try_get::<bool, _>("identity_on_file").unwrap_or(false);
            for person in representation
                .representatives
                .iter()
                .filter(|person| person.slot.is_some())
            {
                let extras = &person.extras;
                let address = gwg_address_line(
                    extras.address_supplement.as_deref(),
                    extras.street.as_deref(),
                    extras.zip.as_deref(),
                    extras.city.as_deref(),
                    extras.country.as_deref(),
                );
                let identity_document = gwg_identity_document_line(GwgIdentityDocument {
                    kind: extras.id_document_type.as_deref(),
                    number: extras.id_document_number.as_deref(),
                    authority: extras.id_issuing_authority.as_deref(),
                    country: extras.id_issuing_country.as_deref(),
                    issued_on: extras.id_issued_on,
                    valid_until: extras.id_valid_until,
                });
                let legal_guardian =
                    person.role == crate::routes::lead_representatives::ROLE_LEGAL_GUARDIAN;
                sheet.acting_persons.push(GwgSheetActingPerson {
                    role: gwg_adult_acting_role(legal_guardian),
                    legal_guardian,
                    name: person.name(),
                    birth_date: person.date_of_birth,
                    address: Some(address).filter(|line| !line.is_empty()),
                    identity_document: Some(identity_document).filter(|line| !line.is_empty()),
                    identity_document_valid_until: extras.id_valid_until,
                    identity_document_on_file: represented.has_upload(
                        person.id,
                        crate::routes::lead_representatives::UPLOAD_IDENTITY,
                    ),
                    authority_on_file: represented.has_upload(
                        person.id,
                        crate::routes::lead_representatives::UPLOAD_AUTHORITY,
                    ),
                });
            }
        }
        let lead_beneficial_owner = declaration
            .as_ref()
            .filter(|declaration| declaration.own_account_answered);
        if representative.is_some() {
            let paying_parent = if sheet.also_payer {
                load_gwg_payer_beneficial_owner(
                    &state.db,
                    lead_id,
                    GWG_PARENT_PAYER_STATEMENT_SOURCE,
                )
                .await
                .map_err(|error| failed(error, "parent payer statement beneficial owner"))?
                .filter(|owner| owner.acts_on_own_account.is_some())
            } else {
                None
            };
            if let Some(owner) = paying_parent {
                sheet.acts_on_own_account = owner.acts_on_own_account;
                sheet.beneficial_owner_name = owner.name;
                sheet.beneficial_owner_note = owner.note;
                sheet.beneficial_owner_measures = Some(owner.measures);
            } else if sheet.also_payer
                && representation.minor
                && representation.answers.custody()
                    != crate::routes::lead_representatives::CUSTODY_GUARDIAN
            {
                sheet.acts_on_own_account = Some(true);
                sheet.beneficial_owner_measures = Some(GWG_PAYING_PARENT_MEASURES.to_string());
            } else {
                let address = gwg_address_line(
                    text("address_supplement").as_deref(),
                    text("street_address").as_deref(),
                    text("zip_code").as_deref(),
                    text("city").as_deref(),
                    lead_country.as_deref(),
                );
                let (note, measures) = gwg_represented_beneficial_owner(
                    lead_birth_date,
                    &address,
                    representation.minor,
                    sheet.authority_on_file,
                    lead_beneficial_owner
                        .filter(|declaration| !declaration.acts_on_own_account)
                        .and_then(|declaration| declaration.beneficial_owner_name.as_deref()),
                );
                sheet.acts_on_own_account = Some(false);
                sheet.beneficial_owner_name =
                    Some(lead_name.clone()).filter(|name| !name.is_empty());
                sheet.beneficial_owner_note = note;
                sheet.beneficial_owner_measures = Some(measures);
            }
        } else if let Some(declaration) = lead_beneficial_owner {
            sheet.acts_on_own_account = Some(declaration.acts_on_own_account);
            sheet.beneficial_owner_name = declaration.beneficial_owner_name.clone();
            sheet.beneficial_owner_note = declaration.beneficial_owner_note.clone();
        } else if declaration.as_ref().is_some_and(|declaration| {
            !declaration.is_third_party() && !declaration.is_representative()
        }) {
            sheet.acts_on_own_account = Some(true);
            sheet.beneficial_owner_measures = Some(GWG_SELF_PAYER_MEASURES.to_string());
        }
        if representative.is_none() {
            let paying_parent = crate::routes::lead_representatives::payer_same_person(
                representation,
                declaration.as_ref(),
            )
            .is_some();
            sheet.third_party_payer = declaration
                .as_ref()
                .filter(|declaration| declaration.is_third_party() && !paying_parent)
                .and_then(gwg_third_party_payer_line);
            if let Some(declaration) = declaration.as_ref() {
                let mut conn = state
                    .db
                    .acquire()
                    .await
                    .map_err(|error| failed(error, "connection"))?;
                let statement = crate::routes::lead_funds::load_statement_funds(&mut conn, lead_id)
                    .await
                    .map_err(|error| failed(error, "payer statement funds"))?;
                let funds =
                    crate::routes::lead_funds::lead_funds(Some(declaration), statement.as_ref());
                sheet.funds_source = gwg_funds_source_line(funds.relevant());
            }
        }
        risk_countries.extend(lead_country);
        risk_countries.extend(statements.habitual_residence_country.clone());
        risk_countries.extend(crate::services::citizenships::lead_citizenships(
            &lead_citizenships,
            wizard_state
                .get("registration_country")
                .and_then(Value::as_str),
        ));
    }
    let person = match subject {
        GwgSheetSubject::Payer => identification.payer.clone().unwrap_or_default(),
        GwgSheetSubject::Representative(id) => identification
            .representative(id)
            .map(|representative| representative.person.clone())
            .unwrap_or_default(),
        GwgSheetSubject::ContractPartner => identification.contract_partner.clone(),
    };
    sheet.qualified_signature = person.qes.map(|signature| {
        (
            crate::app_time::date_of(signature.signed_at),
            signature.test_mode,
        )
    });
    sheet.own_account_payment_confirmed_on = person
        .own_account_payment
        .map(|payment| crate::app_time::date_of(payment.confirmed_at));
    let pays = match subject {
        GwgSheetSubject::Payer => true,
        GwgSheetSubject::ContractPartner => declaration.as_ref().is_some_and(|declaration| {
            !declaration.is_third_party() && !declaration.is_representative()
        }),
        GwgSheetSubject::Representative(id) => {
            crate::routes::lead_representatives::payer_same_person(
                representation,
                declaration.as_ref(),
            ) == Some(id)
        }
    };
    if pays && let Some(declaration) = declaration.as_ref() {
        sheet.payment_route = Some(GwgPaymentRoute {
            answered_by_payer: subject == GwgSheetSubject::Payer,
            ..GwgPaymentRoute::from_declaration(declaration)
        });
    }
    let payer_statement_answers = load_gwg_payer_statement_answers(&state.db, lead_id)
        .await
        .map_err(|error| failed(error, "payer statement answers"))?;
    let patient_answers = crate::services::pep_review::PersonAnswers {
        pep_self: statements.pep_self,
        pep_self_details: statements.pep_self_details.clone(),
        pep_related: statements.pep_related,
        pep_related_details: statements.pep_related_details.clone(),
        sanctions_links: statements.sanctions_links,
        sanctions_links_details: statements.sanctions_links_details.clone(),
    };
    let representative_fields = representative.map(|person| {
        crate::routes::lead_representatives::representative_question_fields(&person.extras)
    });
    sheet.person_answers = gwg_sheet_person_answers(
        subject,
        &patient_answers,
        representative_fields.as_ref(),
        payer_statement_answers.as_ref(),
        sheet.also_payer,
    );
    sheet.pep_review = crate::services::pep_review::review_of(
        wizard_state
            .get("aml_enhanced_due_diligence")
            .unwrap_or(&Value::Null),
        &gwg_sheet_review_subject(subject),
    );
    sheet.politically_exposed =
        crate::services::pep_review::politically_exposed(&sheet.person_answers, &sheet.pep_review);
    let wizard_country_ticks = (aml.high_risk_country_transaction
        || aml.high_risk_country_resident
        || !aml.triggered_countries.is_empty())
        && !aml_country_ticks_of_uncounted_parents(&aml, &uncounted_parent_countries);
    sheet.high_risk_third_country = wizard_country_ticks
        || risk_countries
            .iter()
            .any(|country| risk_config.list_of(country).is_some());
    sheet.increased_risk = gwg_increased_risk(&aml, enhanced_check_required);
    sheet.risk_level = risk_level;
    sheet.review_open =
        enhanced_check.required || enhanced_check.reasons.contains(&"sanctions_review_pending");
    Ok(sheet)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GwgPayerBeneficialOwner {
    pub(super) acts_on_own_account: Option<bool>,
    pub(super) name: Option<String>,
    pub(super) note: Option<String>,
    pub(super) measures: String,
}

pub(super) fn gwg_payer_beneficial_owner(
    source: &str,
    submitted_on: NaiveDate,
    owners: &[Value],
    funds_sources: &[String],
    funds_description: Option<&str>,
) -> Option<GwgPayerBeneficialOwner> {
    let text = |owner: &Value, key: &str| {
        owner
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let submitted = submitted_on.format("%d.%m.%Y");
    let named = owners
        .iter()
        .filter_map(|owner| {
            let name = [text(owner, "first_name"), text(owner, "last_name")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            (!name.is_empty()).then_some((owner, name))
        })
        .collect::<Vec<_>>();
    if !named.is_empty() {
        let note = named
            .iter()
            .map(|&(owner, ref name)| {
                let born = text(owner, "date_of_birth")
                    .and_then(|day| NaiveDate::parse_from_str(&day, "%Y-%m-%d").ok())
                    .map(|day| format!("geb. {}", day.format("%d.%m.%Y")));
                let place = text(owner, "birth_place").map(|place| format!("in {place}"));
                let citizenships = owner
                    .get("citizenships")
                    .and_then(Value::as_array)
                    .map(|codes| {
                        codes
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|code| !code.is_empty())
                            .map(german_document_country)
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .filter(|line| !line.is_empty())
                    .map(|line| format!("Staatsangehörigkeit(en): {line}"));
                let address = gwg_address_line(
                    text(owner, "address_supplement").as_deref(),
                    text(owner, "street").as_deref(),
                    text(owner, "zip").as_deref(),
                    text(owner, "city").as_deref(),
                    text(owner, "country").as_deref(),
                );
                let share = owner
                    .get("share_percent")
                    .and_then(|share| {
                        share
                            .as_str()
                            .map(|share| share.trim().to_string())
                            .or_else(|| share.as_f64().map(|share| share.to_string()))
                    })
                    .filter(|share| !share.is_empty())
                    .map(|share| format!("Anteil {} %", share.replace('.', ",")));
                let details = [
                    born,
                    place,
                    citizenships,
                    Some(address).filter(|line| !line.is_empty()),
                    share,
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
                if details.is_empty() {
                    name.clone()
                } else {
                    format!("{name}: {details}")
                }
            })
            .collect::<Vec<_>>()
            .join("; ");
        return Some(GwgPayerBeneficialOwner {
            acts_on_own_account: Some(false),
            name: Some(
                named
                    .iter()
                    .map(|(_, name)| name.as_str())
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            note: Some(note),
            measures: format!("{source} (abgesendet am {submitted})"),
        });
    }
    let sources = funds_sources
        .iter()
        .map(|code| crate::routes::lead_payer_link::funds_source_label(code))
        .collect::<Vec<_>>()
        .join(", ");
    let description = funds_description
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let funds = match (sources.is_empty(), description) {
        (false, Some(words)) => format!("{sources} – {words}"),
        (false, None) => sources,
        (true, Some(words)) => words.to_string(),
        (true, None) => {
            return Some(GwgPayerBeneficialOwner {
                acts_on_own_account: None,
                name: None,
                note: None,
                measures: format!(
                    "{source} (abgesendet am {submitted}); keine Angabe zur Herkunft der Mittel"
                ),
            });
        }
    };
    Some(GwgPayerBeneficialOwner {
        acts_on_own_account: Some(true),
        name: None,
        note: None,
        measures: format!(
            "{source} (abgesendet am {submitted}): Zahlung aus eigenen Mitteln ({funds})"
        ),
    })
}

pub(super) fn gwg_represented_beneficial_owner(
    birth_date: Option<NaiveDate>,
    address: &str,
    minor: bool,
    authority_on_file: bool,
    patient_named_owner: Option<&str>,
) -> (Option<String>, String) {
    let note = [
        birth_date.map(|day| format!("geb. {}", day.format("%d.%m.%Y"))),
        Some(address.trim().to_string()).filter(|line| !line.is_empty()),
        patient_named_owner
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| {
                format!(
                    "laut Erklärung der vertretenen Person im wirtschaftlichen Interesse von {name}"
                )
            }),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("; ");
    let proof = if authority_on_file {
        "liegt vor"
    } else {
        "steht aus"
    };
    let measures = if minor {
        format!(
            "Handeln als gesetzliche/r Vertreter/in für das minderjährige Kind (Angaben im Patientenformular); Nachweis der Vertretungsberechtigung {proof}"
        )
    } else {
        format!(
            "Handeln für die vertretene Person (Angaben im Patientenformular); Nachweis der Vertretungsberechtigung {proof}"
        )
    };
    (Some(note).filter(|note| !note.is_empty()), measures)
}

pub(super) const GWG_PAYER_STATEMENT_SOURCE: &str =
    "Angaben der zahlenden Person über den eigenen Zugang";
pub(super) const GWG_PAYER_PAPER_STATEMENT_SOURCE: &str =
    "Befragung der zahlenden Person: Selbstauskunft auf Papier, von GMED erfasst";
pub(super) const GWG_SELF_PAYER_MEASURES: &str = "Befragung des Vertragspartners: zahlt selbst und handelt im eigenen Namen (Erklärung zum Zahler in der Anfrage)";

pub(super) fn gwg_third_party_payer_line(
    payer: &crate::routes::lead_payer::Declaration,
) -> Option<String> {
    let name = payer.payer_name()?;
    let relationship = payer
        .relationship_label()
        .map(|label| label.trim().to_string())
        .filter(|label| !label.is_empty())
        .or_else(|| payer.is_organisation().then(|| "Organisation".to_string()));
    Some(match relationship {
        Some(relationship) => format!("{name} ({relationship})"),
        None => name,
    })
}

pub(super) fn gwg_funds_source_line(
    funds: &crate::routes::lead_funds::PersonFunds,
) -> Option<String> {
    let labels = funds.source_labels().join(", ");
    if labels.is_empty() {
        return None;
    }
    let words = funds
        .description
        .as_deref()
        .map(str::trim)
        .filter(|words| !words.is_empty())
        .filter(|_| funds.sources.iter().any(|source| source == "other"));
    let mut line = match words {
        Some(words) => format!("{labels}: {words}"),
        None => labels,
    };
    if funds.entered_by == Some(crate::routes::lead_funds::ENTERED_BY_STAFF) {
        line.push_str(" (Angabe von GMED)");
    }
    Some(line)
}

pub(super) const GWG_PAYING_PARENT_MEASURES: &str = "Befragung des Vertragspartners: Vertragsschluss im eigenen Namen zugunsten des Kindes (§ 328 BGB), Zahlung als Zahler/in (Angaben im Patientenformular)";
pub(super) const GWG_PARENT_PAYER_STATEMENT_SOURCE: &str =
    "Angaben der gesetzlichen Vertretung als Zahler/in im Patientenportal";

pub(super) async fn load_gwg_payer_beneficial_owner(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
    source: &str,
) -> Result<Option<GwgPayerBeneficialOwner>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT submitted_at, beneficial_owners, funds_sources, funds_description, source
           FROM lead_payer_statements
           WHERE lead_id = $1 AND submitted_at IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    let source = if row.try_get::<String, _>("source")?
        == crate::routes::lead_payer_link::SOURCE_STAFF
        && source == GWG_PAYER_STATEMENT_SOURCE
    {
        GWG_PAYER_PAPER_STATEMENT_SOURCE
    } else {
        source
    };
    let submitted_at: chrono::DateTime<chrono::Utc> = row.try_get("submitted_at")?;
    let owners = row
        .try_get::<Option<Value>, _>("beneficial_owners")?
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let funds_sources = row
        .try_get::<Option<Vec<String>>, _>("funds_sources")?
        .unwrap_or_default();
    let funds_description: Option<String> = row.try_get("funds_description")?;
    Ok(gwg_payer_beneficial_owner(
        source,
        crate::app_time::date_of(submitted_at),
        &owners,
        &funds_sources,
        funds_description.as_deref(),
    ))
}

pub(super) fn gwg_increased_risk(
    aml: &AmlEnhancedDueDiligenceBindings,
    enhanced_check_required: bool,
) -> bool {
    let risk_reason_stated = aml.risk_reason.as_deref().is_some_and(|reason| {
        !reason.trim().is_empty() && reason.trim() != AML_AUTOMATIC_BLACKLIST_REASON
    });
    enhanced_check_required
        || (risk_reason_stated && (aml.internal_risk_analysis || aml.individual_review))
}
