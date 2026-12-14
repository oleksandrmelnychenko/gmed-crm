use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectKind {
    LeadPatient,
    LeadGuardian,
    LeadPayer,
    LeadBank,
    LeadRecipient,
    Patient,
    PatientRelation,
    PayerContact,
}

impl SubjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LeadPatient => "lead_patient",
            Self::LeadGuardian => "lead_guardian",
            Self::LeadPayer => "lead_payer",
            Self::LeadBank => "lead_bank",
            Self::LeadRecipient => "lead_recipient",
            Self::Patient => "patient",
            Self::PatientRelation => "patient_relation",
            Self::PayerContact => "payer_contact",
        }
    }
}

pub const PAYER_CONTACT_RELATION: &str = "payer_contact";
pub const PAYER_CONTACT_REF_PREFIX: &str = "contact-";

pub const RELATION_ROLE_DEFAULT_PAYER: &str = "default_payer";
pub const RELATION_ROLE_INVOICE_PAYER: &str = "invoice_payer";
pub const RELATION_ROLE_LEGAL_REPRESENTATIVE: &str = "legal_representative";

pub const INVOICE_RECIPIENT_REF: &str = "invoice-recipient";
pub const INVOICE_RECIPIENT_RELATION: &str = "invoice_recipient";

pub const PATIENT_BANK_REF: &str = "patient-bank";
pub const PAYER_BANK_REF: &str = "payer-bank";

#[derive(Debug, Clone, Serialize)]
pub struct SubjectRecord {
    pub kind: SubjectKind,
    pub lead_id: Option<Uuid>,
    pub patient_id: Option<Uuid>,
    pub subject_ref: String,
    pub subject: Subject,
    pub residence: Vec<String>,
    pub relation: Option<String>,
}

impl SubjectRecord {
    pub fn countries(&self) -> Vec<String> {
        if self.kind == SubjectKind::LeadBank {
            return Vec::new();
        }
        let mut countries = self.subject.citizenships.clone();
        for code in &self.residence {
            if !countries.contains(code) {
                countries.push(code.clone());
            }
        }
        countries
    }

    pub(super) fn snapshot(&self) -> Value {
        json!({
            "first_name": self.subject.first_name,
            "middle_name": self.subject.middle_name,
            "last_name": self.subject.last_name,
            "date_of_birth": self.subject.date_of_birth,
            "citizenships": self.subject.citizenships,
            "residence": self.residence,
            "organisation": self.subject.organisation,
            "relation": self.relation,
        })
    }
}

#[derive(Debug, Clone)]
pub struct LeadSubjects {
    pub lead_id: Uuid,
    pub converted_patient_id: Option<Uuid>,
    pub prospect_patient_id: Option<Uuid>,
    pub subjects: Vec<SubjectRecord>,
}

pub const PAYING_REPRESENTATIVE_NOTE: &str = "payer";

pub const RECEIVING_REPRESENTATIVE_NOTE: &str = "invoice_recipient";

pub(super) fn text(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<Option<String>, _>(column)
        .ok()
        .flatten()
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub(super) fn non_empty(value: String) -> Option<String> {
    if value.is_empty() { None } else { Some(value) }
}

pub(super) fn iso_codes(values: &[String]) -> Vec<String> {
    let mut codes = Vec::new();
    for value in values {
        if let Some(code) = country_code(value)
            && !codes.contains(&code)
        {
            codes.push(code);
        }
    }
    codes
}

pub(super) fn json_text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_string()
}

pub(super) fn json_codes(value: &Value, key: &str) -> Vec<String> {
    match value.get(key) {
        Some(Value::Array(items)) => iso_codes(
            &items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>(),
        ),
        Some(Value::String(single)) => iso_codes(std::slice::from_ref(single)),
        _ => Vec::new(),
    }
}

pub(super) fn json_date(value: &Value, key: &str) -> Option<NaiveDate> {
    let raw = json_text(value, key);
    NaiveDate::parse_from_str(raw.get(..10).unwrap_or(&raw), "%Y-%m-%d").ok()
}

pub fn is_guardian_relation(relation: &str) -> bool {
    let relation = relation.trim().to_lowercase();
    [
        "parent",
        "mother",
        "father",
        "guardian",
        "eltern",
        "mutter",
        "vater",
        "vormund",
        "sorgeberecht",
        "мать",
        "мама",
        "отец",
        "папа",
        "родител",
        "опекун",
        "опека",
        "мати",
        "батьк",
        "опікун",
        "піклувальн",
    ]
    .iter()
    .any(|word| relation.contains(word))
}

pub(super) fn split_full_name(name: &str) -> (String, String) {
    let words: Vec<&str> = name.split_whitespace().collect();
    match words.as_slice() {
        [] => (String::new(), String::new()),
        [single] => (String::new(), (*single).to_string()),
        [given @ .., last] => (given.join(" "), (*last).to_string()),
    }
}
