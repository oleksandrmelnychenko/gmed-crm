use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ExistingRelation {
    pub(super) id: Uuid,
    pub(super) related_patient_id: Option<Uuid>,
    pub(super) related_name: String,
    pub(super) relation_type: String,
    pub(super) source_contact_id: Option<Uuid>,
}

pub(super) fn same_relation_group(left: &str, right: &str) -> bool {
    let parent = |value: &str| matches!(value, "parent" | "mother" | "father");
    left == right || (parent(left) && parent(right))
}

pub(super) fn matching_relation(
    existing: &[ExistingRelation],
    taken: &[Uuid],
    contact_id: Option<Uuid>,
    related_patient_id: Option<Uuid>,
    name: &str,
    relation_type: &str,
) -> Option<Uuid> {
    let free = || {
        existing
            .iter()
            .filter(|relation| !taken.contains(&relation.id))
    };
    if let Some(contact_id) = contact_id
        && let Some(relation) = free().find(|relation| {
            relation.id == contact_id || relation.source_contact_id == Some(contact_id)
        })
    {
        return Some(relation.id);
    }
    let candidates = free()
        .filter(|relation| same_relation_group(&relation.relation_type, relation_type))
        .filter(|relation| {
            relation.source_contact_id.is_none() || relation.source_contact_id == contact_id
        })
        .collect::<Vec<_>>();
    if let Some(person) = related_patient_id
        && let Some(relation) = candidates
            .iter()
            .find(|relation| relation.related_patient_id == Some(person))
    {
        return Some(relation.id);
    }
    let named = candidates
        .iter()
        .filter(|relation| {
            relation.related_patient_id.is_none()
                || relation.related_patient_id == related_patient_id
        })
        .filter(|relation| {
            crate::routes::lead_portal_guardians::compatible_person_name(
                &relation.related_name,
                name,
            )
        })
        .collect::<Vec<_>>();
    if let Some(exact) = named.iter().find(|relation| {
        crate::routes::lead_portal_guardians::same_person_name(&relation.related_name, name)
    }) {
        return Some(exact.id);
    }
    match named.as_slice() {
        [single] => Some(single.id),
        _ => None,
    }
}

pub(super) fn relation_citizenships_by_contact(
    identities: Vec<crate::services::lead_guardian_identity::CanonicalGuardianIdentity>,
) -> std::collections::HashMap<Uuid, Vec<String>> {
    identities
        .into_iter()
        .filter_map(|identity| {
            let contact_id = identity.contact_id?;
            let codes = identity
                .citizenships
                .into_iter()
                .filter(|code| crate::services::citizenships::is_country_code(code))
                .collect::<Vec<_>>();
            (!codes.is_empty()).then_some((contact_id, codes))
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) struct LeadConversionTransfer<'a> {
    pub(super) lead_id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) actor_id: Uuid,
    pub(super) pid: &'a str,
    pub(super) previous_status: &'a str,
    pub(super) lead_notes: Option<&'a str>,
    pub(super) selected_work_type_ids: &'a [Uuid],
    pub(super) requested_work_type_language: Option<&'a str>,
    pub(super) email_consent: Option<bool>,
    pub(super) whatsapp_consent: Option<bool>,
    pub(super) demo_onboarding: Option<&'a Value>,
}

pub(super) async fn mark_default_payer_relation_in_tx(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    paying_relation_id: Uuid,
) -> Result<Option<(Uuid, Option<Uuid>)>, sqlx::Error> {
    let previous = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE patient_relations SET is_default_payer = false
           WHERE patient_id = $1 AND is_default_payer AND id <> $2
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(paying_relation_id)
    .fetch_optional(&mut *conn)
    .await?;
    let marked = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE patient_relations
           SET is_default_payer = true
           WHERE id = $2 AND patient_id = $1 AND NOT is_default_payer
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(paying_relation_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(marked.map(|relation_id| (relation_id, previous)))
}

pub(super) async fn transfer_lead_contacts_and_relations_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
    actor_id: Uuid,
    contacts: &[LeadPatientContact],
    trusted_contacts: &Value,
) -> Result<(), axum::response::Response> {
    for contact in contacts {
        if let Err(error) = sqlx::query(
            r#"INSERT INTO patient_contacts
                      (patient_id, contact_kind, contact_type, value, is_primary, notes)
               SELECT $1, $2, $3, $4,
                      $5 AND NOT EXISTS (
                          SELECT 1 FROM patient_contacts primary_contact
                          WHERE primary_contact.patient_id = $1
                            AND primary_contact.contact_kind = $2
                            AND primary_contact.is_primary
                      ),
                      $6
               WHERE NOT EXISTS (
                   SELECT 1 FROM patient_contacts existing
                   WHERE existing.patient_id = $1
                     AND existing.contact_kind = $2
                     AND CASE WHEN $2 = 'phone'
                              THEN regexp_replace(phone_digits(existing.value), '^00', '')
                                   = regexp_replace(phone_digits($4), '^00', '')
                              ELSE lower(btrim(existing.value)) = lower(btrim($4))
                         END
               )"#,
        )
        .bind(patient_id)
        .bind(contact.contact_kind)
        .bind(contact.contact_type)
        .bind(&contact.value)
        .bind(contact.is_primary)
        .bind(contact.notes.as_deref())
        .execute(&mut **tx)
        .await
        {
            tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "transfer lead contact");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    }

    let representatives_on_file = match crate::routes::lead_representatives::load(tx, lead_id).await
    {
        Ok(loaded) => loaded.unwrap_or_default(),
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load lead representation for conversion");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    };
    let payer_declaration = match crate::routes::lead_payer::load_declaration(tx, lead_id).await {
        Ok(declaration) => declaration,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load payer declaration for conversion");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    };
    let paying_parent = crate::routes::lead_representatives::payer_same_person(
        &representatives_on_file.representation,
        payer_declaration.as_ref(),
    );
    let invoice_recipient = match crate::routes::lead_invoice_recipient::load_for_lead(tx, lead_id)
        .await
    {
        Ok(recipient) => recipient,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load invoice recipient for conversion");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    };
    let recipient_parent = invoice_recipient
        .as_ref()
        .filter(|recipient| !recipient.parent_removed)
        .map(|recipient| &recipient.answers)
        .filter(|answers| {
            answers.recipient.as_deref()
                == Some(crate::routes::lead_invoice_recipient::RECIPIENT_SELF)
        })
        .and_then(|answers| answers.representative_contact_id)
        .filter(|id| representatives_on_file.representation.find(*id).is_some());
    let invoice_elsewhere = match (invoice_recipient.as_ref(), payer_declaration.as_ref()) {
        (Some(recipient), Some(declaration)) => {
            recipient.section_seven(declaration).invoice_to.as_deref()
                == Some(crate::routes::lead_payer::INVOICE_TO_OTHER)
        }
        _ => false,
    };
    let paying_parent = match recipient_parent {
        Some(parent) => Some(parent),
        None if invoice_elsewhere => None,
        None => paying_parent,
    };
    let mut paying_parent_relation: Option<Uuid> = None;
    let minor_custody = representatives_on_file.representation.minor.then(|| {
        representatives_on_file
            .representation
            .answers
            .custody()
            .to_string()
    });
    let contracting_contacts: Vec<Uuid> = if minor_custody.is_some() {
        representatives_on_file
            .representation
            .representatives
            .iter()
            .filter(|person| person.slot.is_some())
            .map(|person| person.id)
            .collect()
    } else {
        Vec::new()
    };
    let mut contracting_relations: Vec<(Uuid, Uuid)> = Vec::new();
    let existing_relations = match sqlx::query(
        r#"SELECT id, related_patient_id, COALESCE(related_name, '') AS related_name,
                  relation_type, source_contact_id
           FROM patient_relations WHERE patient_id = $1
           ORDER BY created_at DESC, id DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await
    {
        Ok(rows) => rows
            .iter()
            .map(|row| ExistingRelation {
                id: row.get("id"),
                related_patient_id: row.get("related_patient_id"),
                related_name: row.get("related_name"),
                relation_type: row.get("relation_type"),
                source_contact_id: row.get("source_contact_id"),
            })
            .collect::<Vec<_>>(),
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "load patient relations for conversion");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    };
    let mut taken_relations: Vec<Uuid> = Vec::new();
    let contact_citizenships = match crate::services::lead_guardian_identity::load(tx, lead_id)
        .await
    {
        Ok(identities) => relation_citizenships_by_contact(identities),
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load contact citizenships for conversion");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    };

    for trusted_contact in trusted_contacts.as_array().into_iter().flatten() {
        let Some(contact) = trusted_contact.as_object() else {
            continue;
        };
        let name = contact
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if name.is_empty() {
            continue;
        }
        let relation = contact.get("relation").and_then(Value::as_str);
        let related_patient_id = contact
            .get("related_patient_id")
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok());
        let contact_id = crate::routes::lead_representatives::entry_id(trusted_contact);
        let email = contact
            .get("email")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let address = contact_id
            .and_then(|id| representatives_on_file.row_of(id))
            .map(|row| {
                (
                    row.street.clone(),
                    row.zip.clone(),
                    row.city.clone(),
                    row.country.clone(),
                    row.address_supplement.clone(),
                )
            })
            .unwrap_or_default();
        let notes = [
            contact
                .get("email")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(|value| format!("Email: {}", value.trim())),
            contact
                .get("birth_date")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(|value| format!("Geburtsdatum: {}", value.trim())),
            contact
                .get("address")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(|value| format!("Adresse: {}", value.trim())),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");

        let birth_date = contact
            .get("birth_date")
            .and_then(Value::as_str)
            .and_then(|value| NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok());
        let relation_type = normalized_patient_relation_type(relation);
        let emergency_contact = contact
            .get("is_emergency_contact")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let matched = matching_relation(
            &existing_relations,
            &taken_relations,
            contact_id,
            related_patient_id,
            name,
            relation_type,
        );
        let phone = contact
            .get("phone")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let notes = (!notes.is_empty()).then_some(notes.as_str());
        let citizenships: Vec<String> = contact_id
            .and_then(|id| contact_citizenships.get(&id).cloned())
            .unwrap_or_default();
        let stored = match matched {
            Some(existing_id) => {
                sqlx::query_scalar::<_, Uuid>(
                    r#"UPDATE patient_relations SET
                           related_name = $3,
                           -- An older "parent" becomes "mother"/"father"; a known role is not
                           -- turned back into "parent".
                           relation_type = CASE
                               WHEN $4 = 'parent' AND relation_type IN ('mother', 'father')
                               THEN relation_type ELSE $4 END,
                           related_patient_id = COALESCE($2, related_patient_id),
                           phone = COALESCE($5, phone),
                           notes = COALESCE($6, notes),
                           email = COALESCE($7, email),
                           -- The address is one value: the lead's whole, or the stored one.
                           address_supplement = CASE WHEN COALESCE($17, $8, $9, $10, $11) IS NOT NULL THEN $17 ELSE address_supplement END,
                           address_street = CASE WHEN COALESCE($17, $8, $9, $10, $11) IS NOT NULL THEN $8 ELSE address_street END,
                           address_zip = CASE WHEN COALESCE($17, $8, $9, $10, $11) IS NOT NULL THEN $9 ELSE address_zip END,
                           address_city = CASE WHEN COALESCE($17, $8, $9, $10, $11) IS NOT NULL THEN $10 ELSE address_city END,
                           address_country = CASE WHEN COALESCE($17, $8, $9, $10, $11) IS NOT NULL THEN $11 ELSE address_country END,
                           is_emergency_contact = is_emergency_contact OR $12,
                           -- A repeat request's entry is the relation itself: the relation
                           -- then remembers it, so the paying parent the request names is
                           -- found among the contracting parents (documents).
                           source_contact_id = CASE WHEN id = $13 THEN id
                               ELSE COALESCE(source_contact_id, $13) END,
                           -- A repeat conversion completes a date the relation lacks.
                           birth_date = COALESCE(birth_date, $15),
                           -- The lead's current citizenships; none keeps the stored ones.
                           citizenships = CASE WHEN cardinality($16::text[]) > 0
                               THEN $16::text[] ELSE citizenships END
                       WHERE id = $14 AND patient_id = $1
                       RETURNING id"#,
                )
                .bind(patient_id)
                .bind(related_patient_id)
                .bind(name)
                .bind(relation_type)
                .bind(phone)
                .bind(notes)
                .bind(email)
                .bind(&address.0)
                .bind(&address.1)
                .bind(&address.2)
                .bind(&address.3)
                .bind(emergency_contact)
                .bind(contact_id)
                .bind(existing_id)
                .bind(birth_date)
                .bind(&citizenships)
                .bind(&address.4)
                .fetch_optional(&mut **tx)
                .await
            }
            None => {
                sqlx::query_scalar::<_, Uuid>(
                    r#"INSERT INTO patient_relations (
                            patient_id, related_patient_id, related_name, relation_type,
                            is_emergency_contact, phone, notes, email,
                            address_supplement, address_street, address_zip, address_city, address_country,
                            source_contact_id, birth_date, citizenships
                       )
                       VALUES ($1, $2, $3, $4, $12, $5, $6, $7, $16, $8, $9, $10, $11, $13, $14, $15)
                       RETURNING id"#,
                )
                .bind(patient_id)
                .bind(related_patient_id)
                .bind(name)
                .bind(relation_type)
                .bind(phone)
                .bind(notes)
                .bind(email)
                .bind(&address.0)
                .bind(&address.1)
                .bind(&address.2)
                .bind(&address.3)
                .bind(emergency_contact)
                .bind(contact_id)
                .bind(birth_date)
                .bind(&citizenships)
                .bind(&address.4)
                .fetch_optional(&mut **tx)
                .await
            }
        };
        let relation_id = match stored {
            Ok(relation_id) => {
                taken_relations.extend(relation_id);
                relation_id
            }
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "transfer trusted contact to patient relation");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        };
        if let (Some(relation_id), Some(_)) = (relation_id, related_patient_id)
            && let Err(error) = crate::routes::lead_portal_account::add_reverse_relation_in_tx(
                tx,
                relation_id,
                Some(lead_id),
                actor_id,
            )
            .await
        {
            tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "add the reverse relation on conversion");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
        let (Some(contact_id), Some(relation_id)) = (contact_id, relation_id) else {
            continue;
        };
        if Some(contact_id) == paying_parent && is_parent_or_guardian_relation(relation) {
            paying_parent_relation = Some(relation_id);
        }
        if contracting_contacts.contains(&contact_id)
            && !contracting_relations
                .iter()
                .any(|(_, known)| *known == relation_id)
        {
            contracting_relations.push((contact_id, relation_id));
        }
    }

    if minor_custody.is_none()
        && let Some(payer) = payer_declaration
            .as_ref()
            .filter(|payer| payer.is_third_party() && !payer.is_organisation())
        && let Err(error) = add_payer_relation_on_conversion(tx, patient_id, payer).await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "add the payer as a relation on conversion");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }

    if let Some(custody) = minor_custody.as_deref() {
        let relation_ids = contracting_contacts
            .iter()
            .filter_map(|contact| {
                contracting_relations
                    .iter()
                    .find(|(known, _)| known == contact)
                    .map(|(_, relation)| *relation)
            })
            .collect::<Vec<_>>();
        let first_parent: Option<Uuid> = relation_ids.first().copied();
        let stored = sqlx::query_scalar::<_, Uuid>(
            r#"UPDATE patients
               SET custody = $2,
                   contracting_relation_ids = CASE WHEN cardinality($3::uuid[]) > 0
                       THEN $3::uuid[] ELSE contracting_relation_ids END
               WHERE id = $1
                 AND (custody IS DISTINCT FROM $2
                      OR (cardinality($3::uuid[]) > 0
                          AND contracting_relation_ids IS DISTINCT FROM $3::uuid[]))
               RETURNING id"#,
        )
        .bind(patient_id)
        .bind(custody)
        .bind(&relation_ids)
        .fetch_optional(&mut **tx)
        .await;
        match stored {
            Ok(Some(_)) => {
                if let Err(error) = audit::write_in_transaction(
                    tx,
                    &audit::domain_event(
                        "set_contracting_party_on_conversion",
                        Some(actor_id),
                        "patient",
                        Some(patient_id),
                        json!({
                            "lead_id": lead_id,
                            "custody": custody,
                            "contracting_relation_ids": relation_ids,
                        }),
                    ),
                )
                .await
                {
                    tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "audit contracting party on conversion");
                    return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "store contracting party on conversion");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        }
        let marked = sqlx::query_scalar::<_, Uuid>(
            r#"WITH chosen AS (
                   UPDATE patient_relations r SET is_emergency_contact = true
                   WHERE r.patient_id = $1
                     AND r.id = COALESCE($2, (SELECT p.contracting_relation_ids[1]
                                              FROM patients p WHERE p.id = $1))
                     AND NOT EXISTS (SELECT 1 FROM patient_relations o
                                     WHERE o.patient_id = $1 AND o.is_emergency_contact)
                     AND NOT EXISTS (SELECT 1 FROM patients p
                                     WHERE p.id = $1
                                       AND NULLIF(btrim(p.emergency_contact_name), '') IS NOT NULL)
                   RETURNING r.id, r.related_name, r.phone, r.relation_type
               )
               UPDATE patients p
               SET emergency_contact_name = chosen.related_name,
                   emergency_contact_phone = chosen.phone,
                   emergency_contact_relation = chosen.relation_type
               FROM chosen
               WHERE p.id = $1
               RETURNING chosen.id"#,
        )
        .bind(patient_id)
        .bind(first_parent)
        .fetch_optional(&mut **tx)
        .await;
        match marked {
            Ok(Some(relation_id)) => {
                if let Err(error) = audit::write_in_transaction(
                    tx,
                    &audit::domain_event(
                        "set_emergency_contact_on_conversion",
                        Some(actor_id),
                        "patient",
                        Some(patient_id),
                        json!({ "lead_id": lead_id, "relation_id": relation_id }),
                    ),
                )
                .await
                {
                    tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "audit emergency contact on conversion");
                    return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "store emergency contact on conversion");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        }
    }

    if let Some(paying_relation_id) = paying_parent_relation {
        let marked = mark_default_payer_relation_in_tx(tx, patient_id, paying_relation_id).await;
        match marked {
            Ok(Some((relation_id, previous))) => {
                if let Err(error) = audit::write_in_transaction(
                    tx,
                    &audit::domain_event(
                        "set_default_payer_on_conversion",
                        Some(actor_id),
                        "patient",
                        Some(patient_id),
                        json!({
                            "lead_id": lead_id,
                            "relation_id": relation_id,
                            "previous_relation_id": previous,
                        }),
                    ),
                )
                .await
                {
                    tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "audit default payer on conversion");
                    return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "mark paying parent as default payer");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        }
    }

    Ok(())
}

pub(super) async fn transfer_lead_artifacts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    transfer: &LeadConversionTransfer<'_>,
) -> Result<(), axum::response::Response> {
    let LeadConversionTransfer {
        lead_id,
        patient_id,
        actor_id,
        pid,
        previous_status,
        lead_notes,
        selected_work_type_ids,
        requested_work_type_language,
        email_consent,
        whatsapp_consent,
        demo_onboarding,
    } = *transfer;

    if !selected_work_type_ids.is_empty()
        && let Err(error) = sqlx::query(
            r#"INSERT INTO patient_requested_work_types (
                    patient_id, case_id, order_id, source_lead_id,
                    work_type_id, additional_language
               )
               SELECT $1,
                      (
                          SELECT c.id
                          FROM cases c
                          WHERE c.lead_id = $2 OR c.source_lead_id = $2
                          ORDER BY c.created_at DESC, c.id DESC
                          LIMIT 1
                      ),
                      (
                          SELECT o.id
                          FROM orders o
                          WHERE o.source_lead_id = $2
                          ORDER BY o.created_at DESC, o.id DESC
                          LIMIT 1
                      ),
                      $2,
                      selected.work_type_id,
                      $4
               FROM unnest($3::uuid[]) AS selected(work_type_id)
               JOIN medical_specialization_work_types wt
                 ON wt.id = selected.work_type_id
                AND wt.deleted_at IS NULL
               ON CONFLICT (patient_id, source_lead_id, work_type_id)
                   WHERE source_lead_id IS NOT NULL
               DO UPDATE SET
                   case_id = EXCLUDED.case_id,
                   order_id = EXCLUDED.order_id,
                   additional_language = EXCLUDED.additional_language,
                   status = 'requested',
                   updated_at = now()"#,
        )
        .bind(patient_id)
        .bind(lead_id)
        .bind(selected_work_type_ids)
        .bind(requested_work_type_language)
        .execute(&mut **tx)
        .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "transfer requested work types");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }

    if let Err(error) = sqlx::query(
        r#"WITH moved_cases AS (
               -- A lead may still carry a legacy duplicate: a lead_id-only case
               -- next to the prospect case that already holds the provenance.
               -- Only one row may hold source_lead_id (idx_cases_source_lead_unique),
               -- so the duplicate moves to the patient without it.
               UPDATE cases
               SET patient_id = $2,
                   source_lead_id = CASE
                       WHEN source_lead_id IS NOT NULL THEN source_lead_id
                       WHEN EXISTS (
                           SELECT 1 FROM cases provenance
                           WHERE provenance.source_lead_id = $1
                       ) THEN NULL
                       ELSE $1
                   END,
                   lead_id = NULL,
                   notes = COALESCE(
                       NULLIF(btrim(notes), ''),
                       NULLIF(btrim($3), '')
                   )
               WHERE lead_id = $1 OR source_lead_id = $1
               RETURNING id, source_lead_id
           ), moved_documents AS (
               -- A previous payer's archived copies stay in the lead's archive
               -- (retention, audit); they are not the patient's (owner
               -- 2026-10-24).
               UPDATE documents
               SET patient_id = $2, lead_id = NULL
               WHERE lead_id = $1
                 AND NOT (status = 'archived'
                          AND art IN ('payer_identity', 'payer_funds_proof'))
               RETURNING id
           ), moved_contracts AS (
               UPDATE framework_contracts
               SET patient_id = $2, lead_id = NULL
               WHERE lead_id = $1
               RETURNING id
           ), moved_orders AS (
               UPDATE orders
               SET patient_id = $2,
                   intake_state = CASE WHEN intake_state='draft' THEN 'confirmed' ELSE intake_state END,
                   case_id = COALESCE(
                       case_id,
                       (SELECT mc.id FROM moved_cases mc
                        ORDER BY (mc.source_lead_id IS NOT DISTINCT FROM $1) DESC
                        LIMIT 1)
                   )
               WHERE source_lead_id = $1
               RETURNING id
           ), moved_services AS (
               UPDATE order_leistungen service
               SET patient_id = $2
               FROM orders o
               WHERE service.order_id = o.id
                 AND o.source_lead_id = $1
                 AND service.patient_id IS NULL
               RETURNING service.id
           )
           UPDATE leads
           SET qualification_status = 'converted', converted_patient_id = $2, status_changed_at = now()
           WHERE id = $1 AND converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .bind(lead_notes)
    .execute(&mut **tx)
    .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "transfer lead onboarding artifacts");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }
    if let Err(error) =
        crate::routes::lead_portal_account::link_to_patient_in_tx(tx, lead_id, patient_id, actor_id)
            .await
    {
        tracing::error!(%error, lead_id = %lead_id, patient_id = %patient_id, "link lead portal account");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }
    if let Err(error) = sqlx::query(
        "UPDATE consent_form_choices SET patient_id = $2 WHERE lead_id = $1 AND patient_id IS NULL",
    )
    .bind(lead_id)
    .bind(patient_id)
    .execute(&mut **tx)
    .await
    {
        tracing::error!(%error, lead_id = %lead_id, patient_id = %patient_id, "link consent choices");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }

    if let Err(error) = sqlx::query(
        r#"WITH consent_evidence AS (
               SELECT 'document'::text AS source_kind,
                      d.id AS source_id,
                      CASE d.compliance_kind
                        WHEN 'dsgvo' THEN 'dsgvo_data_transfer'
                        WHEN 'confidentiality_release' THEN 'schweigepflicht_release'
                        WHEN 'framework_contract' THEN 'treatment_contract'
                      END AS consent_type,
                      COALESCE(d.signed_by, d.uploaded_by) AS managed_by,
                      d.signed_at AS granted_at,
                      d.signed_at + INTERVAL '1 year' AS expires_at,
                      jsonb_build_object(
                        'source', 'lead_document_signature',
                        'source_document_id', d.id,
                        'source_lead_id', $2,
                        'compliance_kind', d.compliance_kind
                      ) AS context
               FROM documents d
               WHERE d.patient_id = $1
                 AND d.signed_at IS NOT NULL
                 AND d.file_deleted_at IS NULL
                 AND d.compliance_kind IN ('dsgvo', 'confidentiality_release', 'framework_contract')

               UNION ALL

               SELECT 'framework_contract'::text,
                      fc.id,
                      'treatment_contract'::text,
                      fc.created_by,
                      fc.signed_at,
                      COALESCE(
                        fc.valid_to::timestamp AT TIME ZONE 'UTC',
                        fc.signed_at + INTERVAL '1 year'
                      ),
                      jsonb_build_object(
                        'source', 'lead_framework_contract',
                        'source_contract_id', fc.id,
                        'source_lead_id', $2,
                        'contract_number', fc.contract_number
                      )
               FROM framework_contracts fc
               WHERE fc.patient_id = $1
                 AND fc.status = 'signed'
                 AND fc.signed_at IS NOT NULL

               UNION ALL

               SELECT 'lead_contact_consent'::text,
                      l.id,
                      channel.consent_type,
                      $3::uuid,
                      COALESCE(l.submitted_at, l.created_at, now()),
                      COALESCE(l.submitted_at, l.created_at, now()) + INTERVAL '1 year',
                      jsonb_build_object(
                        'source', 'lead_contact_consent',
                        'source_lead_id', l.id,
                        'channel', channel.channel
                      )
               FROM leads l
               CROSS JOIN LATERAL (
                 VALUES
                   ('document_share_email'::text, 'email'::text, $4::bool),
                   ('document_share_whatsapp'::text, 'whatsapp'::text, $5::bool)
               ) AS channel(consent_type, channel, granted)
               WHERE l.id = $2
                 AND channel.granted
           ), latest_evidence AS (
               SELECT DISTINCT ON (consent_type)
                      consent_type, managed_by, granted_at, expires_at, context
               FROM consent_evidence
               WHERE consent_type IS NOT NULL
                 AND managed_by IS NOT NULL
                 AND granted_at IS NOT NULL
               ORDER BY consent_type, granted_at DESC, source_kind, source_id DESC
           )
           INSERT INTO consent_records (
               patient_id, user_id, consent_type, granted, granted_at, expires_at, context
           )
           SELECT $1, evidence.managed_by, evidence.consent_type, true,
                  evidence.granted_at, evidence.expires_at, evidence.context
           FROM latest_evidence evidence
           WHERE NOT EXISTS (
               SELECT 1
               FROM consent_records existing
               WHERE existing.patient_id = $1
                 AND existing.consent_type = evidence.consent_type
                 AND existing.granted = true
                 AND existing.revoked_at IS NULL
                 AND (existing.expires_at IS NULL OR existing.expires_at > now())
           )"#,
    )
    .bind(patient_id)
    .bind(lead_id)
    .bind(actor_id)
    .bind(email_consent.unwrap_or(false))
    .bind(whatsapp_consent.unwrap_or(false))
    .execute(&mut **tx)
    .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "transfer lead consent evidence");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }

    if let Err(error) = sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           SELECT $1, $2, $2
           UNION
           SELECT $1, c.manager_id, $2
           FROM cases c
           JOIN users u ON u.id = c.manager_id AND u.is_active
           WHERE c.patient_id = $1
             -- Someone removed from this patient stays removed (QA 2026-10-30).
             AND NOT EXISTS (
                 SELECT 1 FROM patient_assignments r
                 WHERE r.patient_id = $1 AND r.user_id = c.manager_id
                   AND r.revoked_at IS NOT NULL
             )
           ON CONFLICT (patient_id, user_id) DO UPDATE
           SET assigned_by = EXCLUDED.assigned_by,
               assigned_at = now(),
               revoked_at = NULL,
               source = 'manual'"#,
    )
    .bind(patient_id)
    .bind(actor_id)
    .execute(&mut **tx)
    .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "assign converted patient");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }

    if let Err(error) = audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "convert_lead",
            Some(actor_id),
            "lead",
            Some(lead_id),
            json!({
                "patient_id": patient_id,
                "patient_pid": pid,
                "conversion_confirmed": true,
                "demo_onboarding": demo_onboarding,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "audit lead conversion");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }
    crate::routes::workflow_lifecycle::record_event_tx(
        tx,
        crate::routes::workflow_lifecycle::RecordEvent {
            entity_type: "lead",
            entity_id: lead_id,
            from_stage: Some(previous_status),
            to_stage: "converted",
            transition_kind: "converted",
            changed_by: Some(actor_id),
            note: Some("Lead converted to patient"),
            metadata: json!({
                "patient_id": patient_id,
                "patient_pid": pid,
            }),
        },
    )
    .await?;

    if let Err(error) = sqlx::query(
        r#"UPDATE tasks
           SET patient_id = $1,
               updated_at = NOW()
           WHERE lead_id = $2
             AND patient_id IS NULL
             AND deleted_at IS NULL"#,
    )
    .bind(patient_id)
    .bind(lead_id)
    .execute(&mut **tx)
    .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "carry over lead tasks on conversion");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }

    if let Err(error) = sqlx::query(
        "UPDATE video_calls SET patient_id = $2 WHERE lead_id = $1 AND patient_id IS NULL",
    )
    .bind(lead_id)
    .bind(patient_id)
    .execute(&mut **tx)
    .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "carry over lead video calls on conversion");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE user_notifications
           SET patient_id = $2
           WHERE entity_type = 'video_call'
             AND patient_id IS NULL
             AND entity_id IN (SELECT id FROM video_calls WHERE lead_id = $1)"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .execute(&mut **tx)
    .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "carry over lead video call notifications on conversion");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
    }

    Ok(())
}
