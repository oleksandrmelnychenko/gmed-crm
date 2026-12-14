use super::*;

fn is_anonymized_lead(first_name: &str, last_name: &str, failed_outcome: &str) -> bool {
    failed_outcome == "delete_anonymized"
        || (first_name == crate::routes::leads::ANONYMIZED_FIRST_NAME && last_name == "Lead")
}

pub async fn load_lead_subjects(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
) -> Result<Option<LeadSubjects>, sqlx::Error> {
    Ok(load_leads_subjects(db, &[lead_id])
        .await?
        .into_iter()
        .next())
}

pub async fn load_leads_subjects(
    db: &gmed_db::DbPool,
    lead_ids: &[Uuid],
) -> Result<Vec<LeadSubjects>, sqlx::Error> {
    if lead_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        r#"SELECT id, first_name, middle_name, last_name, date_of_birth, citizenships,
                  country, wizard_state->>'registration_country' AS registration_country,
                  trusted_contacts, failed_outcome_status, converted_patient_id,
                  prospect_patient_id
           FROM leads
           WHERE id = ANY($1)"#,
    )
    .bind(lead_ids)
    .fetch_all(db)
    .await?;
    let mut payers = load_payer_rows(db, lead_ids).await;
    let mut representatives = {
        let mut conn = db.acquire().await?;
        crate::services::lead_guardian_identity::load_many(&mut conn, lead_ids).await?
    };
    let mut recipients = load_recipient_rows(db, lead_ids).await?;
    let mut contacts = load_lead_contact_rows(db, lead_ids).await?;
    let today = crate::app_time::today();
    let mut leads = Vec::with_capacity(rows.len());
    for row in rows {
        let lead_id: Uuid = row.try_get("id")?;
        let payer_rows = payers.remove(&lead_id).unwrap_or_default();
        let representative_rows = representatives.remove(&lead_id).unwrap_or_default();
        let recipient = recipients.remove(&lead_id);
        let contact_rows = contacts.remove(&lead_id).unwrap_or_default();
        if let Some(mut lead) = lead_subjects_from_row(
            &row,
            &payer_rows,
            &representative_rows,
            recipient.as_ref(),
            today,
        ) {
            lead.subjects
                .extend(recipient_subjects(lead_id, recipient.as_ref(), &payer_rows));
            let contacts =
                payer_contact_subjects(Owner::Lead(lead_id), &contact_rows, &lead.subjects, &[]);
            lead.subjects.extend(contacts);
            leads.push(lead);
        }
    }
    Ok(leads)
}

async fn load_lead_contact_rows(
    db: &gmed_db::DbPool,
    lead_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Value>>, sqlx::Error> {
    let rows: Vec<(Uuid, Value)> = sqlx::query_as(
        r#"SELECT o.source_lead_id,
                  jsonb_build_object('name', o.payer_contact_name,
                                     'country', o.payer_address_country,
                                     'organisation', o.payer_contact_is_organisation)
           FROM orders o
           LEFT JOIN patients p ON p.id = o.patient_id
           WHERE o.source_lead_id = ANY($1)
             AND NULLIF(btrim(o.payer_contact_name), '') IS NOT NULL
             AND (p.id IS NULL OR p.lifecycle_status = 'prospective')
           ORDER BY o.created_at, o.id"#,
    )
    .bind(lead_ids)
    .fetch_all(db)
    .await?;
    let mut by_lead: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for (lead_id, row) in rows {
        by_lead.entry(lead_id).or_default().push(row);
    }
    Ok(by_lead)
}

async fn load_recipient_rows(
    db: &gmed_db::DbPool,
    lead_ids: &[Uuid],
) -> Result<HashMap<Uuid, Value>, sqlx::Error> {
    let rows: Vec<(Uuid, Value)> = sqlx::query_as(
        "SELECT r.lead_id, to_jsonb(r) FROM lead_invoice_recipients r WHERE r.lead_id = ANY($1)",
    )
    .bind(lead_ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
pub(super) fn representative_row<'a>(rows: &'a [Value], contact: &Value) -> Option<&'a Value> {
    let contact_id = json_text(contact, "id").to_lowercase();
    if contact_id.is_empty() {
        return None;
    }
    rows.iter()
        .find(|row| json_text(row, "contact_id").to_lowercase() == contact_id)
}

pub(super) fn guardian_subject(
    lead_id: Uuid,
    position: usize,
    contact: &Value,
    extras: Option<&Value>,
    relation: String,
) -> SubjectRecord {
    let (first, last) = match extras {
        Some(extras) => crate::routes::lead_representatives::name_parts(
            &json_text(contact, "name"),
            Some(&json_text(extras, "first_name")),
            Some(&json_text(extras, "last_name")),
        ),
        None => split_full_name(&json_text(contact, "name")),
    };
    let mut residence = json_codes(contact, "country");
    let mut citizenships = json_codes(contact, "citizenships");
    for code in json_codes(contact, "residence_country").into_iter().chain(
        extras
            .map(|extras| json_codes(extras, "country"))
            .unwrap_or_default(),
    ) {
        if !residence.contains(&code) {
            residence.push(code);
        }
    }
    for code in extras
        .map(|extras| json_codes(extras, "citizenships"))
        .unwrap_or_default()
    {
        if !citizenships.contains(&code) {
            citizenships.push(code);
        }
    }
    let subject_ref = contact
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("contact-{position}"));
    SubjectRecord {
        kind: SubjectKind::LeadGuardian,
        lead_id: Some(lead_id),
        patient_id: None,
        subject_ref,
        subject: Subject {
            first_name: first,
            middle_name: None,
            last_name: last,
            date_of_birth: json_date(contact, "birth_date"),
            citizenships,
            organisation: false,
        },
        residence,
        relation: non_empty(relation),
    }
}

fn paying_parent(row: &Value, contact: &Value, parent: &Subject) -> bool {
    let contact_id = json_text(contact, "id").to_lowercase();
    match json_text(row, "payer_kind").as_str() {
        "representative" => {
            !contact_id.is_empty()
                && json_text(row, "payer_representative_id").to_lowercase() == contact_id
        }
        "third_party" => {
            let payer_type = json_text(row, "payer_type");
            if !payer_type.is_empty() && payer_type != "person" {
                return false;
            }
            let email = |value: &Value| json_text(value, "email").to_lowercase();
            let (payer_email, parent_email) = (email(row), email(contact));
            if !payer_email.is_empty() && !parent_email.is_empty() {
                return payer_email == parent_email;
            }
            let same = |left: &str, right: &str| {
                let left = left.trim().to_lowercase();
                !left.is_empty() && left == right.trim().to_lowercase()
            };
            same(&json_text(row, "first_name"), &parent.first_name)
                && same(&json_text(row, "last_name"), &parent.last_name)
                && json_date(row, "date_of_birth").is_some()
                && json_date(row, "date_of_birth") == parent.date_of_birth
        }
        _ => false,
    }
}

fn recipient_parent(recipient: Option<&Value>, parent_ids: &[String]) -> Option<String> {
    let row = recipient?;
    if json_text(row, "recipient") != crate::routes::lead_invoice_recipient::RECIPIENT_SELF {
        return None;
    }
    let named = json_text(row, "representative_contact_id").to_lowercase();
    if !named.is_empty() {
        return Some(named);
    }
    let from_section_seven = row.get("from_section_seven").and_then(Value::as_bool) == Some(true);
    match parent_ids {
        [only] if !from_section_seven => Some(only.clone()),
        _ => None,
    }
}

pub(super) fn minor_guardian_subjects(
    lead_id: Uuid,
    representatives: &[crate::services::lead_guardian_identity::CanonicalGuardianIdentity],
    payer_rows: &[Value],
    recipient: Option<&Value>,
) -> (Vec<SubjectRecord>, Vec<Value>) {
    let mut screened_payers: Vec<Value> = payer_rows.to_vec();
    let mut subjects = Vec::new();
    let parent_ids: Vec<String> = representatives
        .iter()
        .filter(|identity| is_guardian_relation(&json_text(&identity.contact, "relation")))
        .map(|identity| json_text(&identity.contact, "id").to_lowercase())
        .filter(|id| !id.is_empty())
        .collect();
    let receiving = recipient_parent(recipient, &parent_ids);
    for identity in representatives {
        let contact = &identity.contact;
        let relation = json_text(contact, "relation");
        if !is_guardian_relation(&relation) {
            continue;
        }
        let contact_id = json_text(contact, "id").to_lowercase();
        let receives = !contact_id.is_empty() && receiving.as_deref() == Some(contact_id.as_str());
        let extras = (identity.role == "legal_representative").then_some(&identity.extras);
        let mut subject = guardian_subject(lead_id, identity.position, contact, extras, relation);
        let pays = screened_payers
            .iter()
            .position(|row| paying_parent(row, contact, &subject.subject));
        if receives {
            subject.relation = Some(match subject.relation.take() {
                Some(relation) => format!("{relation}; {RECEIVING_REPRESENTATIVE_NOTE}"),
                None => RECEIVING_REPRESENTATIVE_NOTE.to_string(),
            });
        }
        if let Some(index) = pays {
            if json_text(&screened_payers[index], "payer_kind") == "third_party" {
                screened_payers.remove(index);
            }
            subject.relation = Some(match subject.relation.take() {
                Some(relation) => format!("{relation}; {PAYING_REPRESENTATIVE_NOTE}"),
                None => PAYING_REPRESENTATIVE_NOTE.to_string(),
            });
        }
        subjects.push(subject);
    }
    (subjects, screened_payers)
}

fn lead_subjects_from_row(
    row: &sqlx::postgres::PgRow,
    payer_rows: &[Value],
    representatives: &[crate::services::lead_guardian_identity::CanonicalGuardianIdentity],
    recipient: Option<&Value>,
    today: NaiveDate,
) -> Option<LeadSubjects> {
    let lead_id: Uuid = row.try_get("id").ok()?;
    let first_name = text(row, "first_name");
    let last_name = text(row, "last_name");
    if is_anonymized_lead(&first_name, &last_name, &text(row, "failed_outcome_status")) {
        return None;
    }
    let date_of_birth: Option<NaiveDate> = row.try_get("date_of_birth").unwrap_or(None);
    let mut citizenships = iso_codes(
        &row.try_get::<Vec<String>, _>("citizenships")
            .unwrap_or_default(),
    );
    if citizenships.is_empty()
        && let Some(code) = country_code(&text(row, "registration_country"))
    {
        citizenships.push(code);
    }
    let residence: Vec<String> = country_code(&text(row, "country")).into_iter().collect();

    let mut subjects = vec![SubjectRecord {
        kind: SubjectKind::LeadPatient,
        lead_id: Some(lead_id),
        patient_id: None,
        subject_ref: String::new(),
        subject: Subject {
            first_name,
            middle_name: non_empty(text(row, "middle_name")),
            last_name,
            date_of_birth,
            citizenships,
            organisation: false,
        },
        residence,
        relation: None,
    }];

    let mut screened_payers: Vec<Value> = payer_rows.to_vec();
    if crate::routes::leads::is_minor_on(date_of_birth, today) {
        let (guardians, payers) =
            minor_guardian_subjects(lead_id, representatives, payer_rows, recipient);
        subjects.extend(guardians);
        screened_payers = payers;
    } else {
        for identity in representatives {
            let contact = &identity.contact;
            let role = match (
                identity.role.as_str(),
                json_text(contact, "relation").as_str(),
            ) {
                (role @ ("authorised_representative" | "legal_guardian"), _) => role.to_string(),
                (_, "representative") => "authorised_representative".to_string(),
                (_, "guardian") => "legal_guardian".to_string(),
                _ => continue,
            };
            let role = &role;
            {
                subjects.push(guardian_subject(
                    lead_id,
                    identity.position,
                    contact,
                    Some(&identity.extras),
                    role.clone(),
                ));
            }
        }
    }

    subjects.extend(payer_subjects(lead_id, &screened_payers));
    subjects.extend(bank_subjects(lead_id, payer_rows));

    Some(LeadSubjects {
        lead_id,
        converted_patient_id: row.try_get("converted_patient_id").unwrap_or(None),
        prospect_patient_id: row.try_get("prospect_patient_id").unwrap_or(None),
        subjects,
    })
}

pub async fn load_payer_rows(db: &gmed_db::DbPool, lead_ids: &[Uuid]) -> HashMap<Uuid, Vec<Value>> {
    let mut by_lead: HashMap<Uuid, Vec<Value>> = HashMap::new();
    let tables: Result<(bool, bool), sqlx::Error> = sqlx::query_as(
        r#"SELECT to_regclass('public.lead_payer_declarations') IS NOT NULL,
                  to_regclass('public.lead_payer_statements') IS NOT NULL"#,
    )
    .fetch_one(db)
    .await;
    let Ok((true, statements)) = tables else {
        return by_lead;
    };
    if lead_ids.is_empty() {
        return by_lead;
    }
    let query = if statements {
        r#"SELECT d.lead_id,
                  to_jsonb(d) || jsonb_build_object('payer_statement', to_jsonb(s))
           FROM lead_payer_declarations d
           LEFT JOIN lead_payer_statements s ON s.lead_id = d.lead_id
           WHERE d.lead_id = ANY($1)"#
    } else {
        "SELECT d.lead_id, to_jsonb(d) FROM lead_payer_declarations d WHERE d.lead_id = ANY($1)"
    };
    let rows: Vec<(Uuid, Value)> = match sqlx::query_as(query).bind(lead_ids).fetch_all(db).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(error = %error, "Payer declarations unreadable for sanctions screening");
            return by_lead;
        }
    };
    for (lead_id, row) in rows {
        by_lead.entry(lead_id).or_default().push(row);
    }
    by_lead
}

pub fn payer_subjects(lead_id: Uuid, rows: &[Value]) -> Vec<SubjectRecord> {
    let mut subjects = Vec::new();
    for (position, row) in rows.iter().enumerate() {
        if json_text(row, "payer_kind") != "third_party" {
            continue;
        }
        let statement = row
            .get("payer_statement")
            .filter(|statement| statement.is_object());
        let payer_type = json_text(row, "payer_type");
        let organisation_name = ["organisation_name", "organization_name", "company_name"]
            .iter()
            .map(|key| json_text(row, key))
            .find(|value| !value.is_empty());
        let subject = if !payer_type.is_empty() && payer_type != "person" {
            Subject {
                first_name: String::new(),
                middle_name: None,
                last_name: organisation_name.unwrap_or_default(),
                date_of_birth: None,
                citizenships: Vec::new(),
                organisation: true,
            }
        } else {
            let first_name = json_text(row, "first_name");
            let (organisation, last_name) = match (first_name.is_empty(), organisation_name) {
                (true, Some(name)) => (true, name),
                (true, None) => (true, json_text(row, "last_name")),
                (false, _) => (false, json_text(row, "last_name")),
            };
            Subject {
                first_name,
                middle_name: None,
                last_name,
                date_of_birth: json_date(row, "date_of_birth"),
                citizenships: json_codes(row, "citizenships"),
                organisation,
            }
        };
        let subject_ref = match row.get("id") {
            Some(Value::String(id)) => id.clone(),
            Some(Value::Number(id)) => id.to_string(),
            _ => format!("payer-{position}"),
        };
        let mut residence = json_codes(row, "country");
        for code in statement
            .map(|statement| json_codes(statement, "habitual_residence_country"))
            .unwrap_or_default()
        {
            if !residence.contains(&code) {
                residence.push(code);
            }
        }
        let organisation = !payer_type.is_empty() && payer_type != "person";
        subjects.push(SubjectRecord {
            kind: SubjectKind::LeadPayer,
            lead_id: Some(lead_id),
            patient_id: None,
            subject_ref,
            subject,
            residence,
            relation: Some("payer".to_string()),
        });
        let Some(statement) = statement
            .filter(|statement| organisation && !json_text(statement, "submitted_at").is_empty())
        else {
            continue;
        };
        let person = |first_name: String,
                      last_name: String,
                      date_of_birth: Option<NaiveDate>,
                      citizenships: Vec<String>,
                      residence: Vec<String>,
                      subject_ref: String,
                      relation: &str| SubjectRecord {
            kind: SubjectKind::LeadPayer,
            lead_id: Some(lead_id),
            patient_id: None,
            subject_ref,
            subject: Subject {
                first_name,
                middle_name: None,
                last_name,
                date_of_birth,
                citizenships,
                organisation: false,
            },
            residence,
            relation: Some(relation.to_string()),
        };
        let representative_last = json_text(statement, "representative_last_name");
        if !representative_last.is_empty() {
            subjects.push(person(
                json_text(statement, "representative_first_name"),
                representative_last,
                None,
                json_codes(statement, "representative_citizenships"),
                Vec::new(),
                "payer-representative".to_string(),
                "payer_representative",
            ));
        }
        let owners = statement
            .get("beneficial_owners")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (index, owner) in owners.iter().enumerate() {
            let last_name = json_text(owner, "last_name");
            if last_name.is_empty() {
                continue;
            }
            subjects.push(person(
                json_text(owner, "first_name"),
                last_name,
                json_date(owner, "date_of_birth"),
                json_codes(owner, "citizenships"),
                json_codes(owner, "country"),
                format!("payer-owner-{}", index + 1),
                "payer_beneficial_owner",
            ));
        }
    }
    subjects
}

pub fn bank_subjects(lead_id: Uuid, rows: &[Value]) -> Vec<SubjectRecord> {
    let mut subjects = Vec::new();
    for row in rows {
        let bank_name = json_text(row, "bank_name");
        if bank_name.is_empty() {
            continue;
        }
        let third_party = json_text(row, "payer_kind") == "third_party";
        let (subject_ref, relation) = if third_party {
            (PAYER_BANK_REF, "payer_bank")
        } else {
            (PATIENT_BANK_REF, "patient_bank")
        };
        if subjects
            .iter()
            .any(|record: &SubjectRecord| record.subject_ref == subject_ref)
        {
            continue;
        }
        subjects.push(SubjectRecord {
            kind: SubjectKind::LeadBank,
            lead_id: Some(lead_id),
            patient_id: None,
            subject_ref: subject_ref.to_string(),
            subject: Subject {
                first_name: String::new(),
                middle_name: None,
                last_name: bank_name,
                date_of_birth: None,
                citizenships: Vec::new(),
                organisation: true,
            },
            residence: json_codes(row, "account_country"),
            relation: Some(relation.to_string()),
        });
    }
    subjects
}

pub fn recipient_subjects(
    lead_id: Uuid,
    recipient: Option<&Value>,
    payer_rows: &[Value],
) -> Vec<SubjectRecord> {
    use crate::routes::lead_invoice_recipient::{
        RECIPIENT_THIRD_PARTY, RECIPIENT_TYPE_ORGANISATION, RECIPIENT_TYPE_PERSON,
    };
    let Some(row) = recipient else {
        return Vec::new();
    };
    if json_text(row, "recipient") != RECIPIENT_THIRD_PARTY {
        return Vec::new();
    }
    let answered_pays = row.get("recipient_is_payer").and_then(Value::as_bool) == Some(true);
    let recipient_organisation = json_text(row, "recipient_type") == RECIPIENT_TYPE_ORGANISATION;
    let recipient_name = if recipient_organisation {
        json_text(row, "organisation_name")
    } else {
        format!(
            "{} {}",
            json_text(row, "first_name"),
            json_text(row, "last_name")
        )
    };
    let third_party_payer = payer_rows.iter().any(|payer| {
        let payer_type = json_text(payer, "payer_type");
        let organisation = matches!(
            payer_type.as_str(),
            "company" | "organisation" | "insurance"
        );
        let payer_name = if organisation {
            json_text(payer, "organisation_name")
        } else {
            format!(
                "{} {}",
                json_text(payer, "first_name"),
                json_text(payer, "last_name")
            )
        };
        json_text(payer, "payer_kind") == "third_party"
            && !json_text(row, "recipient_type").is_empty()
            && recipient_organisation == organisation
            && !recipient_name.trim().is_empty()
            && (recipient_organisation
                || (!json_text(row, "first_name").is_empty()
                    && !json_text(row, "last_name").is_empty()))
            && crate::routes::lead_invoice_recipient::same_name(&recipient_name, &payer_name)
    });
    if answered_pays && third_party_payer {
        return Vec::new();
    }
    let recipient_type = json_text(row, "recipient_type");
    let last_name = json_text(row, "last_name");
    let organisation = recipient_type == RECIPIENT_TYPE_ORGANISATION
        || (recipient_type != RECIPIENT_TYPE_PERSON && last_name.is_empty());
    let organisation_name = Some(json_text(row, "organisation_name"))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| json_text(row, "legacy_name"));
    let subject = if organisation {
        Subject {
            first_name: String::new(),
            middle_name: None,
            last_name: organisation_name,
            date_of_birth: None,
            citizenships: Vec::new(),
            organisation: true,
        }
    } else {
        Subject {
            first_name: json_text(row, "first_name"),
            middle_name: None,
            last_name,
            date_of_birth: None,
            citizenships: Vec::new(),
            organisation: false,
        }
    };
    vec![SubjectRecord {
        kind: SubjectKind::LeadRecipient,
        lead_id: Some(lead_id),
        patient_id: None,
        subject_ref: INVOICE_RECIPIENT_REF.to_string(),
        subject,
        residence: json_codes(row, "country"),
        relation: Some(INVOICE_RECIPIENT_RELATION.to_string()),
    }]
}
