use super::*;

fn patient_subject_from_row(row: &sqlx::postgres::PgRow) -> Option<SubjectRecord> {
    let patient_id: Uuid = row.try_get("id").ok()?;
    let lifecycle = text(row, "lifecycle_status");
    let anonymized: bool = row
        .try_get::<Option<bool>, _>("anonymized")
        .unwrap_or(None)
        .unwrap_or(false);
    if anonymized || matches!(lifecycle.as_str(), "prospective" | "deleted") {
        return None;
    }
    let mut citizenships = iso_codes(
        &row.try_get::<Vec<String>, _>("citizenships")
            .unwrap_or_default(),
    );
    if let Some(code) = country_code(&text(row, "nationality"))
        && !citizenships.contains(&code)
    {
        citizenships.push(code);
    }
    let residence = iso_codes(&[text(row, "residence_country"), text(row, "address_country")]);
    Some(SubjectRecord {
        kind: SubjectKind::Patient,
        lead_id: None,
        patient_id: Some(patient_id),
        subject_ref: String::new(),
        subject: Subject {
            first_name: text(row, "first_name"),
            middle_name: None,
            last_name: text(row, "last_name"),
            date_of_birth: row.try_get("birth_date").unwrap_or(None),
            citizenships,
            organisation: false,
        },
        residence,
        relation: None,
    })
}

pub async fn load_patient_subject(
    db: &gmed_db::DbPool,
    patient_id: Uuid,
) -> Result<Option<SubjectRecord>, sqlx::Error> {
    let row = sqlx::query(PATIENT_SUBJECT_SELECT)
        .bind(vec![patient_id])
        .fetch_optional(db)
        .await?;
    Ok(row.as_ref().and_then(patient_subject_from_row))
}

const PATIENT_SUBJECT_SELECT: &str = r#"
    SELECT id, first_name, last_name, birth_date, citizenships, nationality,
           residence_country, address_country, lifecycle_status,
           legal_status ? 'anonymized_at' AS anonymized
    FROM patients
    WHERE id = ANY($1)"#;

pub async fn load_patient_subjects(
    db: &gmed_db::DbPool,
    patient_id: Uuid,
) -> Result<Vec<SubjectRecord>, sqlx::Error> {
    Ok(load_patients_subjects(db, &[patient_id])
        .await?
        .remove(&patient_id)
        .unwrap_or_default())
}

pub async fn load_patients_subjects(
    db: &gmed_db::DbPool,
    patient_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<SubjectRecord>>, sqlx::Error> {
    let mut by_patient: HashMap<Uuid, Vec<SubjectRecord>> = HashMap::new();
    if patient_ids.is_empty() {
        return Ok(by_patient);
    }
    let patients: Vec<SubjectRecord> = sqlx::query(PATIENT_SUBJECT_SELECT)
        .bind(patient_ids)
        .fetch_all(db)
        .await?
        .iter()
        .filter_map(patient_subject_from_row)
        .collect();
    let screened: Vec<Uuid> = patients
        .iter()
        .filter_map(|patient| patient.patient_id)
        .collect();
    if screened.is_empty() {
        return Ok(by_patient);
    }
    let mut relations = load_relation_rows(db, &screened).await?;
    let mut contacts = load_patient_contact_rows(db, &screened).await?;
    let with_contacts: Vec<Uuid> = contacts.keys().copied().collect();
    let declared = load_declared_payers(db, &with_contacts).await?;
    let today = crate::app_time::today();
    for patient in patients {
        let Some(patient_id) = patient.patient_id else {
            continue;
        };
        let relation_rows = relations.remove(&patient_id).unwrap_or_default();
        let birth_date = patient.subject.date_of_birth;
        let mut subjects = vec![patient];
        subjects.extend(relation_subjects(
            patient_id,
            birth_date,
            &relation_rows,
            today,
        ));
        let contact_rows = contacts.remove(&patient_id).unwrap_or_default();
        let contact_records = payer_contact_subjects(
            Owner::Patient(patient_id),
            &contact_rows,
            &subjects,
            declared.get(&patient_id).map(Vec::as_slice).unwrap_or(&[]),
        );
        subjects.extend(contact_records);
        by_patient.insert(patient_id, subjects);
    }
    Ok(by_patient)
}

async fn load_relation_rows(
    db: &gmed_db::DbPool,
    patient_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Value>>, sqlx::Error> {
    let rows: Vec<(Uuid, Value)> = sqlx::query_as(
        r#"SELECT r.patient_id,
                  jsonb_build_object(
                      'id', r.id,
                      'related_name', r.related_name,
                      'notes', r.notes,
                      'relation_type', r.relation_type,
                      'address_country', r.address_country,
                      'is_default_payer', r.is_default_payer,
                      'is_organisation', r.is_organisation,
                      'birth_date', r.birth_date,
                      'citizenships', to_jsonb(r.citizenships),
                      'names_payer',
                          EXISTS (SELECT 1 FROM orders o
                                  WHERE o.payer_patient_relation_id = r.id)
                          OR EXISTS (SELECT 1 FROM invoices i
                                     WHERE i.payer_patient_relation_id = r.id),
                      'linked', CASE WHEN p.id IS NULL THEN NULL ELSE jsonb_build_object(
                          'first_name', p.first_name,
                          'last_name', p.last_name,
                          'birth_date', p.birth_date,
                          'citizenships', to_jsonb(p.citizenships),
                          'nationality', p.nationality,
                          'residence_country', p.residence_country,
                          'address_country', p.address_country
                      ) END
                  )
           FROM patient_relations r
           LEFT JOIN patients p ON p.id = r.related_patient_id
           WHERE r.patient_id = ANY($1)
           ORDER BY r.created_at, r.id"#,
    )
    .bind(patient_ids)
    .fetch_all(db)
    .await?;
    let mut by_patient: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for (patient_id, row) in rows {
        by_patient.entry(patient_id).or_default().push(row);
    }
    Ok(by_patient)
}

async fn load_patient_contact_rows(
    db: &gmed_db::DbPool,
    patient_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Value>>, sqlx::Error> {
    let rows: Vec<(Uuid, Value)> = sqlx::query_as(
        r#"SELECT patient_id, contact FROM (
               SELECT o.patient_id, 0 AS source, o.created_at, o.id,
                      jsonb_build_object('name', o.payer_contact_name,
                                         'country', o.payer_address_country,
                                         'organisation', o.payer_contact_is_organisation)
                          AS contact
               FROM orders o
               WHERE o.patient_id = ANY($1)
                 AND NULLIF(btrim(o.payer_contact_name), '') IS NOT NULL
               UNION ALL
               SELECT i.patient_id, 1 AS source, i.created_at, i.id,
                      jsonb_build_object('name', i.payer_contact_name,
                                         'country', i.payer_address_country,
                                         'organisation', i.payer_contact_is_organisation)
               FROM invoices i
               WHERE i.patient_id = ANY($1)
                 AND NULLIF(btrim(i.payer_contact_name), '') IS NOT NULL
           ) contacts
           ORDER BY source, created_at, id"#,
    )
    .bind(patient_ids)
    .fetch_all(db)
    .await?;
    let mut by_patient: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for (patient_id, row) in rows {
        by_patient.entry(patient_id).or_default().push(row);
    }
    Ok(by_patient)
}

async fn load_declared_payers(
    db: &gmed_db::DbPool,
    patient_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<SubjectRecord>>, sqlx::Error> {
    let mut by_patient: HashMap<Uuid, Vec<SubjectRecord>> = HashMap::new();
    if patient_ids.is_empty() {
        return Ok(by_patient);
    }
    let leads: Vec<(Uuid, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT id, converted_patient_id, prospect_patient_id
           FROM leads
           WHERE converted_patient_id = ANY($1) OR prospect_patient_id = ANY($1)"#,
    )
    .bind(patient_ids)
    .fetch_all(db)
    .await?;
    if leads.is_empty() {
        return Ok(by_patient);
    }
    let lead_ids: Vec<Uuid> = leads.iter().map(|(id, _, _)| *id).collect();
    for lead in load_leads_subjects(db, &lead_ids).await? {
        let declared: Vec<SubjectRecord> = lead
            .subjects
            .into_iter()
            .filter(|record| {
                matches!(
                    record.kind,
                    SubjectKind::LeadPayer | SubjectKind::LeadRecipient
                )
            })
            .collect();
        let mut owners: Vec<Uuid> = Vec::new();
        for patient_id in [lead.converted_patient_id, lead.prospect_patient_id]
            .into_iter()
            .flatten()
        {
            if patient_ids.contains(&patient_id) && !owners.contains(&patient_id) {
                owners.push(patient_id);
            }
        }
        for patient_id in owners {
            by_patient
                .entry(patient_id)
                .or_default()
                .extend(declared.iter().cloned());
        }
    }
    Ok(by_patient)
}

const ORGANISATION_LEGAL_FORMS: &[&str] = &[
    "gmbh", "mbh", "ag", "kg", "kgaa", "ohg", "ug", "llc", "ltd", "limited", "inc", "corp", "plc",
    "llp", "jsc", "pjsc", "ojsc", "cjsc", "ooo", "oao", "zao", "pao", "sarl", "srl", "spa", "bv",
    "nv", "fze", "ооо", "оао", "зао", "пао", "тов", "пат",
];

const ORGANISATION_WORDS: &[&str] = &[
    "bank",
    "banque",
    "banca",
    "banco",
    "bankhaus",
    "sparkasse",
    "versicherung",
    "insurance",
    "assurance",
    "krankenkasse",
    "stiftung",
    "foundation",
    "банк",
    "фонд",
    "страховая",
    "страхова",
];
const ORGANISATION_WORD_ENDINGS: &[&str] =
    &["bank", "sparkasse", "versicherung", "stiftung", "банк"];

fn names_an_organisation(name: &str) -> bool {
    name.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .any(|word| {
            let word = word.to_lowercase();
            ORGANISATION_LEGAL_FORMS.contains(&word.as_str())
                || ORGANISATION_WORDS.contains(&word.as_str())
                || ORGANISATION_WORD_ENDINGS.iter().any(|ending| {
                    word.chars().count() > ending.chars().count() && word.ends_with(ending)
                })
        })
}

pub(super) fn notes_birth_date(notes: &str) -> Option<NaiveDate> {
    const LABEL: &str = "geburtsdatum:";
    notes.lines().find_map(|line| {
        let line = line.trim();
        if !line.get(..LABEL.len())?.eq_ignore_ascii_case(LABEL) {
            return None;
        }
        let value = line[LABEL.len()..].trim();
        let head = value.get(..10).unwrap_or(value);
        NaiveDate::parse_from_str(head, "%Y-%m-%d")
            .or_else(|_| NaiveDate::parse_from_str(head, "%d.%m.%Y"))
            .ok()
    })
}

pub(super) fn contact_subject(
    name: &str,
    date_of_birth: Option<NaiveDate>,
    organisation: Option<bool>,
) -> Subject {
    let whole = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let (first_name, last_name) = split_full_name(&whole);
    let organisation = match organisation {
        Some(true) => true,
        Some(false) => first_name.is_empty(),
        None => first_name.is_empty() || names_an_organisation(&whole),
    };
    if organisation {
        Subject {
            first_name: String::new(),
            middle_name: None,
            last_name: whole,
            date_of_birth: None,
            citizenships: Vec::new(),
            organisation: true,
        }
    } else {
        Subject {
            first_name,
            middle_name: None,
            last_name,
            date_of_birth,
            citizenships: Vec::new(),
            organisation: false,
        }
    }
}

pub fn contact_name_is_organisation(name: &str) -> bool {
    contact_subject(name, None, None).organisation
}

pub fn relation_subjects(
    patient_id: Uuid,
    patient_birth_date: Option<NaiveDate>,
    rows: &[Value],
    today: NaiveDate,
) -> Vec<SubjectRecord> {
    let minor = crate::routes::leads::is_minor_on(patient_birth_date, today);
    let mut subjects = Vec::new();
    for row in rows {
        let relation_id = json_text(row, "id").to_lowercase();
        if relation_id.is_empty() {
            continue;
        }
        let flag = |key: &str| row.get(key).and_then(Value::as_bool) == Some(true);
        let role = if flag("is_default_payer") {
            RELATION_ROLE_DEFAULT_PAYER
        } else if flag("names_payer") {
            RELATION_ROLE_INVOICE_PAYER
        } else if minor
            && matches!(
                json_text(row, "relation_type").as_str(),
                "parent" | "mother" | "father" | "guardian"
            )
        {
            RELATION_ROLE_LEGAL_REPRESENTATIVE
        } else {
            continue;
        };
        let mut residence = json_codes(row, "address_country");
        let subject = match row.get("linked").filter(|linked| linked.is_object()) {
            Some(linked) => {
                let mut citizenships = json_codes(linked, "citizenships");
                for code in json_codes(linked, "nationality") {
                    if !citizenships.contains(&code) {
                        citizenships.push(code);
                    }
                }
                for code in json_codes(linked, "residence_country")
                    .into_iter()
                    .chain(json_codes(linked, "address_country"))
                {
                    if !residence.contains(&code) {
                        residence.push(code);
                    }
                }
                Subject {
                    first_name: json_text(linked, "first_name"),
                    middle_name: None,
                    last_name: json_text(linked, "last_name"),
                    date_of_birth: json_date(linked, "birth_date"),
                    citizenships,
                    organisation: false,
                }
            }
            None => {
                let mut subject = contact_subject(
                    &json_text(row, "related_name"),
                    json_date(row, "birth_date")
                        .or_else(|| notes_birth_date(&json_text(row, "notes"))),
                    row.get("is_organisation").and_then(Value::as_bool),
                );
                if !subject.organisation {
                    subject.citizenships = json_codes(row, "citizenships");
                }
                subject
            }
        };
        subjects.push(SubjectRecord {
            kind: SubjectKind::PatientRelation,
            lead_id: None,
            patient_id: Some(patient_id),
            subject_ref: relation_id,
            subject,
            residence,
            relation: Some(role.to_string()),
        });
    }
    subjects
}

fn name_key(subject: &Subject) -> Vec<String> {
    let mut tokens: Vec<String> = name_tokens(&format!(
        "{} {} {}",
        subject.first_name,
        subject.middle_name.as_deref().unwrap_or_default(),
        subject.last_name
    ))
    .into_iter()
    .map(|token| token.canon)
    .collect();
    tokens.sort();
    tokens
}

pub fn payer_contact_ref(key: &[String]) -> String {
    let digest = hex::encode(Sha256::digest(key.join(" ").as_bytes()));
    format!("{PAYER_CONTACT_REF_PREFIX}{}", &digest[..16])
}

pub fn payer_contact_subjects(
    owner: Owner,
    rows: &[Value],
    known: &[SubjectRecord],
    declared: &[SubjectRecord],
) -> Vec<SubjectRecord> {
    let (lead_id, patient_id) = match owner {
        Owner::Lead(id) => (Some(id), None),
        Owner::Patient(id) => (None, Some(id)),
    };
    let known_keys: Vec<Vec<String>> = known
        .iter()
        .filter(|record| record.kind != SubjectKind::LeadBank)
        .map(|record| name_key(&record.subject))
        .filter(|key| !key.is_empty())
        .collect();
    struct Contact {
        key: Vec<String>,
        name: String,
        countries: Vec<String>,
        organisation: Option<bool>,
    }
    let mut contacts: Vec<Contact> = Vec::new();
    for row in rows {
        let name = json_text(row, "name");
        let key = name_key(&contact_subject(&name, None, None));
        if key.is_empty() || known_keys.contains(&key) {
            continue;
        }
        let countries = json_codes(row, "country");
        let answer = row.get("organisation").and_then(Value::as_bool);
        let index = match contacts.iter().position(|contact| contact.key == key) {
            Some(index) => index,
            None => {
                contacts.push(Contact {
                    key,
                    name,
                    countries: Vec::new(),
                    organisation: None,
                });
                contacts.len() - 1
            }
        };
        let contact = &mut contacts[index];
        for code in countries {
            if !contact.countries.contains(&code) {
                contact.countries.push(code);
            }
        }
        contact.organisation = match (contact.organisation, answer) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), _) | (_, Some(false)) => Some(false),
            (None, None) => None,
        };
    }
    contacts
        .into_iter()
        .map(|contact| {
            let (subject, mut residence) = match declared
                .iter()
                .find(|record| name_key(&record.subject) == contact.key)
            {
                Some(record) => (record.subject.clone(), record.residence.clone()),
                None => (
                    contact_subject(&contact.name, None, contact.organisation),
                    Vec::new(),
                ),
            };
            for code in contact.countries {
                if !residence.contains(&code) {
                    residence.push(code);
                }
            }
            SubjectRecord {
                kind: SubjectKind::PayerContact,
                lead_id,
                patient_id,
                subject_ref: payer_contact_ref(&contact.key),
                subject,
                residence,
                relation: Some(PAYER_CONTACT_RELATION.to_string()),
            }
        })
        .collect()
}
