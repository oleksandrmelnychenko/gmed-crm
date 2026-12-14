use super::*;

pub(crate) fn following_payer(
    recipient: &Recipient,
    declaration: &Declaration,
    paying_parent: Option<Uuid>,
) -> Option<Recipient> {
    if let (Some(parent), false, Some(current)) = (
        paying_parent,
        recipient.is_third_party(),
        recipient.representative_contact_id,
    ) && parent != current
    {
        return Some(Recipient {
            recipient: Some(RECIPIENT_SELF.into()),
            is_payer: Some(true),
            representative_contact_id: Some(parent),
            ..Recipient::default()
        });
    }
    if recipient.is_payer != Some(true) {
        let names_the_payer = paying_parent.is_some()
            && !recipient.is_third_party()
            && recipient.representative_contact_id == paying_parent;
        return names_the_payer.then(|| Recipient {
            is_payer: Some(true),
            ..recipient.clone()
        });
    }
    let mut next = recipient.clone();
    let paying_parent = paying_parent.is_some();
    match (recipient.is_third_party(), declaration.is_third_party()) {
        (true, true) => {
            let organisation = declaration.is_organisation();
            next.recipient_type = Some(
                if organisation {
                    RECIPIENT_TYPE_ORGANISATION
                } else {
                    RECIPIENT_TYPE_PERSON
                }
                .to_string(),
            );
            next.organisation_name = declaration
                .organisation_name
                .clone()
                .filter(|_| organisation);
            next.first_name = declaration.first_name.clone().filter(|_| !organisation);
            next.last_name = declaration.last_name.clone().filter(|_| !organisation);
            next.address_supplement = declaration.address_supplement.clone();
            next.street = declaration.street.clone();
            next.zip = declaration.zip.clone();
            next.city = declaration.city.clone();
            next.country = declaration.country.clone();
            next.email = declaration.email.clone();
            next.phone = declaration.phone.clone();
            next.legacy_name = None;
        }
        (true, false) => {
            next = Recipient {
                recipient: Some(RECIPIENT_SELF.into()),
                is_payer: Some(true),
                representative_contact_id: declaration.payer_representative_id,
                ..Recipient::default()
            };
        }
        (false, _) if !payer_fits(recipient, Some(declaration), paying_parent) => {
            next.is_payer = Some(false);
        }
        _ => return None,
    }
    (next != *recipient).then_some(next)
}

pub(crate) async fn follow_staff_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let Some(stored) = load(&mut *conn, lead_id).await? else {
        return Ok(());
    };
    let representation = crate::routes::lead_representatives::load(&mut *conn, lead_id)
        .await?
        .unwrap_or_default()
        .representation;
    let paying_parent =
        crate::routes::lead_representatives::payer_same_person(&representation, Some(declaration));
    let mut resolved = stored.clone();
    let _ = resolve_parent(&mut resolved, &representation);
    let Some(mut next) = following_payer(&resolved, declaration, paying_parent) else {
        return Ok(());
    };
    let _ = resolve_parent(&mut next, &representation);
    store(&mut *conn, lead_id, &next, actor).await?;
    crate::audit::write_in_transaction(
        conn,
        &crate::audit::domain_event(
            "update_lead_invoice_recipient",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({
                "lead_id": lead_id,
                "fields": changed_keys(&stored, &next),
                "reason": "payer_changed_by_staff",
            }),
        ),
    )
    .await
}

pub(crate) async fn follow_paying_parent(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let Some(stored) = load(&mut *conn, lead_id).await? else {
        return Ok(());
    };
    let representation = crate::routes::lead_representatives::load(&mut *conn, lead_id)
        .await?
        .unwrap_or_default()
        .representation;
    let declaration = lead_payer::load_declaration(&mut *conn, lead_id).await?;
    let Some(paying) = crate::routes::lead_representatives::payer_same_person(
        &representation,
        declaration.as_ref(),
    ) else {
        return Ok(());
    };
    let mut resolved = stored.clone();
    let _ = resolve_parent(&mut resolved, &representation);
    if resolved.is_third_party()
        || resolved.recipient.as_deref() != Some(RECIPIENT_SELF)
        || resolved
            .representative_contact_id
            .is_none_or(|named| named == paying)
    {
        return Ok(());
    }
    let mut next = Recipient {
        recipient: Some(RECIPIENT_SELF.into()),
        is_payer: Some(true),
        representative_contact_id: Some(paying),
        ..Recipient::default()
    };
    let _ = resolve_parent(&mut next, &representation);
    store(&mut *conn, lead_id, &next, actor).await?;
    crate::audit::write_in_transaction(
        conn,
        &crate::audit::domain_event(
            "update_lead_invoice_recipient",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({
                "lead_id": lead_id,
                "fields": changed_keys(&resolved, &next),
                "reason": "paying_parent_receives_the_invoice",
            }),
        ),
    )
    .await
}

pub(crate) fn resolve_parent(
    recipient: &mut Recipient,
    representation: &crate::routes::lead_representatives::Representation,
) -> Result<(), FieldError> {
    let id = match recipient.representative_contact_id {
        Some(id) => id,
        None if representation.minor && recipient.recipient.as_deref() == Some(RECIPIENT_SELF) => {
            let parents: Vec<_> = representation
                .representatives
                .iter()
                .filter(|person| matches!(person.slot, Some("rep1" | "rep2")))
                .collect();
            if parents.len() != 1 {
                return Ok(());
            }
            recipient.representative_contact_id = Some(parents[0].id);
            parents[0].id
        }
        None => return Ok(()),
    };
    let person = representation
        .representatives
        .iter()
        .find(|person| person.id == id && matches!(person.slot, Some("rep1" | "rep2")));
    let Some(person) = person
        .filter(|_| representation.minor && recipient.recipient.as_deref() == Some(RECIPIENT_SELF))
    else {
        return Err(field_error(
            "recipient_representative_id",
            "Choose a current parent or legal guardian of this child",
        ));
    };
    recipient.recipient_type = Some(RECIPIENT_TYPE_PERSON.into());
    recipient.first_name = Some(person.first_name.clone());
    recipient.last_name = Some(person.last_name.clone());
    recipient.address_supplement = person.extras.address_supplement.clone();
    recipient.street = person.extras.street.clone();
    recipient.zip = person.extras.zip.clone();
    recipient.city = person.extras.city.clone();
    recipient.country = person
        .extras
        .country
        .as_deref()
        .and_then(crate::services::lead_guardian_identity::iso_country);
    recipient.phone = person.phone.clone();
    recipient.parent_email = person.email.clone();
    recipient.parent_date_of_birth = person.date_of_birth;
    Ok(())
}

pub(crate) fn default_parent_to_viewer(
    recipient: &mut Recipient,
    representation: &crate::routes::lead_representatives::Representation,
    user_id: Uuid,
) {
    if !representation.minor
        || recipient.recipient.as_deref() != Some(RECIPIENT_SELF)
        || recipient.representative_contact_id.is_some()
    {
        return;
    }
    if let Some(person) = representation.representatives.iter().find(|person| {
        matches!(person.slot, Some("rep1" | "rep2")) && person.login_user_ids.contains(&user_id)
    }) {
        recipient.representative_contact_id = Some(person.id);
    }
}

pub(crate) fn parent_choice_missing(
    recipient: &Recipient,
    representation: &crate::routes::lead_representatives::Representation,
) -> bool {
    if !representation.minor || recipient.recipient.as_deref() != Some(RECIPIENT_SELF) {
        return false;
    }
    let parents: Vec<_> = representation
        .representatives
        .iter()
        .filter(|person| matches!(person.slot, Some("rep1" | "rep2")))
        .collect();
    match recipient.representative_contact_id {
        Some(id) => !parents.iter().any(|person| person.id == id),
        None => parents.len() > 1,
    }
}

pub(crate) fn parent_recipient_missing(
    recipient: &Recipient,
    representation: &crate::routes::lead_representatives::Representation,
) -> Vec<String> {
    if parent_choice_missing(recipient, representation) {
        return vec!["recipient_representative_id".into()];
    }
    Vec::new()
}

pub(crate) fn payer_fits(
    recipient: &Recipient,
    declaration: Option<&Declaration>,
    paying_parent: bool,
) -> bool {
    let Some(declaration) = declaration else {
        return false;
    };
    let third_party = declaration.is_third_party();
    if declaration.is_representative() {
        if !paying_parent {
            return false;
        }
        return match (
            recipient.recipient.as_deref(),
            recipient.representative_contact_id,
            recipient.is_payer,
        ) {
            (Some(RECIPIENT_SELF), Some(parent), Some(true)) => {
                declaration.payer_representative_id == Some(parent)
            }
            (Some(RECIPIENT_SELF), Some(parent), Some(false)) => {
                declaration.payer_representative_id != Some(parent)
            }
            (Some(RECIPIENT_SELF), None, Some(true)) => true,
            (Some(RECIPIENT_THIRD_PARTY), _, Some(false)) => true,
            _ => false,
        };
    }
    if recipient.recipient.as_deref() == Some(RECIPIENT_SELF)
        && recipient.representative_contact_id.is_some()
    {
        let same = !declaration.is_organisation()
            && match (
                recipient.parent_email.as_deref(),
                declaration.email.as_deref(),
            ) {
                (Some(parent), Some(payer)) if !parent.is_empty() && !payer.is_empty() => {
                    parent.trim().eq_ignore_ascii_case(payer.trim())
                }
                _ => {
                    recipient.parent_date_of_birth.is_some()
                        && recipient.parent_date_of_birth == declaration.date_of_birth
                        && match (recipient.name(), declaration.payer_name()) {
                            (Some(recipient), Some(payer)) => same_name(&recipient, &payer),
                            _ => false,
                        }
                }
            };
        return match recipient.is_payer {
            Some(true) => third_party && same,
            Some(false) => third_party && !same,
            None => false,
        };
    }
    match (recipient.recipient.as_deref(), recipient.is_payer) {
        (Some(RECIPIENT_SELF), Some(true)) => !third_party || paying_parent,
        (Some(RECIPIENT_SELF), Some(false)) => third_party && !paying_parent,
        (Some(RECIPIENT_THIRD_PARTY), Some(true)) => {
            recipient_matches_payer(recipient, declaration)
        }
        (Some(RECIPIENT_THIRD_PARTY), Some(false)) => {
            !third_party
                || match (declaration.payer_name(), recipient.name()) {
                    (Some(payer), Some(name)) => !same_name(&payer, &name),
                    _ => true,
                }
        }
        _ => false,
    }
}

pub(crate) fn recipient_matches_payer(recipient: &Recipient, declaration: &Declaration) -> bool {
    if !recipient.is_third_party()
        || !declaration.is_third_party()
        || recipient.recipient_type.is_none()
        || recipient.is_organisation() != declaration.is_organisation()
    {
        return false;
    }
    if !recipient.is_organisation()
        && (recipient
            .first_name
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
            || recipient
                .last_name
                .as_deref()
                .is_none_or(|s| s.trim().is_empty()))
    {
        return false;
    }
    match (recipient.name(), declaration.payer_name()) {
        (Some(recipient), Some(payer)) => same_name(&recipient, &payer),
        _ => false,
    }
}

pub(crate) fn same_name(left: &str, right: &str) -> bool {
    let normalized = |value: &str| {
        value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    normalized(left) == normalized(right)
}

pub(crate) fn payer_input_for_recipient(
    recipient: &Recipient,
    representation: &crate::routes::lead_representatives::Representation,
    stored: Option<&Declaration>,
) -> Option<Value> {
    if recipient.is_payer != Some(true) {
        return None;
    }
    let paying_parent =
        crate::routes::lead_representatives::payer_same_person(representation, stored).is_some();
    if payer_fits(recipient, stored, paying_parent) {
        return None;
    }
    let filled = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    match recipient.recipient.as_deref()? {
        RECIPIENT_SELF if representation.minor => {
            let parent = recipient.representative_contact_id?;
            Some(json!({
                "payer_kind": lead_payer::PAYER_KIND_REPRESENTATIVE,
                "payer_representative_id": parent,
            }))
        }
        RECIPIENT_SELF => recipient
            .representative_contact_id
            .is_none()
            .then(|| json!({ "payer_kind": lead_payer::PAYER_KIND_SELF })),
        RECIPIENT_THIRD_PARTY if stored.is_some_and(Declaration::is_third_party) => None,
        RECIPIENT_THIRD_PARTY => {
            let organisation = recipient.recipient_type.as_deref()? == RECIPIENT_TYPE_ORGANISATION;
            let mut input = json!({
                "payer_kind": lead_payer::PAYER_KIND_THIRD_PARTY,
                "address_supplement": filled(&recipient.address_supplement),
                "street": filled(&recipient.street),
                "zip": filled(&recipient.zip),
                "city": filled(&recipient.city),
                "country": recipient.country,
                "email": filled(&recipient.email),
                "phone": filled(&recipient.phone),
            });
            if organisation {
                let name = filled(&recipient.organisation_name)?;
                input["payer_type"] = json!("organisation");
                input["organisation_name"] = json!(name);
            } else {
                let first = filled(&recipient.first_name)?;
                let last = filled(&recipient.last_name)?;
                input["payer_type"] = json!(lead_payer::PAYER_TYPE_PERSON);
                input["relationship_kind"] = json!(recipient.relationship_kind);
                input["relationship"] = json!(filled(&recipient.relationship));
                input["first_name"] = json!(first);
                input["last_name"] = json!(last);
            }
            Some(input)
        }
        _ => None,
    }
}

pub(crate) fn replaces_third_party_payer(
    recipient: &Recipient,
    representation: &crate::routes::lead_representatives::Representation,
    stored: Option<&Declaration>,
) -> bool {
    stored.is_some_and(Declaration::is_third_party)
        && !recipient.is_third_party()
        && payer_input_for_recipient(recipient, representation, stored).is_some()
}

pub(crate) async fn record_as_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
    access_kind: &str,
    recipient: &Recipient,
    representation: &crate::routes::lead_representatives::Representation,
    stored: Option<&Declaration>,
) -> Result<Option<Declaration>, sqlx::Error> {
    let Some(input) = payer_input_for_recipient(recipient, representation, stored) else {
        return Ok(None);
    };
    if crate::routes::lead_payer_link::answered_by_payer(&mut *conn, lead_id, stored).await? {
        return Ok(None);
    }
    let input: lead_payer::PortalPayerInput = match serde_json::from_value(input) {
        Ok(input) => input,
        Err(error) => {
            tracing::warn!(%error, %lead_id, "invoice recipient as payer: body not read");
            return Ok(None);
        }
    };
    match lead_payer::save_from_portal(
        conn,
        lead_id,
        actor,
        access_kind,
        &input,
        crate::app_time::today(),
    )
    .await
    {
        Ok(saved) => Ok(saved),
        Err(lead_payer::PortalPayerError::Invalid { code, field }) => {
            tracing::info!(%lead_id, code, field, "invoice recipient not recorded as payer");
            Ok(None)
        }
        Err(lead_payer::PortalPayerError::Database(error)) => Err(error),
    }
}

pub(crate) fn payer_question_reached(recipient: &Recipient) -> bool {
    recipient.recipient.is_some() && recipient.is_payer.is_some()
}

pub(crate) fn missing(recipient: &Recipient) -> Vec<&'static str> {
    let mut missing = Vec::new();
    let Some(answer) = recipient.recipient.as_deref() else {
        return vec!["invoice_recipient"];
    };
    let blank =
        |value: &Option<String>| value.as_deref().is_none_or(|value| value.trim().is_empty());
    let legacy = recipient.legacy_name.is_some();
    if answer == RECIPIENT_THIRD_PARTY {
        match recipient.recipient_type.as_deref() {
            None if legacy => {}
            None => missing.push("recipient_type"),
            Some(RECIPIENT_TYPE_ORGANISATION) => {
                if blank(&recipient.organisation_name) {
                    missing.push("recipient_organisation_name");
                }
                if recipient.is_payer == Some(true) {
                    if blank(&recipient.legal_form) {
                        missing.push("recipient_legal_form");
                    }
                    if blank(&recipient.contact_name) {
                        missing.push("recipient_contact_name");
                    }
                }
            }
            Some(_) => {
                if blank(&recipient.first_name) {
                    missing.push("recipient_first_name");
                }
                if blank(&recipient.last_name) {
                    missing.push("recipient_last_name");
                }
            }
        }
        for (key, value) in [
            ("recipient_street", &recipient.street),
            ("recipient_zip", &recipient.zip),
            ("recipient_city", &recipient.city),
        ] {
            if blank(value) {
                missing.push(key);
            }
        }
        if recipient.country.is_none() {
            missing.push("recipient_country");
        }
        match recipient.recipient_type.as_deref() {
            Some(RECIPIENT_TYPE_ORGANISATION) => {
                if recipient.is_payer != Some(true) && blank(&recipient.payment_reason) {
                    missing.push("recipient_payment_reason");
                }
            }
            Some(_) => match recipient.relationship_kind.as_deref() {
                None => missing.push("recipient_relationship_kind"),
                Some(RELATIONSHIP_KIND_OTHER) if blank(&recipient.relationship) => {
                    missing.push("recipient_relationship");
                }
                Some(_) => {}
            },
            None => {}
        }
    }
    if recipient.is_payer.is_none() {
        missing.push("invoice_recipient_is_payer");
    }
    missing
}
