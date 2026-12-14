use super::*;

#[derive(Clone)]
pub(super) struct ContractingDoc {
    pub(super) kind: PartyKind,
    pub(super) representatives: Vec<DocPartyBlock>,
    pub(super) guardian: Option<CourtGuardian>,
}

impl Default for ContractingDoc {
    fn default() -> Self {
        Self {
            kind: PartyKind::Patient,
            representatives: Vec::new(),
            guardian: None,
        }
    }
}

pub(super) struct ContractSigner {
    pub(super) name: String,
    pub(super) role: &'static str,
    pub(super) anchor: String,
    pub(super) place: Option<String>,
}

pub(super) fn explicit_representative_sign_place<'a>(
    explicit: Option<&'a str>,
    patient_city: Option<&str>,
) -> Option<&'a str> {
    let explicit = explicit.map(str::trim).filter(|value| !value.is_empty())?;
    if patient_city
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some_and(|city| explicit.to_lowercase() == city.to_lowercase())
    {
        return None;
    }
    Some(explicit)
}

pub(super) fn resolve_contract_party_sign_place(
    contracting: &ContractingDoc,
    explicit_party_sign_place: Option<&str>,
    patient_city: Option<&str>,
) -> Option<String> {
    if contracting.parents_contract() || contracting.represented() {
        explicit_representative_sign_place(explicit_party_sign_place, patient_city)
            .map(str::to_string)
    } else {
        explicit_party_sign_place
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| {
                patient_city
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
            })
    }
}

impl ContractingDoc {
    pub(super) fn fingerprint(&self) -> String {
        use sha2::Digest;
        let mut snapshot = json!({
            "version":1,
            "kind":self.kind.as_str(),
            "representatives":self.representatives.iter().map(|person| {
                let mut item = json!({
                    "name":person.name,"first_name":person.first_name,"last_name":person.last_name,
                    "birth_date":person.birth_date,"street":person.street,"zip":person.zip,
                    "city":person.city,"country":person.country,"email":person.email,"phone":person.phone
                });
                if let Some(supplement) = person.address_supplement.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                    item["address_supplement"] = json!(supplement);
                }
                item
            }).collect::<Vec<_>>()
        });
        if let Some(guardian) = self.guardian {
            snapshot["guardian"] = json!(match guardian {
                CourtGuardian::Vormund => "vormund",
                CourtGuardian::Betreuer => "betreuer",
            });
        }
        hex::encode(sha2::Sha256::digest(snapshot.to_string().as_bytes()))
    }

    pub(super) fn from_party(party: &crate::services::contracting_party::ContractingParty) -> Self {
        let guardian = party.court_guardian();
        Self {
            kind: if guardian.is_some() {
                PartyKind::PatientRepresented
            } else {
                party.kind
            },
            representatives: party
                .representatives
                .iter()
                .map(contracting_representative_block)
                .collect(),
            guardian,
        }
    }

    pub(super) fn frame_emails(&self) -> Vec<Option<String>> {
        self.representatives
            .iter()
            .map(|person| person.email.clone())
            .collect()
    }

    pub(super) fn parents_contract(&self) -> bool {
        self.kind == PartyKind::LegalRepresentatives && !self.representatives.is_empty()
    }

    pub(super) fn represented(&self) -> bool {
        self.kind == PartyKind::PatientRepresented && !self.representatives.is_empty()
    }

    pub(super) fn for_child(&self) -> bool {
        self.parents_contract()
            || (self.represented() && self.guardian != Some(CourtGuardian::Betreuer))
    }

    pub(super) fn representation_label(&self, with_article: bool) -> String {
        let several = self.representatives.len() > 1;
        let (article, title) = match (self.guardian, several) {
            (Some(CourtGuardian::Vormund), false) => ("den", "Vormund"),
            (Some(CourtGuardian::Vormund), true) => ("die", "Vormünder"),
            (Some(CourtGuardian::Betreuer), false) => ("die/den", "rechtliche(n) Betreuer/in"),
            (Some(CourtGuardian::Betreuer), true) => ("die", "rechtlichen Betreuer"),
            (None, true) => ("die", "Sorgeberechtigten"),
            (None, false) => ("die/den", "Sorgeberechtigte(n)"),
        };
        let title = if with_article {
            format!("{article} {title}")
        } else {
            match title {
                "rechtliche(n) Betreuer/in" => "rechtliche/r Betreuer/in".to_string(),
                "Sorgeberechtigte(n)" => "Sorgeberechtigte/r".to_string(),
                "rechtlichen Betreuer" => "rechtliche Betreuer".to_string(),
                other => other.to_string(),
            }
        };
        format!("{title} {}", self.representative_names())
    }

    pub(super) fn representative_names(&self) -> String {
        crate::services::contracting_party::join_names(
            &self
                .representatives
                .iter()
                .map(DocPartyBlock::name_with_salutation)
                .collect::<Vec<_>>(),
        )
    }

    pub(super) fn debtor_name(&self, patient: &DocPartyBlock) -> String {
        if self.parents_contract() {
            self.representative_names()
        } else {
            patient.name_with_salutation()
        }
    }

    pub(super) fn represented_by_line(&self) -> Option<String> {
        self.represented().then(|| {
            format!(
                "gesetzlich vertreten durch {}",
                self.representation_label(true)
            )
        })
    }

    pub(super) fn beneficiary_lines(&self, patient: &DocPartyBlock) -> Vec<String> {
        if !self.parents_contract() {
            return Vec::new();
        }
        let beneficiary = if patient.clean_salutation() == Some("Frau") {
            "der Patientin"
        } else {
            "des Patienten"
        };
        let mut lines = vec![format!(
            "im eigenen Namen zugunsten {beneficiary} {}{} (Vertrag zugunsten Dritter, § 328 BGB)",
            patient.name_with_salutation_declined(),
            patient
                .birth_date
                .map(|date| format!(", geb. am {}", date.format("%d.%m.%Y")))
                .unwrap_or_default()
        )];
        if self.representatives.len() > 1 {
            lines.push("Mehrere Auftraggeber haften als Gesamtschuldner (§ 421 BGB).".to_string());
        }
        lines
    }

    pub(super) fn role_line(&self) -> &'static str {
        if self.parents_contract() && self.representatives.len() > 1 {
            "– nachfolgend gemeinsam „Auftraggeber“ genannt –"
        } else {
            "– nachfolgend „Auftraggeber“ genannt –"
        }
    }

    pub(super) fn party_line_groups(&self, patient: &DocPartyBlock) -> Vec<Vec<String>> {
        if self.parents_contract() {
            self.representatives
                .iter()
                .map(contracting_representative_lines)
                .collect()
        } else {
            let mut lines = single_order_party_lines(patient);
            if let Some(line) = self.represented_by_line() {
                lines.push(line);
            }
            vec![lines]
        }
    }

    pub(super) fn signers(&self, patient_name: &str) -> Vec<ContractSigner> {
        if self.parents_contract() || self.represented() {
            let role = match (self.parents_contract(), self.guardian) {
                (true, _) => "Auftraggeber",
                (false, Some(CourtGuardian::Vormund)) => "Vormund (ges. Vertreter)",
                (false, Some(CourtGuardian::Betreuer)) => "Betreuer/in (ges. Vertreter)",
                (false, None) => "gesetzl. Vertreter/in",
            };
            return self
                .representatives
                .iter()
                .enumerate()
                .map(|(index, representative)| ContractSigner {
                    name: representative.name_with_salutation(),
                    role,
                    anchor: format!("guardian_{}", index + 1),
                    place: representative
                        .city
                        .as_deref()
                        .map(str::trim)
                        .filter(|city| !city.is_empty())
                        .map(str::to_string),
                })
                .collect();
        }
        vec![ContractSigner {
            name: patient_name.to_string(),
            role: "Auftraggeber",
            anchor: "client".to_string(),
            place: None,
        }]
    }
}

pub(super) fn contract_signature_rows(
    layout: &mut TreatmentPlanPdfLayout,
    signers: &[ContractSigner],
    party_place: Option<&str>,
    party_date: Option<NaiveDate>,
    agency: AdminSignatureParty<'_>,
) {
    let party_place = party_place.map(str::trim).filter(|value| !value.is_empty());
    let mut parties = signers
        .iter()
        .map(|signer| AdminSignatureParty {
            place: party_place.or(signer.place.as_deref()),
            date: party_date,
            name: &signer.name,
            role: signer.role,
            anchor: Some(signer.anchor.as_str()),
        })
        .collect::<Vec<_>>();
    let agency_index = 1.min(parties.len());
    parties.insert(agency_index, agency);
    admin_signature_rows(layout, parties);
}

pub(super) async fn load_contracting_doc(
    state: &AppState,
    patient_id: Uuid,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
    contract_id: Option<Uuid>,
    on: NaiveDate,
) -> Result<ContractingDoc, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %patient_id, "load contracting party");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load contracting party",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    let lead_id = match (lead_id, order_id) {
        (Some(lead_id), _) => Some(lead_id),
        (None, Some(order_id)) => {
            crate::routes::lead_payer::open_lead_of_order(&mut conn, order_id)
                .await
                .map_err(failed)?
        }
        (None, None) => None,
    };
    if let Some(lead_id) = lead_id {
        let loaded = crate::routes::lead_representatives::load_on(&mut conn, lead_id, on)
            .await
            .map_err(failed)?
            .ok_or_else(|| err(StatusCode::NOT_FOUND, "Lead not found"))?;
        let representation = &loaded.representation;
        if representation.minor {
            let representatives = representation
                .representatives
                .iter()
                .filter(|person| person.slot.is_some())
                .collect::<Vec<_>>();
            let expected = if representation.answers.custody()
                == crate::routes::lead_representatives::CUSTODY_JOINT
            {
                2
            } else {
                1
            };
            if representatives.len() != expected
                || representatives
                    .iter()
                    .any(|person| person.name().is_empty())
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "The child's current legal representatives are required for this document",
                ));
            }
            let kind =
                crate::services::contracting_party::selected_kind(&mut conn, order_id, contract_id)
                    .await
                    .map_err(failed)?
                    .unwrap_or(PartyKind::LegalRepresentatives);
            if kind == PartyKind::Patient {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "A minor's contracting party must include the legal representatives",
                ));
            }
            let guardian = (representation.answers.custody()
                == crate::routes::lead_representatives::CUSTODY_GUARDIAN)
                .then_some(CourtGuardian::Vormund);
            let kind = if guardian.is_some() {
                PartyKind::PatientRepresented
            } else {
                kind
            };
            let paying_parent = if kind == PartyKind::LegalRepresentatives {
                contracting_parent_contact(&mut conn, lead_id)
                    .await
                    .map_err(failed)?
            } else {
                None
            };
            return Ok(ContractingDoc {
                kind,
                representatives: only_paying_parent(representatives, paying_parent, |person| {
                    Some(person.id)
                })
                .into_iter()
                .map(|person| DocPartyBlock {
                    name: person.name(),
                    first_name: Some(person.first_name.clone()),
                    last_name: Some(person.last_name.clone()),
                    birth_date: person.date_of_birth,
                    address_supplement: person.extras.address_supplement.clone(),
                    street: person.extras.street.clone(),
                    zip: person.extras.zip.clone(),
                    city: person.extras.city.clone(),
                    country: person.extras.country.clone(),
                    email: person.email.clone(),
                    phone: person.phone.clone(),
                    ..DocPartyBlock::default()
                })
                .collect(),
                guardian,
            });
        }
        let betreuer = lead_betreuer(representation);
        if !betreuer.is_empty()
            && crate::services::contracting_party::selected_kind(&mut conn, order_id, contract_id)
                .await
                .map_err(failed)?
                != Some(PartyKind::Patient)
        {
            return Ok(ContractingDoc {
                kind: PartyKind::PatientRepresented,
                representatives: betreuer
                    .iter()
                    .map(contracting_representative_block)
                    .collect(),
                guardian: Some(CourtGuardian::Betreuer),
            });
        }
    }
    let mut party = crate::services::contracting_party::resolve(
        &mut conn,
        patient_id,
        order_id,
        contract_id,
        on,
    )
    .await
    .map_err(failed)?;
    narrow_patient_party_to_paying_parent(&mut conn, patient_id, &mut party)
        .await
        .map_err(failed)?;
    if lead_id.is_none()
        && party.kind == PartyKind::Patient
        && !party.explicit
        && !party.patient_is_minor
    {
        let betreuer =
            crate::services::contracting_party::adult_betreuer(&mut conn, patient_id, on)
                .await
                .map_err(failed)?;
        if !betreuer.is_empty() {
            party.kind = PartyKind::PatientRepresented;
            party.representatives = betreuer;
        }
    }
    Ok(ContractingDoc::from_party(&party))
}

pub(super) fn lead_betreuer(
    representation: &crate::routes::lead_representatives::Representation,
) -> Vec<crate::services::contracting_party::Representative> {
    if representation.minor {
        return Vec::new();
    }
    let text = |value: &str| Some(value.trim().to_string()).filter(|value| !value.is_empty());
    representation
        .representatives
        .iter()
        .filter(|person| {
            person.slot == Some(crate::routes::lead_representatives::SLOT_GUARDIAN)
                && person.role == crate::routes::lead_representatives::ROLE_LEGAL_GUARDIAN
                && !person.name().is_empty()
        })
        .map(
            |person| crate::services::contracting_party::Representative {
                relation_id: person.id,
                source_contact_id: Some(person.id),
                relation_type: "guardian".to_string(),
                name: person.name(),
                first_name: text(&person.first_name),
                last_name: text(&person.last_name),
                birth_date: person.date_of_birth,
                email: person.email.clone(),
                phone: person.phone.clone(),
                address_supplement: person.extras.address_supplement.clone(),
                street: person.extras.street.clone(),
                zip: person.extras.zip.clone(),
                city: person.extras.city.clone(),
                country: person.extras.country.clone(),
                ..Default::default()
            },
        )
        .collect()
}

pub(crate) async fn adult_betreuer(
    conn: &mut sqlx::PgConnection,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
    on: NaiveDate,
) -> Result<Vec<crate::services::contracting_party::Representative>, sqlx::Error> {
    let lead_id = match (lead_id, order_id) {
        (Some(lead_id), _) => Some(lead_id),
        (None, Some(order_id)) => {
            crate::routes::lead_payer::open_lead_of_order(conn, order_id).await?
        }
        (None, None) => None,
    };
    let selected = crate::services::contracting_party::selected_kind(conn, order_id, None).await?;
    if let Some(lead_id) = lead_id {
        if selected == Some(PartyKind::Patient) {
            return Ok(Vec::new());
        }
        return Ok(
            crate::routes::lead_representatives::load_on(conn, lead_id, on)
                .await?
                .map(|loaded| lead_betreuer(&loaded.representation))
                .unwrap_or_default(),
        );
    }
    match (patient_id, selected) {
        (Some(patient_id), None) => {
            crate::services::contracting_party::adult_betreuer(conn, patient_id, on).await
        }
        (
            Some(patient_id),
            Some(PartyKind::PatientRepresented | PartyKind::LegalRepresentatives),
        ) => {
            let party =
                crate::services::contracting_party::resolve(conn, patient_id, order_id, None, on)
                    .await?;
            Ok(if party.court_guardian() == Some(CourtGuardian::Betreuer) {
                party.representatives
            } else {
                Vec::new()
            })
        }
        _ => Ok(Vec::new()),
    }
}

pub(super) async fn adult_betreuer_doc(
    state: &AppState,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Option<ContractingDoc>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, ?patient_id, ?lead_id, "load the adult's Betreuer");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the legal guardian",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    let betreuer = adult_betreuer(
        &mut conn,
        patient_id,
        lead_id,
        order_id,
        crate::app_time::today(),
    )
    .await
    .map_err(failed)?;
    Ok((!betreuer.is_empty()).then(|| ContractingDoc {
        kind: PartyKind::PatientRepresented,
        representatives: betreuer
            .iter()
            .map(contracting_representative_block)
            .collect(),
        guardian: Some(CourtGuardian::Betreuer),
    }))
}

pub(super) fn contracting_representative_block(
    representative: &crate::services::contracting_party::Representative,
) -> DocPartyBlock {
    DocPartyBlock {
        name: representative.name.clone(),
        first_name: representative.first_name.clone(),
        last_name: representative.last_name.clone(),
        birth_date: representative.birth_date,
        address_supplement: representative.address_supplement.clone(),
        street: representative.street.clone(),
        zip: representative.zip.clone(),
        city: representative.city.clone(),
        country: representative.country.clone(),
        email: representative.email.clone(),
        phone: representative.phone.clone(),
        ..DocPartyBlock::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CabinetPayingParent {
    Pays(Uuid),
    DoesNotPay(Uuid),
    NoParent,
    Unknown,
}

impl CabinetPayingParent {
    pub(super) fn of(
        recipient: Option<crate::routes::lead_invoice_recipient::LeadRecipient>,
    ) -> Self {
        let Some(recipient) = recipient.filter(|recipient| !recipient.parent_removed) else {
            return Self::Unknown;
        };
        let answers = recipient.answers;
        if answers.is_third_party() {
            return if answers.is_payer == Some(true) {
                Self::NoParent
            } else {
                Self::Unknown
            };
        }
        match (
            answers.recipient.as_deref()
                == Some(crate::routes::lead_invoice_recipient::RECIPIENT_SELF),
            answers.representative_contact_id,
            answers.is_payer,
        ) {
            (true, Some(parent), Some(true)) => Self::Pays(parent),
            (true, Some(parent), Some(false)) => Self::DoesNotPay(parent),
            _ => Self::Unknown,
        }
    }
}

pub(crate) fn decide_paying_parent(
    cabinet: CabinetPayingParent,
    declared: Option<Uuid>,
) -> (Option<Uuid>, bool) {
    match cabinet {
        CabinetPayingParent::Pays(parent) => {
            (Some(parent), declared.is_some_and(|other| other != parent))
        }
        CabinetPayingParent::DoesNotPay(parent) if declared == Some(parent) => (None, true),
        CabinetPayingParent::NoParent => (None, declared.is_some()),
        CabinetPayingParent::DoesNotPay(_) | CabinetPayingParent::Unknown => (declared, false),
    }
}

pub(crate) async fn paying_parent_contact(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let cabinet = CabinetPayingParent::of(
        crate::routes::lead_invoice_recipient::load_for_lead(conn, lead_id).await?,
    );
    let declared = declared_paying_parent(conn, lead_id).await?;
    let (parent, conflict) = decide_paying_parent(cabinet, declared);
    if conflict {
        tracing::warn!(
            %lead_id,
            ?cabinet,
            ?declared,
            "the cabinet's paying parent differs from the payer declaration; the cabinet's answer wins"
        );
    }
    Ok(parent)
}

pub(crate) async fn contracting_parents_of_lead(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let Some(loaded) = crate::routes::lead_representatives::load(conn, lead_id).await? else {
        return Ok(Vec::new());
    };
    let representation = &loaded.representation;
    if !representation.minor
        || representation.answers.custody() == crate::routes::lead_representatives::CUSTODY_GUARDIAN
    {
        return Ok(Vec::new());
    }
    let parents = representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .map(|person| person.id)
        .collect::<Vec<_>>();
    let contracting_parent = contracting_parent_contact(conn, lead_id).await?;
    let mut parents = only_paying_parent(parents, contracting_parent, |id| Some(*id));
    parents.sort();
    Ok(parents)
}

pub(crate) async fn contracting_parent_contact(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    if let Some(parent) = paying_parent_contact(conn, lead_id).await? {
        return Ok(Some(parent));
    }
    let converted_at: Option<Option<chrono::DateTime<chrono::Utc>>> = sqlx::query_scalar(
        "SELECT status_changed_at FROM leads WHERE id = $1 AND converted_patient_id IS NOT NULL",
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    let converted = converted_at.is_some();
    let converted_at = converted_at.flatten();
    let on = converted_at
        .map(crate::app_time::date_of)
        .unwrap_or_else(crate::app_time::today);
    let Some(loaded) = crate::routes::lead_representatives::load_on(conn, lead_id, on).await?
    else {
        return Ok(None);
    };
    let logins: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT trusted_contact_id FROM lead_portal_access
           WHERE lead_id = $1 AND kind = 'guardian' AND trusted_contact_id IS NOT NULL
             AND CASE WHEN $2 THEN $3::timestamptz IS NULL OR created_at <= $3
                      ELSE revoked_at IS NULL END
           ORDER BY created_at, id"#,
    )
    .bind(lead_id)
    .bind(converted)
    .bind(converted_at)
    .fetch_all(&mut *conn)
    .await?;
    Ok(form_parent_contact(&loaded.representation, &logins))
}

pub(crate) fn form_parent_contact(
    representation: &crate::routes::lead_representatives::Representation,
    logins: &[Uuid],
) -> Option<Uuid> {
    if !crate::document_signatures::defaults::parents_represent(representation) {
        return None;
    }
    let parents = representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .collect::<Vec<_>>();
    if parents.len() < 2 {
        return None;
    }
    let invitable = |person: &&crate::routes::lead_representatives::Representative| {
        person
            .email
            .as_deref()
            .is_some_and(|email| !email.trim().is_empty())
    };
    logins
        .iter()
        .find_map(|id| {
            parents
                .iter()
                .find(|person| person.id == *id && invitable(person))
        })
        .or_else(|| parents.iter().find(|person| invitable(person)))
        .or_else(|| parents.first())
        .map(|person| person.id)
}

pub(super) async fn declared_paying_parent(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let Some(declaration) = crate::routes::lead_payer::load_declaration(conn, lead_id).await?
    else {
        return Ok(None);
    };
    if !(declaration.is_representative()
        || (declaration.is_third_party() && !declaration.is_organisation()))
    {
        return Ok(None);
    }
    let converted_on: Option<Option<chrono::DateTime<chrono::Utc>>> = sqlx::query_scalar(
        "SELECT status_changed_at FROM leads WHERE id = $1 AND converted_patient_id IS NOT NULL",
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    let on = converted_on
        .flatten()
        .map(crate::app_time::date_of)
        .unwrap_or_else(crate::app_time::today);
    let Some(loaded) = crate::routes::lead_representatives::load_on(conn, lead_id, on).await?
    else {
        return Ok(None);
    };
    Ok(crate::routes::lead_representatives::payer_same_person(
        &loaded.representation,
        Some(&declaration),
    ))
}

pub(crate) fn only_paying_parent<T>(
    representatives: Vec<T>,
    paying_parent: Option<Uuid>,
    contact_id: impl Fn(&T) -> Option<Uuid>,
) -> Vec<T> {
    let Some(parent) = paying_parent else {
        return representatives;
    };
    if representatives.len() < 2
        || !representatives
            .iter()
            .any(|person| contact_id(person) == Some(parent))
    {
        return representatives;
    }
    representatives
        .into_iter()
        .filter(|person| contact_id(person) == Some(parent))
        .collect()
}

pub(crate) async fn narrow_patient_party_to_paying_parent(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    party: &mut crate::services::contracting_party::ContractingParty,
) -> Result<(), sqlx::Error> {
    if party.kind != PartyKind::LegalRepresentatives || party.representatives.len() < 2 {
        return Ok(());
    }
    let Some(lead_id) = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM leads WHERE converted_patient_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(patient_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(());
    };
    let contracting_parent = contracting_parent_contact(conn, lead_id).await?;
    party.representatives = only_paying_parent(
        std::mem::take(&mut party.representatives),
        contracting_parent,
        |representative| representative.source_contact_id,
    );
    Ok(())
}

pub(super) fn legal_party_block(
    layout: &mut TreatmentPlanPdfLayout,
    lines: &[String],
    role_line: &str,
) {
    for (index, line) in lines.iter().enumerate() {
        if index == 0 {
            layout.text_block(line, 11.0, true, 0.0, TreatmentPlanPdfColor::Body, 0.0, 0.6);
        } else {
            layout.text_block(
                line,
                9.5,
                false,
                0.0,
                TreatmentPlanPdfColor::Muted,
                0.0,
                0.4,
            );
        }
    }
    layout.text_block(
        role_line,
        8.5,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.8,
        0.0,
    );
}

pub(super) fn contracting_representative_lines(person: &DocPartyBlock) -> Vec<String> {
    let mut lines = vec![person.name_with_salutation_declined()];
    if let Some(birth) = person.birth_date {
        lines.push(format!("geb. am {}", birth.format("%d.%m.%Y")));
    }
    lines.extend(person.address_lines());
    for (label, value) in [("Email", &person.email), ("Tel.", &person.phone)] {
        if let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            lines.push(format!("{label}: {value}"));
        }
    }
    lines
}

pub(super) fn single_order_party_lines(party: &DocPartyBlock) -> Vec<String> {
    let mut lines = vec![party.name_with_salutation_declined()];
    if let Some(address) = party.address_line() {
        lines.push(address);
    }
    if let Some(email) = party
        .email
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        lines.push(format!("Email: {email}"));
    }
    if let Some(phone) = party
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        lines.push(format!("Tel.: {phone}"));
    }
    lines
}

pub(super) fn single_order_scope_points(item: &GeneratedContractLineItem) -> Vec<String> {
    if let Some(items) = &item.description_items {
        if items.is_empty() {
            return (!item.description.trim().is_empty())
                .then(|| item.description.trim().to_string())
                .into_iter()
                .collect();
        }
        return items
            .iter()
            .map(|item| item.text.trim().to_string())
            .filter(|text| !text.is_empty())
            .collect();
    }
    let note = item.notes.as_deref().map(str::trim).unwrap_or_default();
    let normalized_note = note.to_ascii_lowercase();
    let source = if note.is_empty()
        || normalized_note.starts_with("leistungsumfang")
        || normalized_note.contains("einschließlich folgender absätze")
    {
        item.description.trim()
    } else {
        note
    };
    if source.is_empty() {
        return Vec::new();
    }

    fn strip_list_marker(line: &str) -> (&str, bool) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("• "))
        {
            return (rest.trim(), true);
        }
        let marker_end = trimmed
            .char_indices()
            .find_map(|(index, character)| matches!(character, ')' | '.').then_some(index));
        if let Some(marker_end) = marker_end {
            let prefix = &trimmed[..marker_end];
            let rest = trimmed[marker_end + 1..].trim_start();
            if !prefix.is_empty()
                && prefix.chars().all(|character| character.is_ascii_digit())
                && !rest.is_empty()
            {
                return (rest, true);
            }
        }
        (trimmed, false)
    }

    let mut points = Vec::new();
    let mut current = String::new();
    let flush = |points: &mut Vec<String>, current: &mut String| {
        let value = current.trim();
        if !value.is_empty() {
            points.push(value.to_string());
        }
        current.clear();
    };

    for raw_line in source.replace('\r', "").lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            flush(&mut points, &mut current);
            continue;
        }
        let (content, starts_new_point) = strip_list_marker(line);
        if starts_new_point {
            flush(&mut points, &mut current);
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(content);
    }
    flush(&mut points, &mut current);
    points
}

pub(super) fn build_single_order_pdf(
    context: &GeneratedSingleOrderContext,
    fallback_document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let document_reference = legal_document_reference(
        Some(context.order_number.as_str()),
        fallback_document_reference,
    );
    let mut layout = legal_document_pdf_layout(&document_reference, &context.agency, regular, bold);
    let scope_points_by_item = context
        .line_items
        .iter()
        .map(single_order_scope_points)
        .collect::<Vec<_>>();
    let mut next_scope_number = 1usize;
    let scope_ranges = scope_points_by_item
        .iter()
        .map(|points| {
            let start = next_scope_number;
            next_scope_number += points.len();
            (start, next_scope_number.saturating_sub(1))
        })
        .collect::<Vec<_>>();

    let title = context.title_override.clone().unwrap_or_else(|| {
        format!(
            "{}. {} VOM {} ZUM RAHMENDIENSTLEISTUNGSVERTRAG VOM {}",
            context.order_sequence,
            admin_doc_label(&context.language, "single_order_title").to_uppercase(),
            fmt_de_date(context.order_date),
            fmt_de_date(context.contract_date)
        )
    });
    layout.text_block_centered(&title, 16.0, true, TreatmentPlanPdfColor::Body, 0.0, 3.5);
    let contract_number = context
        .contract_number
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let mut meta_lines = Vec::new();
    if !context.order_number.trim().is_empty() {
        meta_lines.push(format!("Auftragsnummer: {}", context.order_number));
    }
    if let Some(contract_number) = contract_number {
        meta_lines.push(format!(
            "Rahmendienstleistungsvertrag Nr.: {contract_number}"
        ));
    }
    if !meta_lines.is_empty() {
        let last_index = meta_lines.len() - 1;
        for (index, line) in meta_lines.iter().enumerate() {
            layout.text_block_centered(
                line,
                10.0,
                false,
                TreatmentPlanPdfColor::Muted,
                0.0,
                if index == last_index { 4.0 } else { 0.0 },
            );
        }
    }

    layout.text_block(
        "zwischen",
        9.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.0,
        1.2,
    );
    let party_groups = context.contracting.party_line_groups(&context.party);
    let last_group = party_groups.len().saturating_sub(1);
    for (index, lines) in party_groups.iter().enumerate() {
        if index > 0 {
            layout.text_block(
                "und",
                9.0,
                false,
                0.0,
                TreatmentPlanPdfColor::Muted,
                0.8,
                0.8,
            );
        }
        if index == last_group {
            let mut lines = lines.clone();
            lines.extend(context.contracting.beneficiary_lines(&context.party));
            legal_party_block(&mut layout, &lines, context.contracting.role_line());
        } else {
            legal_party_block(&mut layout, lines, "");
        }
    }
    layout.text_block(
        "und",
        9.0,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        2.0,
        1.2,
    );
    legal_party_block(
        &mut layout,
        &legal_agency_block_lines(&context.agency),
        "– nachfolgend „Auftragnehmer“ genannt –",
    );
    layout.text_block(
        "– nachfolgend „Auftraggeber“ und „Auftragnehmer“ gemeinsam „Vertragsparteien“ genannt –",
        8.5,
        false,
        0.0,
        TreatmentPlanPdfColor::Muted,
        0.8,
        4.0,
    );

    layout.page_break();
    admin_heading(&mut layout, "Präambel");
    admin_block(
        &mut layout,
        &format!(
            "Zwischen dem Auftraggeber und Auftragnehmer wurde am {} ein Rahmendienstleistungsvertrag (im Folgenden „Rahmendienstleistungsvertrag“ genannt) geschlossen.",
            fmt_de_date(context.contract_date)
        ),
        0.0,
        1.0,
    );
    admin_block(
        &mut layout,
        "Die in diesem Rahmendienstleistungsvertrag vereinbarten Beratungs- und Dienstleistungen werden auf Basis von Einzelaufträgen durch den Auftragnehmer erbracht. Vor diesem Hintergrund vereinbaren die Vertragspartner folgenden Einzelauftrag:",
        0.0,
        2.0,
    );

    admin_heading(&mut layout, "I. Leistungsumfang");
    admin_block(
        &mut layout,
        "Im Zuge der vorliegenden Beauftragung sind durch den Auftragnehmer folgende Leistungen zu erbringen:",
        0.0,
        1.0,
    );
    let mut scope_number = 1usize;
    for points in &scope_points_by_item {
        for point in points {
            admin_block(&mut layout, &format!("{scope_number}. {point}"), 0.0, 1.0);
            scope_number += 1;
        }
    }
    admin_block(
        &mut layout,
        if context.payer.is_some() {
            "Der konkrete Leistungsumfang beschränkt sich auf die im zugehörigen Kostenvoranschlag ausgewiesenen, vom Auftraggeber ausgewählten Leistungen."
        } else {
            "Der konkrete Leistungsumfang beschränkt sich auf die in Abschnitt II aufgeführten, vom Auftraggeber ausgewählten Leistungen und den zugehörigen Kostenvoranschlag."
        },
        0.0,
        2.0,
    );

    admin_heading(
        &mut layout,
        if context.payer.is_some() {
            "II. Vergütungsvereinbarung, Kostenübernahme durch Dritte und aufschiebende Bedingung für die Wirksamkeit des Einzelauftrags"
        } else {
            "II. Vergütungsvereinbarung"
        },
    );
    admin_block(
        &mut layout,
        if context.payer.is_some() {
            "Für diese Auftragserfüllung wird folgendes vereinbart:"
        } else {
            "1. Für diese Auftragserfüllung wird folgende Vergütung vereinbart:"
        },
        0.0,
        1.0,
    );
    if let Some(payer) = context.payer.as_ref() {
        let payer_birth = payer
            .birth_date
            .map(|value| format!(", geb. am {}", value.format("%d.%m.%Y")))
            .unwrap_or_default();
        admin_block(
            &mut layout,
            &format!(
                "Die im Rahmen dieses Einzelauftrags gemäß Rahmendienstleistungsvertrag vom {} anfallenden Kosten übernimmt ein Dritter – {}{} – (nachfolgend „Kostenübernehmer“) in voller Höhe. Der Kostenübernehmer tritt den Zahlungsverpflichtungen des Auftraggebers aus diesem Einzelauftrag durch eine gesonderte Kostenübernahmeerklärung als Gesamtschuldner bei (Schuldbeitritt).",
                fmt_de_date(context.contract_date),
                payer.name_with_salutation(),
                payer_birth
            ),
            0.0,
            1.5,
        );
        admin_block(
            &mut layout,
            &format!(
                "Der Auftraggeber bleibt neben dem Kostenübernehmer zur Zahlung verpflichtet; eine befreiende Schuldübernahme findet nicht statt. Seine übrigen Pflichten gemäß § 2 des Rahmendienstleistungsvertrages vom {} bleiben unberührt.",
                fmt_de_date(context.contract_date)
            ),
            0.0,
            1.5,
        );
        admin_block(
            &mut layout,
            "Dieser Einzelauftrag tritt erst dann in Kraft und entfaltet keine Rechtswirkung, solange dem Auftragnehmer keine schriftliche und rechtsverbindlich unterzeichnete Kostenübernahmeerklärung durch den benannten Kostenübernehmer vorliegt. Erst mit Zugang dieser Erklärung beim Auftragnehmer gilt der Einzelauftrag als wirksam zustande gekommen.",
            0.0,
            1.5,
        );
        admin_block(
            &mut layout,
            "Der Auftraggeber erklärt sich ausdrücklich damit einverstanden, dass der Auftragnehmer dem benannten Kostenübernehmer die für die Durchführung und Abrechnung des Einzelauftrags erforderlichen personenbezogenen Daten des Auftraggebers (insbesondere Name, Anschrift, Kontaktdaten sowie Informationen zur beauftragten Leistung) übermittelt. Die Datenweitergabe erfolgt ausschließlich zweckgebunden im Rahmen dieses Vertragsverhältnisses und auf Grundlage der Einwilligung des Auftraggebers gemäß Art. 6 Abs. 1 lit. a DSGVO.",
            0.0,
            2.0,
        );
    } else {
        if context.line_items.is_empty() {
            admin_block(
                &mut layout,
                "Die Vergütung richtet sich nach den Regelungen des Rahmendienstleistungsvertrages und dem zugehörigen Kostenvoranschlag.",
                0.0,
                2.0,
            );
        } else {
            layout.ensure_space(45.0);
            layout.table_header_row(&[
                ("Leistungen", 80.0, PdfCellAlign::Left),
                ("Honorar*", 40.0, PdfCellAlign::Left),
                ("Anmerkung", 54.0, PdfCellAlign::Left),
            ]);
            for (item_index, item) in context.line_items.iter().enumerate() {
                let fee = cost_coverage_money_cell(&item.unit_price)
                    .unwrap_or_else(|| "____________".to_string());
                let annotation = scope_ranges
                    .get(item_index)
                    .filter(|(start, end)| start <= end)
                    .map(|(start, end)| {
                        let references = (*start..=*end)
                            .map(|value| value.to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!(
                            "Einschließlich folgender Absätze aus dem (I) Leistungsumfang: {references}."
                        )
                    })
                    .unwrap_or_default();
                layout.table_row_aligned(
                    &[
                        (item.description.trim(), 80.0, PdfCellAlign::Left),
                        (&fee, 40.0, PdfCellAlign::Left),
                        (&annotation, 54.0, PdfCellAlign::Left),
                    ],
                    false,
                    false,
                );
            }
            let priced_items = context.line_items.iter().collect::<Vec<_>>();
            admin_block(
                &mut layout,
                &format!(
                    "*{} Der konkrete Aufwand wird im Kostenvoranschlag zu diesem Einzelauftrag ausgewiesen.",
                    contract_vat_note(&priced_items)
                ),
                7.0,
                1.5,
            );
            let mut clause = 2;
            if context.has_flat_fee {
                admin_block(
                    &mut layout,
                    "2. Die Pauschale für die Kommunikation mit den Ärzten und die Koordination der Behandlungen ist in voller Höhe zu zahlen, unabhängig davon, wie viele Ärzte tatsächlich konsultiert worden sind.",
                    0.0,
                    1.0,
                );
                clause += 1;
            }
            admin_block(
                &mut layout,
                &format!(
                    "{clause}. Die Parteien sind sich einig, dass sich die Vergütung auf die unter § 1 genannten Leistungen bezieht. Den Parteien steht es frei, jederzeit Folgeaufträge unter Geltung der Regelungen des Dienstleistungsvertrages abzuschließen."
                ),
                0.0,
                1.0,
            );
            admin_block(
                &mut layout,
                &format!(
                    "{}. Im Übrigen gelten die Regelungen des § 2 des Rahmendienstleistungsvertrages.",
                    clause + 1
                ),
                0.0,
                1.5,
            );
        }
    }

    for (heading, body) in [
        (
            "III. Fortgeltung",
            "Im Übrigen gelten die Regelungen des Rahmendienstleistungsvertrag mit allen enthaltenden Regelungen und Bestandteilen unverändert fort.",
        ),
        (
            "IV. Anwendbares Recht",
            "Auf diesen Vertrag ist ausschließlich das deutsche Recht anzuwenden.",
        ),
        (
            "V. Erfüllungsort",
            "Erfüllungsort für sämtliche Leistungen ist München.",
        ),
        (
            "VI. Gerichtstand",
            "Ausschließlicher Gerichtstand für alle, sich aus dem Vertragsverhältnis ergebenden Streitigkeiten, ist München, Deutschland.",
        ),
        (
            "VII. Änderungen und Ergänzungen",
            "Die Parteien vereinbaren, dass das Schriftformerfordernis für diesen Einzelauftrag als gewahrt gilt, sofern beide Parteien diesen mittels eines anerkannten elektronischen Signaturtools, wie beispielsweise Skribble, unterzeichnen. Kurzfristige Änderungen oder Ergänzungen des festgelegten Leistungsumfangs dieses Einzelauftrags können hingegen per E-Mail vereinbart werden.",
        ),
        (
            "VIII. Salvatorische Klausel",
            "Sollten einzelne Bestimmungen dieses Vertrages ganz oder teilweise unwirksam sein oder werden, so wird hierdurch die Wirksamkeit der übrigen Bestimmungen nicht berührt. Anstelle der unwirksamen Bestimmung gilt diejenige wirksame Bestimmung als vereinbart, die dem Sinn und Zweck der unwirksamen Bestimmung am nächsten kommt.",
        ),
    ] {
        admin_heading(&mut layout, heading);
        admin_block(&mut layout, body, 0.0, 1.0);
    }

    admin_heading(
        &mut layout,
        "IX. Bestandteile des Einzelauftrages und Rangfolge",
    );
    let order_components = context
        .order_components
        .as_deref()
        .into_iter()
        .flat_map(str::lines)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    if order_components.is_empty() {
        admin_block(&mut layout, "Keine", 0.0, 2.0);
    } else {
        let last_index = order_components.len() - 1;
        for (index, component) in order_components.into_iter().enumerate() {
            admin_block(
                &mut layout,
                component,
                0.0,
                if index == last_index { 2.0 } else { 0.5 },
            );
        }
    }

    let party_name = context.party.name_with_salutation();
    let agency_signature_name = agency_legal_name(&context.agency);
    contract_signature_rows(
        &mut layout,
        &context.contracting.signers(&party_name),
        context.party_sign_place.as_deref(),
        context.party_sign_date,
        AdminSignatureParty {
            place: context.agency_sign_place.as_deref(),
            date: context.agency_sign_date,
            name: &agency_signature_name,
            role: "Auftragnehmer",
            anchor: None,
        },
    );

    let _ = &context.patient_pid;
    Ok(finalize_generated_pdf(document, layout))
}

#[cfg(test)]
mod paying_parent_rule_tests {
    use super::{CabinetPayingParent as Cabinet, decide_paying_parent};
    use uuid::Uuid;

    #[test]
    fn the_cabinet_answer_wins_and_the_declaration_fills_its_gap() {
        let (mother, father) = (Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(
            decide_paying_parent(Cabinet::Unknown, Some(father)),
            (Some(father), false)
        );
        assert_eq!(decide_paying_parent(Cabinet::Unknown, None), (None, false));
        assert_eq!(
            decide_paying_parent(Cabinet::DoesNotPay(mother), Some(father)),
            (Some(father), false)
        );
        assert_eq!(
            decide_paying_parent(Cabinet::Pays(mother), Some(mother)),
            (Some(mother), false)
        );
        assert_eq!(
            decide_paying_parent(Cabinet::Pays(mother), Some(father)),
            (Some(mother), true)
        );
        assert_eq!(
            decide_paying_parent(Cabinet::Pays(mother), None),
            (Some(mother), false)
        );
        assert_eq!(
            decide_paying_parent(Cabinet::DoesNotPay(mother), Some(mother)),
            (None, true)
        );
        assert_eq!(
            decide_paying_parent(Cabinet::NoParent, Some(mother)),
            (None, true)
        );
    }
}
