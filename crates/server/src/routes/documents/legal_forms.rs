use super::*;

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::single_order_pdf::{
    build_single_order_pdf, contract_signature_rows, contracting_representative_lines,
    legal_party_block, single_order_party_lines, single_order_scope_points,
};
#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::types::{
    ContractSigner, ContractingDoc, contracting_representative_block,
    explicit_representative_sign_place, resolve_contract_party_sign_place,
};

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
