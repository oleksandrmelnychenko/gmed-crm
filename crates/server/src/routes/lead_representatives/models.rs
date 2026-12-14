use super::*;

pub(crate) const ROLE_LEGAL_REPRESENTATIVE: &str = "legal_representative";

pub(crate) const ROLE_AUTHORISED_REPRESENTATIVE: &str = "authorised_representative";

pub(crate) const ROLE_LEGAL_GUARDIAN: &str = "legal_guardian";

pub(crate) const CUSTODY_JOINT: &str = "joint";

pub(crate) const CUSTODY_SOLE_PARENT: &str = "sole_parent";

pub(crate) const CUSTODY_GUARDIAN: &str = "guardian";

pub(super) const CUSTODY_VALUES: [&str; 3] = [CUSTODY_JOINT, CUSTODY_SOLE_PARENT, CUSTODY_GUARDIAN];

pub(super) const PARENT_RELATIONS: [&str; 2] = ["mother", "father"];

pub(crate) const SLOT_REP1: &str = "rep1";

pub(crate) const SLOT_REP2: &str = "rep2";

pub(crate) const SLOT_AGENT: &str = "agent";

pub(crate) const SLOT_GUARDIAN: &str = "guardian";

pub(super) const ORIGIN_PORTAL: &str = "portal";

pub(super) const ORIGIN_STAFF: &str = "staff";

pub(crate) const UPLOAD_IDENTITY: &str = "representative_identity";

pub(crate) const UPLOAD_AUTHORITY: &str = "representative_authority";

pub(crate) const ACCESS_STAFF: &str = "staff";

pub(crate) const REPRESENTATION_MARKER: &str = "representation";

pub(super) const PERSON_FIELDS: [&str; 19] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "birth_place",
    "birth_country",
    "citizenships",
    "address_supplement",
    "street",
    "zip",
    "city",
    "country",
    "email",
    "phone",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
];

pub(super) const ADULT_REQUIRED: [&str; 14] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "street",
    "zip",
    "city",
    "country",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_valid_until",
    "id_upload",
    "authority_upload",
];

pub(super) const MINOR_REQUIRED: [&str; 16] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "citizenships",
    "street",
    "zip",
    "city",
    "country",
    "email",
    "phone",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_valid_until",
    "id_upload",
];

pub(super) const MINOR_INTAKE_REQUIRED: [&str; 6] = [
    "first_name",
    "last_name",
    "email",
    "phone",
    "country",
    "citizenships",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Extras {
    pub role: String,
    pub contact_origin: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub birth_place: Option<String>,
    pub birth_country: Option<String>,
    pub citizenships: Vec<String>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub id_document_type: Option<String>,
    pub id_document_number: Option<String>,
    pub id_issuing_authority: Option<String>,
    pub id_issuing_country: Option<String>,
    pub id_issued_on: Option<NaiveDate>,
    pub id_valid_until: Option<NaiveDate>,
    pub id_document_unreadable: bool,
    pub id_data_entered_at: Option<DateTime<Utc>>,
    pub id_data_entered_by_name: Option<String>,
    pub id_data_client_at: Option<DateTime<Utc>>,
    pub cabinet_email: Option<String>,
    pub country_questions: Value,
}

impl Extras {
    pub(super) fn from_row(row: &PgRow) -> Self {
        let text = |column: &str| {
            row.try_get::<Option<String>, _>(column)
                .ok()
                .flatten()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        let date = |column: &str| row.try_get::<Option<NaiveDate>, _>(column).ok().flatten();
        Extras {
            role: text("role").unwrap_or_default(),
            contact_origin: text("contact_origin").unwrap_or_default(),
            first_name: text("first_name"),
            last_name: text("last_name"),
            birth_place: text("birth_place"),
            birth_country: text("birth_country"),
            citizenships: row
                .try_get::<Vec<String>, _>("citizenships")
                .unwrap_or_default(),
            address_supplement: text("address_supplement"),
            street: text("street"),
            zip: text("zip"),
            city: text("city"),
            country: text("country"),
            id_document_type: text("id_document_type"),
            id_document_number: text("id_document_number"),
            id_issuing_authority: text("id_issuing_authority"),
            id_issuing_country: text("id_issuing_country"),
            id_issued_on: date("id_issued_on"),
            id_valid_until: date("id_valid_until"),
            id_document_unreadable: row
                .try_get::<bool, _>("id_document_unreadable")
                .unwrap_or(false),
            id_data_entered_at: row.try_get("id_data_entered_at").ok().flatten(),
            id_data_entered_by_name: text("id_data_entered_by_name"),
            id_data_client_at: row.try_get("id_data_client_at").ok().flatten(),
            cabinet_email: text("cabinet_email").map(|email| email.to_lowercase()),
            country_questions: row
                .try_get("country_questions")
                .unwrap_or_else(|_| json!({})),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answers {
    pub has_representative: Option<bool>,
    pub under_guardianship: Option<bool>,
    pub custody: Option<String>,
    pub sole_custodian: Option<Uuid>,
}

impl Answers {
    pub(crate) fn asks_adult_role(&self, role: &str) -> bool {
        match role {
            ROLE_AUTHORISED_REPRESENTATIVE => {
                self.has_representative == Some(true) && self.under_guardianship == Some(false)
            }
            ROLE_LEGAL_GUARDIAN => self.under_guardianship == Some(true),
            _ => false,
        }
    }

    pub(crate) fn keeps_adult_role(&self, role: &str, on_file: bool) -> bool {
        self.asks_adult_role(role)
            || (role == ROLE_AUTHORISED_REPRESENTATIVE
                && on_file
                && self.has_representative == Some(true))
    }

    pub(crate) fn custody(&self) -> &str {
        self.custody
            .as_deref()
            .filter(|value| CUSTODY_VALUES.contains(value))
            .unwrap_or(CUSTODY_JOINT)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Representative {
    pub id: Uuid,
    pub slot: Option<&'static str>,
    pub role: &'static str,
    pub relation: Option<String>,
    pub first_name: String,
    pub last_name: String,
    pub date_of_birth: Option<NaiveDate>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub login_user_ids: Vec<Uuid>,
    pub has_data: bool,
    pub extras: Extras,
}

impl Representative {
    pub(crate) fn name(&self) -> String {
        full_name(&self.first_name, &self.last_name)
    }

    pub(crate) fn has_login(&self) -> bool {
        !self.login_user_ids.is_empty()
    }

    pub(crate) fn email_set_by_staff(&self) -> bool {
        !self.has_login()
            && self.extras.contact_origin != ORIGIN_PORTAL
            && self
                .email
                .as_deref()
                .is_some_and(|email| !email.trim().is_empty())
            && !self.email_set_by_cabinet()
    }

    pub(crate) fn email_set_by_cabinet(&self) -> bool {
        cabinet_wrote_email(self.email.as_deref(), self.extras.cabinet_email.as_deref())
    }

    pub(crate) fn is_guardian_of_minor(&self, custody: &str) -> bool {
        custody == CUSTODY_GUARDIAN
            || crate::routes::leads::is_legal_guardian_relation(self.relation.as_deref())
    }
}

pub(super) fn cabinet_wrote_email(email: Option<&str>, cabinet_email: Option<&str>) -> bool {
    let normalize = |value: Option<&str>| {
        value
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty())
    };
    let email = normalize(email);
    email.is_some() && email == normalize(cabinet_email)
}

pub(super) fn full_name(first_name: &str, last_name: &str) -> String {
    [first_name.trim(), last_name.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn name_parts(name: &str, first: Option<&str>, last: Option<&str>) -> (String, String) {
    let first = first.unwrap_or_default().trim();
    let last = last.unwrap_or_default().trim();
    if same_person_name(&full_name(first, last), name) {
        return (first.to_string(), last.to_string());
    }
    let words = name.split_whitespace().collect::<Vec<_>>();
    match words.split_last() {
        Some((last, given)) => (given.join(" "), (*last).to_string()),
        None => (String::new(), String::new()),
    }
}

pub(crate) fn entry_id(entry: &Value) -> Option<Uuid> {
    entry
        .get("id")
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id.trim()).ok())
}

pub(super) fn entry_text(entry: &Value, key: &str) -> Option<String> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(super) fn person(
    id: Uuid,
    entry: &Value,
    slot: Option<&'static str>,
    role: &'static str,
    extras: Option<&Extras>,
    logins: &[(Uuid, Uuid)],
) -> Representative {
    let (first_name, last_name) = name_parts(
        &entry_text(entry, "name").unwrap_or_default(),
        extras.and_then(|extras| extras.first_name.as_deref()),
        extras.and_then(|extras| extras.last_name.as_deref()),
    );
    Representative {
        id,
        slot,
        role,
        relation: entry_text(entry, "relation"),
        first_name,
        last_name,
        date_of_birth: entry_text(entry, "birth_date")
            .and_then(|value| NaiveDate::parse_from_str(&value, "%Y-%m-%d").ok()),
        email: entry_text(entry, "email"),
        phone: entry_text(entry, "phone"),
        login_user_ids: logins
            .iter()
            .filter(|(contact_id, _)| *contact_id == id)
            .map(|(_, user_id)| *user_id)
            .collect(),
        has_data: extras.is_some(),
        extras: extras.cloned().unwrap_or_default(),
    }
}

pub(super) fn relation_of(entry: &Value) -> Option<&str> {
    entry.get("relation").and_then(Value::as_str)
}

pub(crate) fn resolve(
    minor: bool,
    contacts: &[Value],
    rows: &HashMap<Uuid, Extras>,
    logins: &[(Uuid, Uuid)],
    answers: &Answers,
) -> Vec<Representative> {
    let mut entries: Vec<(Uuid, &Value)> = Vec::new();
    for entry in contacts {
        if let Some(id) = entry_id(entry)
            && !entries.iter().any(|(known, _)| *known == id)
        {
            entries.push((id, entry));
        }
    }
    if minor {
        let custody = answers.custody();
        let guardians_only = custody == CUSTODY_GUARDIAN
            && entries.iter().any(|(_, entry)| {
                crate::routes::leads::is_legal_guardian_relation(relation_of(entry))
            });
        let mut parents = entries
            .into_iter()
            .filter(|(_, entry)| {
                if guardians_only {
                    crate::routes::leads::is_legal_guardian_relation(relation_of(entry))
                } else {
                    crate::routes::leads::is_parent_or_guardian_relation(relation_of(entry))
                }
            })
            .collect::<Vec<_>>();
        parents.sort_by_key(|(id, _)| {
            logins
                .iter()
                .position(|(contact_id, _)| contact_id == id)
                .unwrap_or(usize::MAX)
        });
        if custody == CUSTODY_SOLE_PARENT
            && let Some(custodian) = answers.sole_custodian
            && let Some(position) = parents.iter().position(|(id, _)| *id == custodian)
        {
            let chosen = parents.remove(position);
            parents.insert(0, chosen);
        }
        return parents
            .into_iter()
            .enumerate()
            .map(|(index, (id, entry))| {
                let slot = match index {
                    0 => Some(SLOT_REP1),
                    1 if custody == CUSTODY_JOINT => Some(SLOT_REP2),
                    _ => None,
                };
                let extras = rows
                    .get(&id)
                    .filter(|extras| extras.role == ROLE_LEGAL_REPRESENTATIVE);
                person(id, entry, slot, ROLE_LEGAL_REPRESENTATIVE, extras, logins)
            })
            .collect();
    }
    let mut people = Vec::new();
    for (role, slot) in [
        (ROLE_AUTHORISED_REPRESENTATIVE, SLOT_AGENT),
        (ROLE_LEGAL_GUARDIAN, SLOT_GUARDIAN),
    ] {
        let found = entries
            .iter()
            .find(|(id, _)| rows.get(id).is_some_and(|extras| extras.role == role));
        let asked = answers.keeps_adult_role(role, found.is_some());
        if let Some((id, entry)) = found {
            people.push(person(
                *id,
                entry,
                asked.then_some(slot),
                role,
                rows.get(id),
                logins,
            ));
        }
    }
    people
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Representation {
    pub minor: bool,
    pub answers: Answers,
    pub representatives: Vec<Representative>,
}

impl Representation {
    pub(crate) fn find(&self, id: Uuid) -> Option<&Representative> {
        self.representatives.iter().find(|person| person.id == id)
    }

    pub(crate) fn minor_not_by_parents(&self) -> bool {
        self.minor
            && (self.answers.custody() == CUSTODY_GUARDIAN
                || self.representatives.iter().any(|person| {
                    crate::routes::leads::is_legal_guardian_relation(person.relation.as_deref())
                }))
    }

    pub(super) fn in_slot(&self, slot: &str) -> Option<&Representative> {
        self.representatives
            .iter()
            .find(|person| person.slot == Some(slot))
    }

    pub(super) fn with_role(&self, role: &str) -> Option<&Representative> {
        self.representatives
            .iter()
            .find(|person| person.role == role)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Upload {
    pub document_id: Uuid,
    pub representative_id: Uuid,
    pub kind: String,
    pub file_name: Option<String>,
    pub size_bytes: Option<i64>,
    pub mime_type: Option<String>,
    pub uploaded_at: Option<DateTime<Utc>>,
    pub uploaded_by: Option<Uuid>,
    pub by_staff: bool,
    pub reviewed: bool,
    pub locked: bool,
    pub from_patient_record: bool,
    pub from_earlier_request: bool,
    pub from_other_request: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Loaded {
    pub representation: Representation,
    pub document_stage: bool,
    pub uploads: Vec<Upload>,
    pub custody_set_by_staff: bool,
    pub(super) contacts: Vec<Value>,
    pub(super) rows: HashMap<Uuid, Extras>,
}

impl Loaded {
    pub(crate) fn has_upload(&self, representative_id: Uuid, kind: &str) -> bool {
        self.uploads
            .iter()
            .any(|upload| upload.representative_id == representative_id && upload.kind == kind)
    }

    pub(crate) fn minor_representatives_identified(&self) -> bool {
        let representation = &self.representation;
        if !representation.minor {
            return false;
        }
        let mut slots = vec![SLOT_REP1];
        if representation.answers.custody() == CUSTODY_JOINT {
            slots.push(SLOT_REP2);
        }
        slots.iter().all(|slot| {
            representation.in_slot(slot).is_some_and(|person| {
                self.uploads.iter().any(|upload| {
                    upload.representative_id == person.id
                        && upload.kind == UPLOAD_IDENTITY
                        && upload.reviewed
                })
            })
        })
    }

    pub(crate) fn row_of(&self, contact_id: Uuid) -> Option<&Extras> {
        self.rows.get(&contact_id)
    }

    pub(super) fn can_remove(&self, person: &Representative) -> bool {
        person.has_data
            && person.extras.contact_origin == ORIGIN_PORTAL
            && !person.has_login()
            && !self
                .uploads
                .iter()
                .any(|upload| upload.representative_id == person.id && upload.locked)
    }

    pub(crate) fn identity_locked(&self, person: &Representative, user_id: Uuid) -> bool {
        !person.login_user_ids.contains(&user_id) && !self.can_remove(person)
    }
}
