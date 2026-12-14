use super::*;

pub const HEADER_LINK: &str = "x-payer-link";

pub const HEADER_SESSION: &str = "x-payer-session";

pub(super) const SECRET_BYTES: usize = 32;

pub(super) const LINK_VALID_DAYS: i64 = 30;

pub(super) const CODE_VALID_MINUTES: i64 = 15;

pub(super) const SESSION_IDLE_MINUTES: i64 = 60;

pub(super) const CODE_RESEND_SECONDS: i64 = 60;

pub(super) const CODES_PER_HOUR: usize = 5;

pub(super) const CODE_ATTEMPTS: i32 = 5;

pub(super) const LOCK_AFTER_FAILED: i32 = 10;

pub(crate) const PRIVACY_TEXT_VERSION: &str = "payer-privacy-2026-10-06";

pub(super) const MAX_PAYER_UPLOADS: usize = 10;

pub(crate) const PREVIOUS_PAYER_PREFIX: &str = "Früherer Zahler – ";

pub(super) const MAX_BENEFICIAL_OWNERS: usize = 10;

#[cfg(test)]
pub(super) const MAX_TOTAL_CENTS: i64 = 999_999_999_999;

pub(super) const FULL_SHARE: i64 = 10_000;

pub(super) const LANGUAGES: [&str; 3] = ["de", "en", "ru"];

pub(super) const SALUTATIONS: [&str; 3] = ["mr", "ms", "none"];

pub(super) const CONTACT_CHANNELS: [&str; 3] = ["email", "phone", "messenger"];

pub(super) const STATEMENT_TEXT_MAX: usize = 2000;

pub(super) const ANSWER_KEYS: [&str; 48] = [
    "salutation",
    "first_name",
    "last_name",
    "former_names",
    "date_of_birth",
    "birth_place",
    "birth_country",
    "citizenships",
    "address_supplement",
    "street",
    "city",
    "zip",
    "country",
    "habitual_residence_country",
    "phone",
    "language",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
    "organisation_name",
    "register_court",
    "register_number",
    "representative_first_name",
    "representative_last_name",
    "representative_role",
    "beneficial_owners",
    "beneficial_owners_none",
    "relationship_kind",
    "relationship",
    "occupation",
    "industry",
    "funds_sources",
    "funds_description",
    "pep_self",
    "pep_self_details",
    "pep_related",
    "pep_related_details",
    "high_risk_country",
    "high_risk_country_code",
    "sanctions_links",
    "sanctions_links_details",
    "legal_form",
    "vat_id",
    "payment_reason",
    "representative_citizenships",
];

pub(super) const DEFAULTED_KEYS: [&str; 17] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "citizenships",
    "address_supplement",
    "street",
    "city",
    "zip",
    "country",
    "phone",
    "organisation_name",
    "register_number",
    "representative_first_name",
    "representative_last_name",
    "relationship",
    "legal_form",
    "payment_reason",
];

pub(super) const PERSON_KEYS: [&str; 10] = [
    "salutation",
    "first_name",
    "last_name",
    "former_names",
    "date_of_birth",
    "birth_place",
    "birth_country",
    "citizenships",
    "habitual_residence_country",
    "occupation",
];

pub(super) const ORGANISATION_KEYS: [&str; 13] = [
    "organisation_name",
    "legal_form",
    "vat_id",
    "payment_reason",
    "register_court",
    "register_number",
    "representative_first_name",
    "representative_last_name",
    "representative_role",
    "representative_citizenships",
    "beneficial_owners",
    "beneficial_owners_none",
    "industry",
];

pub(super) const CABINET_KEYS: [&str; 15] = [
    "salutation",
    "former_names",
    "habitual_residence_country",
    "language",
    "occupation",
    "funds_sources",
    "funds_description",
    "pep_self",
    "pep_self_details",
    "pep_related",
    "pep_related_details",
    "high_risk_country",
    "high_risk_country_code",
    "sanctions_links",
    "sanctions_links_details",
];

pub(super) const PAYMENT_ROUTE_KEYS: [&str; 7] = [
    "payment_method",
    "payment_method_details",
    "account_country",
    "account_holder",
    "bank_name",
    "via_third_party",
    "via_third_party_details",
];

pub(super) const OWNER_KEYS: [&str; 11] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "birth_place",
    "citizenships",
    "address_supplement",
    "street",
    "zip",
    "city",
    "country",
    "share_percent",
];

pub(super) const ORGANISATION_FUNDS_SOURCES: [&str; 6] = [
    "business_revenue",
    "equity",
    "loan",
    "insurance_benefit",
    "donation",
    "other",
];

pub(super) fn funds_source_options(organisation: bool) -> &'static [&'static str] {
    if organisation {
        &ORGANISATION_FUNDS_SOURCES
    } else {
        lead_payer::SOURCE_OF_FUNDS
    }
}

pub(super) async fn payer_link_guard(
    request: axum::extract::Request,
    next: middleware::Next,
) -> Response {
    if request.uri().query().is_some() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "not_found", "message": "API route not found" })),
        )
            .into_response();
    }
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) fn new_secret() -> String {
    let mut bytes = [0u8; SECRET_BYTES];
    rand::rng().fill(&mut bytes);
    hex::encode(bytes)
}

pub(super) fn new_code() -> String {
    format!("{:06}", rand::rng().random_range(0..1_000_000u32))
}

pub(super) fn is_secret(value: &str) -> bool {
    value.len() == SECRET_BYTES * 2
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn code_hash(link_id: Uuid, code: &str) -> String {
    hash_token(&format!("{link_id}:{code}"))
}

pub(crate) fn same_hash(left: &str, right: &str) -> bool {
    use subtle::ConstantTimeEq;
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    left_bytes.len() == right_bytes.len() && bool::from(left_bytes.ct_eq(right_bytes))
}

pub(super) fn client_ip(headers: &HeaderMap) -> Option<String> {
    crate::rate_limit::extract_forwarded_client_ip(headers).map(|ip| ip.to_string())
}

pub(super) fn normalized_email(value: Option<&str>) -> Option<String> {
    value
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
}

pub(super) fn mask_email(email: &str) -> String {
    let email = email.trim();
    let Some((local, domain)) = email.rsplit_once('@') else {
        return "***".to_string();
    };
    let characters = local.chars().collect::<Vec<_>>();
    let masked = match characters.as_slice() {
        [] => "***".to_string(),
        [only] => format!("{only}***"),
        [first, .., last] => format!("{first}***{last}"),
    };
    format!("{masked}@{domain}")
}

pub(super) fn parse_cents(text: &str, max: i64) -> Option<i64> {
    let text = text.trim().replace(',', ".");
    let (whole, fraction) = text.split_once('.').unwrap_or((text.as_str(), ""));
    if whole.is_empty()
        || whole.len() > 12
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let fraction: i64 = format!("{fraction:0<2}").parse().ok()?;
    let cents = whole.checked_mul(100)?.checked_add(fraction)?;
    (cents <= max).then_some(cents)
}

pub(super) fn cents_of(value: &Value, max: i64) -> Option<i64> {
    match value {
        Value::Number(number) => parse_cents(&number.to_string(), max),
        Value::String(text) => parse_cents(text, max),
        _ => None,
    }
}

pub(super) fn cents_text(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

pub(super) fn share_value(cents: i64) -> Value {
    serde_json::Number::from_f64(cents as f64 / 100.0)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

pub(super) fn date_text(date: Option<NaiveDate>) -> Option<String> {
    date.map(|date| date.format("%Y-%m-%d").to_string())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Owner {
    pub(super) first_name: String,
    pub(super) last_name: String,
    pub(super) date_of_birth: Option<NaiveDate>,
    pub(super) birth_place: Option<String>,
    pub(super) citizenships: Vec<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street: Option<String>,
    pub(super) zip: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    pub(super) share_cents: i64,
}

impl Owner {
    pub(super) fn to_json(&self) -> Value {
        json!({
            "first_name": self.first_name,
            "last_name": self.last_name,
            "date_of_birth": date_text(self.date_of_birth),
            "birth_place": self.birth_place,
            "citizenships": self.citizenships,
            "address_supplement": self.address_supplement,
            "street": self.street,
            "zip": self.zip,
            "city": self.city,
            "country": self.country,
            "share_percent": share_value(self.share_cents),
        })
    }

    pub(super) fn from_stored(value: &Value) -> Option<Self> {
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        Some(Owner {
            first_name: text("first_name")?,
            last_name: text("last_name")?,
            date_of_birth: text("date_of_birth")
                .and_then(|value| NaiveDate::parse_from_str(&value, "%Y-%m-%d").ok()),
            birth_place: text("birth_place"),
            citizenships: value
                .get("citizenships")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .and_then(|codes| normalize_citizenships(&codes).ok())
                .unwrap_or_default(),
            address_supplement: text("address_supplement"),
            street: text("street"),
            zip: text("zip"),
            city: text("city"),
            country: text("country"),
            share_cents: value
                .get("share_percent")
                .and_then(|share| cents_of(share, FULL_SHARE))
                .unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Answers {
    pub(super) salutation: Option<String>,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) former_names: Option<String>,
    pub(super) date_of_birth: Option<NaiveDate>,
    pub(super) birth_place: Option<String>,
    pub(super) birth_country: Option<String>,
    pub(super) citizenships: Vec<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street: Option<String>,
    pub(super) city: Option<String>,
    pub(super) zip: Option<String>,
    pub(super) country: Option<String>,
    pub(super) habitual_residence_country: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) language: Option<String>,
    pub(super) id_document_type: Option<String>,
    pub(super) id_document_number: Option<String>,
    pub(super) id_issuing_authority: Option<String>,
    pub(super) id_issuing_country: Option<String>,
    pub(super) id_issued_on: Option<NaiveDate>,
    pub(super) id_valid_until: Option<NaiveDate>,
    pub(super) organisation_name: Option<String>,
    pub(super) register_court: Option<String>,
    pub(super) register_number: Option<String>,
    pub(super) representative_first_name: Option<String>,
    pub(super) representative_last_name: Option<String>,
    pub(super) representative_role: Option<String>,
    pub(super) representative_citizenships: Vec<String>,
    pub(super) beneficial_owners: Vec<Owner>,
    pub(super) beneficial_owners_none: Option<bool>,
    pub(super) relationship_kind: Option<String>,
    pub(super) relationship: Option<String>,
    pub(super) occupation: Option<String>,
    pub(super) industry: Option<String>,
    pub(super) funds_sources: Vec<String>,
    pub(super) funds_description: Option<String>,
    pub(super) pep_self: Option<bool>,
    pub(super) pep_self_details: Option<String>,
    pub(super) pep_related: Option<bool>,
    pub(super) pep_related_details: Option<String>,
    pub(super) high_risk_country: Option<bool>,
    pub(super) high_risk_country_code: Option<String>,
    pub(super) sanctions_links: Option<bool>,
    pub(super) sanctions_links_details: Option<String>,
    pub(super) legal_form: Option<String>,
    pub(super) vat_id: Option<String>,
    pub(super) payment_reason: Option<String>,
    pub(super) cleared: Vec<String>,
}

impl Answers {
    pub(super) fn is_cleared(&self, key: &str) -> bool {
        self.cleared.iter().any(|cleared| cleared == key)
    }

    pub(super) fn value(&self, key: &str) -> Value {
        match key {
            "salutation" => json!(self.salutation),
            "first_name" => json!(self.first_name),
            "last_name" => json!(self.last_name),
            "former_names" => json!(self.former_names),
            "date_of_birth" => json!(date_text(self.date_of_birth)),
            "birth_place" => json!(self.birth_place),
            "birth_country" => json!(self.birth_country),
            "citizenships" => json!(self.citizenships),
            "address_supplement" => json!(self.address_supplement),
            "street" => json!(self.street),
            "city" => json!(self.city),
            "zip" => json!(self.zip),
            "country" => json!(self.country),
            "habitual_residence_country" => json!(self.habitual_residence_country),
            "phone" => json!(self.phone),
            "language" => json!(self.language),
            "id_document_type" => json!(self.id_document_type),
            "id_document_number" => json!(self.id_document_number),
            "id_issuing_authority" => json!(self.id_issuing_authority),
            "id_issuing_country" => json!(self.id_issuing_country),
            "id_issued_on" => json!(date_text(self.id_issued_on)),
            "id_valid_until" => json!(date_text(self.id_valid_until)),
            "organisation_name" => json!(self.organisation_name),
            "register_court" => json!(self.register_court),
            "register_number" => json!(self.register_number),
            "representative_first_name" => json!(self.representative_first_name),
            "representative_last_name" => json!(self.representative_last_name),
            "representative_role" => json!(self.representative_role),
            "representative_citizenships" => json!(self.representative_citizenships),
            "beneficial_owners" => {
                Value::Array(self.beneficial_owners.iter().map(Owner::to_json).collect())
            }
            "beneficial_owners_none" => json!(self.beneficial_owners_none),
            "relationship_kind" => json!(self.relationship_kind),
            "relationship" => json!(self.relationship),
            "occupation" => json!(self.occupation),
            "industry" => json!(self.industry),
            "funds_sources" => json!(self.funds_sources),
            "funds_description" => json!(self.funds_description),
            "pep_self" => json!(self.pep_self),
            "pep_self_details" => json!(self.pep_self_details),
            "pep_related" => json!(self.pep_related),
            "pep_related_details" => json!(self.pep_related_details),
            "high_risk_country" => json!(self.high_risk_country),
            "high_risk_country_code" => json!(self.high_risk_country_code),
            "sanctions_links" => json!(self.sanctions_links),
            "sanctions_links_details" => json!(self.sanctions_links_details),
            "legal_form" => json!(self.legal_form),
            "vat_id" => json!(self.vat_id),
            "payment_reason" => json!(self.payment_reason),
            _ => Value::Null,
        }
    }

    pub(super) fn to_json(&self, organisation: bool) -> Value {
        Value::Object(
            ANSWER_KEYS
                .iter()
                .map(|key| {
                    let value = if applies(key, organisation) {
                        self.value(key)
                    } else {
                        Value::Null
                    };
                    (key.to_string(), value)
                })
                .collect(),
        )
    }

    pub(super) fn display_name(&self, organisation: bool) -> Option<String> {
        let name = if organisation {
            self.organisation_name.clone().unwrap_or_default()
        } else {
            [self.first_name.as_deref(), self.last_name.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let name = name.trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

pub(super) fn applies(key: &str, organisation: bool) -> bool {
    if organisation {
        !PERSON_KEYS.contains(&key)
    } else {
        !ORGANISATION_KEYS.contains(&key)
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Statement {
    pub(super) source: Option<String>,
    pub(super) link_id: Option<Uuid>,
    pub(super) privacy_ack_at: Option<DateTime<Utc>>,
    pub(super) privacy_text_version: Option<String>,
    pub(super) privacy_ip: Option<String>,
    pub(super) contact_channels: Vec<String>,
    pub(super) confirmed_email: Option<String>,
    pub(super) email_confirmed_at: Option<DateTime<Utc>>,
    pub(super) answers: Answers,
    pub(super) declared_correct_at: Option<DateTime<Utc>>,
    pub(super) submitted_at: Option<DateTime<Utc>>,
    pub(super) adopted_at: Option<DateTime<Utc>>,
    pub(super) updated_at: Option<DateTime<Utc>>,
}

pub(super) const STATEMENT_COLUMNS: &str = "source, link_id, privacy_ack_at, privacy_text_version, privacy_ip, \
     contact_channels, confirmed_email, email_confirmed_at, salutation, first_name, last_name, \
     former_names, date_of_birth, birth_place, birth_country, citizenships, address_supplement, street, city, zip, \
     country, habitual_residence_country, phone, language, id_document_type, id_document_number, \
     id_issuing_authority, id_issuing_country, id_issued_on, id_valid_until, organisation_name, \
     register_court, register_number, representative_first_name, representative_last_name, \
     representative_role, beneficial_owners, beneficial_owners_none, relationship_kind, \
     relationship, occupation, industry, funds_sources, funds_description, pep_self, \
     pep_self_details, pep_related, pep_related_details, high_risk_country, \
     high_risk_country_code, sanctions_links, sanctions_links_details, legal_form, vat_id, \
     payment_reason, representative_citizenships, cleared_defaults, declared_correct_at, \
     submitted_at, adopted_at, updated_at";

pub(crate) const SOURCE_STAFF: &str = "staff";

impl Statement {
    pub(super) fn by_staff(&self) -> bool {
        self.source.as_deref() == Some(SOURCE_STAFF)
    }

    pub(super) fn from_row(row: &PgRow) -> Self {
        let text = |column: &str| {
            row.try_get::<Option<String>, _>(column)
                .ok()
                .flatten()
                .filter(|value| !value.trim().is_empty())
        };
        let date = |column: &str| row.try_get::<Option<NaiveDate>, _>(column).ok().flatten();
        let time = |column: &str| {
            row.try_get::<Option<DateTime<Utc>>, _>(column)
                .ok()
                .flatten()
        };
        let answer = |column: &str| row.try_get::<Option<bool>, _>(column).ok().flatten();
        let list = |column: &str| row.try_get::<Vec<String>, _>(column).unwrap_or_default();
        let owners = row
            .try_get::<Value, _>("beneficial_owners")
            .ok()
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(Owner::from_stored)
            .collect();
        Statement {
            source: text("source"),
            link_id: row.try_get("link_id").ok().flatten(),
            privacy_ack_at: time("privacy_ack_at"),
            privacy_text_version: text("privacy_text_version"),
            privacy_ip: text("privacy_ip"),
            contact_channels: list("contact_channels"),
            confirmed_email: text("confirmed_email"),
            email_confirmed_at: time("email_confirmed_at"),
            answers: Answers {
                salutation: text("salutation"),
                first_name: text("first_name"),
                last_name: text("last_name"),
                former_names: text("former_names"),
                date_of_birth: date("date_of_birth"),
                birth_place: text("birth_place"),
                birth_country: text("birth_country"),
                citizenships: list("citizenships"),
                address_supplement: text("address_supplement"),
                street: text("street"),
                city: text("city"),
                zip: text("zip"),
                country: text("country"),
                habitual_residence_country: text("habitual_residence_country"),
                phone: text("phone"),
                language: text("language"),
                id_document_type: text("id_document_type"),
                id_document_number: text("id_document_number"),
                id_issuing_authority: text("id_issuing_authority"),
                id_issuing_country: text("id_issuing_country"),
                id_issued_on: date("id_issued_on"),
                id_valid_until: date("id_valid_until"),
                organisation_name: text("organisation_name"),
                register_court: text("register_court"),
                register_number: text("register_number"),
                representative_first_name: text("representative_first_name"),
                representative_last_name: text("representative_last_name"),
                representative_role: text("representative_role"),
                representative_citizenships: list("representative_citizenships"),
                beneficial_owners: owners,
                beneficial_owners_none: answer("beneficial_owners_none"),
                relationship_kind: text("relationship_kind"),
                relationship: text("relationship"),
                occupation: text("occupation"),
                industry: text("industry"),
                funds_sources: list("funds_sources"),
                funds_description: text("funds_description"),
                pep_self: answer("pep_self"),
                pep_self_details: text("pep_self_details"),
                pep_related: answer("pep_related"),
                pep_related_details: text("pep_related_details"),
                high_risk_country: answer("high_risk_country"),
                high_risk_country_code: text("high_risk_country_code"),
                sanctions_links: answer("sanctions_links"),
                sanctions_links_details: text("sanctions_links_details"),
                legal_form: text("legal_form"),
                vat_id: text("vat_id"),
                payment_reason: text("payment_reason"),
                cleared: list("cleared_defaults"),
            },
            declared_correct_at: time("declared_correct_at"),
            submitted_at: time("submitted_at"),
            adopted_at: time("adopted_at"),
            updated_at: time("updated_at"),
        }
    }
}

pub(super) async fn load_statement(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Statement>, sqlx::Error> {
    Ok(sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {STATEMENT_COLUMNS} FROM lead_payer_statements WHERE lead_id = $1"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .as_ref()
    .map(Statement::from_row))
}

pub(super) async fn store_answers(
    conn: &mut PgConnection,
    lead_id: Uuid,
    answers: &Answers,
    answered_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let owners = Value::Array(
        answers
            .beneficial_owners
            .iter()
            .map(Owner::to_json)
            .collect(),
    );
    sqlx::query(
        r#"UPDATE lead_payer_statements SET
               salutation = $2, first_name = $3, last_name = $4, former_names = $5,
               date_of_birth = $6, birth_place = $7, birth_country = $8, citizenships = $9,
               address_supplement = $51, street = $10, city = $11, zip = $12, country = $13,
               habitual_residence_country = $14, phone = $15, language = $16,
               id_document_type = $17, id_document_number = $18, id_issuing_authority = $19,
               id_issuing_country = $20, id_issued_on = $21, id_valid_until = $22,
               organisation_name = $23, register_court = $24, register_number = $25,
               representative_first_name = $26, representative_last_name = $27,
               representative_role = $28, beneficial_owners = $29,
               beneficial_owners_none = $30, relationship_kind = $31, relationship = $32,
               occupation = $33, industry = $34, funds_sources = $35, funds_description = $36,
               pep_self = $37, pep_self_details = $38, pep_related = $39,
               pep_related_details = $40, high_risk_country = $41,
               high_risk_country_code = $42, sanctions_links = $43,
               sanctions_links_details = $44, legal_form = $45, vat_id = $46,
               payment_reason = $47, answered_by_user = $48,
               representative_citizenships = $49, cleared_defaults = $50, updated_at = now()
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(&answers.salutation)
    .bind(&answers.first_name)
    .bind(&answers.last_name)
    .bind(&answers.former_names)
    .bind(answers.date_of_birth)
    .bind(&answers.birth_place)
    .bind(&answers.birth_country)
    .bind(&answers.citizenships)
    .bind(&answers.street)
    .bind(&answers.city)
    .bind(&answers.zip)
    .bind(&answers.country)
    .bind(&answers.habitual_residence_country)
    .bind(&answers.phone)
    .bind(&answers.language)
    .bind(&answers.id_document_type)
    .bind(&answers.id_document_number)
    .bind(&answers.id_issuing_authority)
    .bind(&answers.id_issuing_country)
    .bind(answers.id_issued_on)
    .bind(answers.id_valid_until)
    .bind(&answers.organisation_name)
    .bind(&answers.register_court)
    .bind(&answers.register_number)
    .bind(&answers.representative_first_name)
    .bind(&answers.representative_last_name)
    .bind(&answers.representative_role)
    .bind(owners)
    .bind(answers.beneficial_owners_none)
    .bind(&answers.relationship_kind)
    .bind(&answers.relationship)
    .bind(&answers.occupation)
    .bind(&answers.industry)
    .bind(&answers.funds_sources)
    .bind(&answers.funds_description)
    .bind(answers.pep_self)
    .bind(&answers.pep_self_details)
    .bind(answers.pep_related)
    .bind(&answers.pep_related_details)
    .bind(answers.high_risk_country)
    .bind(&answers.high_risk_country_code)
    .bind(answers.sanctions_links)
    .bind(&answers.sanctions_links_details)
    .bind(&answers.legal_form)
    .bind(&answers.vat_id)
    .bind(&answers.payment_reason)
    .bind(answered_by)
    .bind(&answers.representative_citizenships)
    .bind(&answers.cleared)
    .bind(&answers.address_supplement)
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

pub(super) fn fill(target: &mut Option<String>, fallback: Option<&String>, max: usize) {
    if target.is_none() {
        *target = fallback
            .filter(|value| !value.trim().is_empty() && value.chars().count() <= max)
            .cloned();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct OrganisationMask {
    pub(super) legal_form: Option<String>,
    pub(super) register_number: Option<String>,
    pub(super) contact_name: Option<String>,
    pub(super) payment_reason: Option<String>,
}

pub(super) async fn load_organisation_mask(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<OrganisationMask, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT d.organisation_legal_form, d.organisation_register_number,
                  d.organisation_contact_name, g.payment_background
           FROM lead_payer_declarations d
           LEFT JOIN lead_gwg_declarations g ON g.lead_id = d.lead_id
           WHERE d.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    let text = |column: &str| {
        row.as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>(column).ok().flatten())
            .filter(|value| !value.trim().is_empty())
    };
    Ok(OrganisationMask {
        legal_form: text("organisation_legal_form"),
        register_number: text("organisation_register_number"),
        contact_name: text("organisation_contact_name"),
        payment_reason: text("payment_background"),
    })
}

pub(super) fn split_name(name: &str) -> (Option<String>, Option<String>) {
    let name = name.split_whitespace().collect::<Vec<_>>();
    match name.split_last() {
        None => (None, None),
        Some((last, [])) => (None, Some(last.to_string())),
        Some((last, first)) => (Some(first.join(" ")), Some(last.to_string())),
    }
}

pub(super) fn effective_answers(
    stored: &Answers,
    declaration: &Declaration,
    parent: Option<&Representative>,
    mask: &OrganisationMask,
) -> Answers {
    let mut answers = stored.clone();
    if let Some(parent) = parent {
        let extras = &parent.extras;
        let own = |value: &str| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        };
        answers.first_name = own(&parent.first_name);
        answers.last_name = own(&parent.last_name);
        answers.date_of_birth = parent.date_of_birth.or(declaration.date_of_birth);
        answers.birth_place = extras.birth_place.clone();
        answers.birth_country = extras.birth_country.clone();
        answers.citizenships = if extras.citizenships.is_empty() {
            declaration.citizenships.clone()
        } else {
            extras.citizenships.clone()
        };
        answers.address_supplement = extras.address_supplement.clone();
        answers.street = extras.street.clone();
        answers.zip = extras.zip.clone();
        answers.city = extras.city.clone();
        answers.country = extras.country.clone();
        answers.phone = parent.phone.clone();
        answers.id_document_type = extras.id_document_type.clone();
        answers.id_document_number = extras.id_document_number.clone();
        answers.id_issuing_authority = extras.id_issuing_authority.clone();
        answers.id_issuing_country = extras.id_issuing_country.clone();
        answers.id_issued_on = extras.id_issued_on;
        answers.id_valid_until = extras.id_valid_until;
        for (target, fallback, max) in [
            (
                &mut answers.first_name,
                declaration.first_name.as_ref(),
                100,
            ),
            (&mut answers.last_name, declaration.last_name.as_ref(), 100),
            (
                &mut answers.birth_place,
                declaration.place_of_birth.as_ref(),
                200,
            ),
            (
                &mut answers.address_supplement,
                declaration.address_supplement.as_ref(),
                200,
            ),
            (&mut answers.street, declaration.street.as_ref(), 200),
            (&mut answers.zip, declaration.zip.as_ref(), 20),
            (&mut answers.city, declaration.city.as_ref(), 200),
            (&mut answers.country, declaration.country.as_ref(), 2),
            (&mut answers.phone, declaration.phone.as_ref(), 200),
        ] {
            fill(target, fallback, max);
        }
        answers.relationship_kind = declaration.relationship_kind.clone();
        answers.relationship = declaration.relationship.clone();
        if answers.relationship_kind.is_none() {
            if crate::routes::leads::is_legal_guardian_relation(parent.relation.as_deref()) {
                answers.relationship_kind = Some("other".to_string());
                answers.relationship = Some("Vormund".to_string());
            } else {
                answers.relationship_kind = Some("parent".to_string());
            }
        }
        answers.organisation_name = None;
        answers.register_court = None;
        answers.register_number = None;
        answers.representative_first_name = None;
        answers.representative_last_name = None;
        answers.representative_role = None;
        answers.representative_citizenships = Vec::new();
        answers.beneficial_owners = Vec::new();
        answers.beneficial_owners_none = None;
        answers.industry = None;
        answers.legal_form = None;
        answers.vat_id = None;
        answers.payment_reason = None;
        return answers;
    }
    let offered = |key: &str| !stored.is_cleared(key);
    for (key, target, fallback, max) in [
        (
            "first_name",
            &mut answers.first_name,
            declaration.first_name.as_ref(),
            100,
        ),
        (
            "last_name",
            &mut answers.last_name,
            declaration.last_name.as_ref(),
            100,
        ),
        (
            "organisation_name",
            &mut answers.organisation_name,
            declaration.organisation_name.as_ref(),
            200,
        ),
        (
            "relationship",
            &mut answers.relationship,
            declaration.relationship.as_ref(),
            200,
        ),
    ] {
        if offered(key) {
            fill(target, fallback, max);
        }
    }
    if declaration.identity_adopted_at.is_none() {
        for (key, target, fallback, max) in [
            (
                "address_supplement",
                &mut answers.address_supplement,
                declaration.address_supplement.as_ref(),
                200,
            ),
            (
                "street",
                &mut answers.street,
                declaration.street.as_ref(),
                200,
            ),
            ("zip", &mut answers.zip, declaration.zip.as_ref(), 20),
            ("city", &mut answers.city, declaration.city.as_ref(), 200),
            (
                "country",
                &mut answers.country,
                declaration.country.as_ref(),
                2,
            ),
            ("phone", &mut answers.phone, declaration.phone.as_ref(), 200),
        ] {
            if offered(key) {
                fill(target, fallback, max);
            }
        }
        if declaration.is_organisation() {
            let (first, last) = mask
                .contact_name
                .as_deref()
                .map(split_name)
                .unwrap_or_default();
            for (key, target, fallback, max) in [
                (
                    "legal_form",
                    &mut answers.legal_form,
                    mask.legal_form.as_ref(),
                    100,
                ),
                (
                    "register_number",
                    &mut answers.register_number,
                    mask.register_number.as_ref(),
                    60,
                ),
                (
                    "representative_first_name",
                    &mut answers.representative_first_name,
                    first.as_ref(),
                    100,
                ),
                (
                    "representative_last_name",
                    &mut answers.representative_last_name,
                    last.as_ref(),
                    100,
                ),
                (
                    "payment_reason",
                    &mut answers.payment_reason,
                    mask.payment_reason.as_ref(),
                    STATEMENT_TEXT_MAX,
                ),
            ] {
                if offered(key) {
                    fill(target, fallback, max);
                }
            }
        } else {
            if answers.date_of_birth.is_none() && offered("date_of_birth") {
                answers.date_of_birth = declaration.date_of_birth;
            }
            if answers.citizenships.is_empty() && offered("citizenships") {
                answers.citizenships =
                    normalize_citizenships(&declaration.citizenships).unwrap_or_default();
            }
        }
    }
    if answers.relationship_kind.is_none() {
        answers.relationship_kind = declaration.relationship_kind.clone();
    }
    if answers.relationship_kind.as_deref() != Some("other") {
        answers.relationship = None;
    }
    answers
}

pub(super) fn check_level(check: &EnhancedCheck) -> (u8, Vec<&'static str>) {
    (1 + u8::from(check.required), check.reasons.clone())
}

pub(super) struct Requirements<'a> {
    pub(super) privacy_acknowledged: bool,
    pub(super) payer_type: &'a str,
    pub(super) id_uploaded: bool,
    pub(super) register_extract: bool,
    pub(super) funds_required: bool,
    pub(super) funds_proof_required: bool,
    pub(super) funds_proof_uploaded: bool,
    pub(super) payment_route: Option<&'a Declaration>,
    pub(super) organisation_follow_up: bool,
    pub(super) today: NaiveDate,
}

pub(super) fn missing_for_submit(
    answers: &Answers,
    required: &Requirements<'_>,
) -> Vec<&'static str> {
    let filled = |value: &Option<String>| {
        value
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
    };
    let organisation = required.payer_type != lead_payer::PAYER_TYPE_PERSON;
    let company = required.payer_type == "company";
    let owners_required = company || required.payer_type == "organisation";
    let id_valid = answers
        .id_valid_until
        .is_some_and(|date| date >= required.today);
    let relationship_described =
        answers.relationship_kind.as_deref() != Some("other") || filled(&answers.relationship);
    let identity_document = [
        ("id_document_type", answers.id_document_type.is_some()),
        ("id_document_number", filled(&answers.id_document_number)),
        (
            "id_issuing_authority",
            filled(&answers.id_issuing_authority),
        ),
        ("id_issuing_country", answers.id_issuing_country.is_some()),
        ("id_valid_until", id_valid),
        ("id_document_upload", required.id_uploaded),
    ];
    let address = [
        ("street", filled(&answers.street)),
        ("zip", filled(&answers.zip)),
        ("city", filled(&answers.city)),
        ("country", answers.country.is_some()),
    ];
    let mut checks: Vec<(&'static str, bool)> =
        vec![("privacy_ack", required.privacy_acknowledged)];
    if organisation {
        checks.push(("organisation_name", filled(&answers.organisation_name)));
        if required.organisation_follow_up {
            checks.push(("legal_form", filled(&answers.legal_form)));
        }
        checks.extend(address);
        if company {
            checks.push(("register_court", filled(&answers.register_court)));
            checks.push(("register_number", filled(&answers.register_number)));
        }
        checks.push((
            "representative_first_name",
            filled(&answers.representative_first_name),
        ));
        checks.push((
            "representative_last_name",
            filled(&answers.representative_last_name),
        ));
        if required.register_extract {
            checks.push(("id_document_upload", true));
        } else {
            checks.extend(identity_document);
        }
        if owners_required {
            checks.push((
                "beneficial_owners",
                answers.beneficial_owners_none == Some(true)
                    || !answers.beneficial_owners.is_empty(),
            ));
        }
        checks.push(("relationship_kind", answers.relationship_kind.is_some()));
        checks.push(("relationship", relationship_described));
        if required.organisation_follow_up {
            checks.push(("payment_reason", filled(&answers.payment_reason)));
        }
        if required.funds_required {
            checks.push(("industry", filled(&answers.industry)));
        }
    } else {
        checks.extend([
            ("first_name", filled(&answers.first_name)),
            ("last_name", filled(&answers.last_name)),
            ("date_of_birth", answers.date_of_birth.is_some()),
            ("birth_place", filled(&answers.birth_place)),
            ("birth_country", answers.birth_country.is_some()),
            ("citizenships", !answers.citizenships.is_empty()),
        ]);
        checks.extend(address);
        checks.extend(identity_document);
        checks.push(("relationship_kind", answers.relationship_kind.is_some()));
        checks.push(("relationship", relationship_described));
        if required.funds_required {
            checks.push(("occupation", filled(&answers.occupation)));
        }
    }
    if required.funds_required {
        checks.push(("funds_sources", !answers.funds_sources.is_empty()));
        checks.push((
            "funds_description",
            !answers.funds_sources.iter().any(|source| source == "other")
                || filled(&answers.funds_description),
        ));
    }
    checks.push((
        "funds_proof_upload",
        !required.funds_proof_required || required.funds_proof_uploaded,
    ));
    let mut missing: Vec<&'static str> = checks
        .into_iter()
        .filter(|(_, filled)| !filled)
        .map(|(key, _)| key)
        .collect();
    if let Some(route) = required.payment_route {
        missing.extend(
            lead_payer::portal_missing_billing(Some(route), PaymentRouteBy::Patient)
                .into_iter()
                .filter(|key| !key.starts_with("invoice_")),
        );
    }
    for (question, answer, details, has_details) in [
        (
            "pep_self",
            answers.pep_self,
            "pep_self_details",
            filled(&answers.pep_self_details),
        ),
        (
            "pep_related",
            answers.pep_related,
            "pep_related_details",
            filled(&answers.pep_related_details),
        ),
        (
            "sanctions_links",
            answers.sanctions_links,
            "sanctions_links_details",
            filled(&answers.sanctions_links_details),
        ),
    ] {
        match answer {
            None => missing.push(question),
            Some(true) if !has_details => missing.push(details),
            Some(_) => {}
        }
    }
    missing
}

pub(super) fn invalid_field(field: &str, message: &str) -> Response {
    coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_field",
        message,
        json!({ "field": field }),
    )
}

#[derive(Clone, Copy)]
pub(super) struct PatchScope {
    pub(super) organisation: bool,
    pub(super) cabinet: bool,
}

pub(super) type SplitPatch = (Map<String, Value>, Map<String, Value>);

pub(super) fn split_patch(body: &[u8], scope: PatchScope) -> Result<SplitPatch, Response> {
    let value: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        serde_json::from_slice(body)
            .map_err(|_| invalid_field("body", "A JSON object is expected"))?
    };
    let Value::Object(object) = value else {
        return Err(invalid_field("body", "A JSON object is expected"));
    };
    let (mut answers, mut route) = (Map::new(), Map::new());
    for (key, value) in object {
        let name = key.as_str();
        if PAYMENT_ROUTE_KEYS.contains(&name) {
            if scope.cabinet {
                return Err(invalid_field(
                    name,
                    "The payment route is answered in the billing section",
                ));
            }
            route.insert(key, value);
        } else if ANSWER_KEYS.contains(&name) {
            if !applies(name, scope.organisation) {
                return Err(invalid_field(
                    name,
                    "This field does not apply to the payer type",
                ));
            }
            if scope.cabinet && !CABINET_KEYS.contains(&name) {
                return Err(invalid_field(
                    name,
                    "This field is edited in the representatives section",
                ));
            }
            answers.insert(key, value);
        } else {
            return Err(invalid_field(name, "Unknown field"));
        }
    }
    Ok((answers, route))
}

pub(super) fn text_of<'a>(value: &'a Value, field: &'static str) -> Result<&'a str, FieldError> {
    match value {
        Value::Null => Ok(""),
        Value::String(text) => Ok(text),
        _ => Err(field_error(field, "A text is expected")),
    }
}

pub(super) fn bool_of(value: &Value, field: &'static str) -> Result<Option<bool>, FieldError> {
    match value {
        Value::Null => Ok(None),
        Value::Bool(answer) => Ok(Some(*answer)),
        _ => Err(field_error(field, "true, false or null is expected")),
    }
}

pub(super) fn list_of(value: &Value, field: &'static str) -> Result<Vec<String>, FieldError> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| field_error(field, "A list of texts is expected"))
            })
            .collect(),
        _ => Err(field_error(field, "A list is expected")),
    }
}

pub(super) fn country_of(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    normalize_country_code(Some(value))
        .map_err(|_| field_error(field, "Use an ISO 3166-1 alpha-2 country code"))
}

pub(super) fn past_date(
    value: &str,
    field: &'static str,
    today: NaiveDate,
) -> Result<Option<NaiveDate>, FieldError> {
    let date = intake::optional_date(value, field)?;
    if date.is_some_and(|date| date > today) {
        return Err(field_error(field, "The date is in the future"));
    }
    if date
        .is_some_and(|date| NaiveDate::from_ymd_opt(1900, 1, 1).is_some_and(|first| date < first))
    {
        return Err(field_error(field, "The date is too early"));
    }
    Ok(date)
}

pub(super) fn long_text(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    let value = value.replace("\r\n", "\n").replace('\r', "\n");
    let value = value.trim();
    if value.chars().count() > STATEMENT_TEXT_MAX {
        return Err(field_error(field, "Too long"));
    }
    if value
        .chars()
        .any(|character| character.is_control() && character != '\n' && character != '\t')
    {
        return Err(field_error(field, "Invalid characters"));
    }
    Ok((!value.is_empty()).then(|| value.to_string()))
}

pub(super) fn owners_of(value: &Value, today: NaiveDate) -> Result<Vec<Owner>, FieldError> {
    const FIELD: &str = "beneficial_owners";
    let invalid = |message: &'static str| field_error(FIELD, message);
    let items = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) => items,
        _ => return Err(invalid("A list is expected")),
    };
    if items.len() > MAX_BENEFICIAL_OWNERS {
        return Err(invalid("At most 10 beneficial owners"));
    }
    let mut owners = Vec::with_capacity(items.len());
    let mut total = 0;
    for item in items {
        let Value::Object(item) = item else {
            return Err(invalid("Each beneficial owner is an object"));
        };
        if item.keys().any(|key| !OWNER_KEYS.contains(&key.as_str())) {
            return Err(invalid("Unknown field of a beneficial owner"));
        }
        let text = |key: &str, max: usize| -> Result<Option<String>, FieldError> {
            match item.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(value)) => intake::clean_text(value, FIELD, max),
                Some(_) => Err(invalid("A text is expected")),
            }
        };
        let first_name = text("first_name", 100)?.ok_or_else(|| invalid("The name is required"))?;
        let last_name = text("last_name", 100)?.ok_or_else(|| invalid("The name is required"))?;
        let date_of_birth = match text("date_of_birth", 10)? {
            None => None,
            Some(value) => past_date(&value, FIELD, today)?,
        };
        let country = match text("country", 10)? {
            None => None,
            Some(value) => country_of(&value, FIELD)?,
        };
        let share_cents = item
            .get("share_percent")
            .and_then(|share| cents_of(share, FULL_SHARE))
            .filter(|share| *share > 0)
            .ok_or_else(|| {
                invalid("The share is above 0 and at most 100 percent with two decimals")
            })?;
        total += share_cents;
        let citizenships = match item.get("citizenships") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(values)) => {
                let codes = values
                    .iter()
                    .map(|value| value.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| invalid("Use ISO 3166-1 alpha-2 country codes"))?;
                normalize_citizenships(&codes)
                    .map_err(|_| invalid("Use ISO 3166-1 alpha-2 country codes"))?
            }
            Some(_) => return Err(invalid("Use ISO 3166-1 alpha-2 country codes")),
        };
        owners.push(Owner {
            first_name,
            last_name,
            date_of_birth,
            birth_place: text("birth_place", 200)?,
            citizenships,
            address_supplement: text("address_supplement", 200)?,
            street: text("street", 200)?,
            zip: text("zip", 20)?,
            city: text("city", 200)?,
            country,
            share_cents,
        });
    }
    if total > FULL_SHARE {
        return Err(invalid("The shares add up to more than 100 percent"));
    }
    Ok(owners)
}

pub(super) fn payer_phone(value: &str, stored: Option<&str>) -> Result<Option<String>, FieldError> {
    let phone = intake::clean_text(value, "phone", 200)?;
    match &phone {
        Some(phone)
            if stored != Some(phone.as_str())
                && !crate::routes::lead_payer::is_valid_payer_phone(phone) =>
        {
            Err(FieldError {
                code: "payer_phone_invalid",
                field: "phone",
                message: "Invalid phone number",
            })
        }
        _ => Ok(phone),
    }
}

pub(super) fn apply_answers_patch(
    current: &Answers,
    patch: &Map<String, Value>,
    organisation: bool,
    today: NaiveDate,
) -> Result<Answers, FieldError> {
    apply_answers_patch_with(current, patch, organisation, today, false)
}

pub(super) fn apply_answers_patch_with(
    current: &Answers,
    patch: &Map<String, Value>,
    organisation: bool,
    today: NaiveDate,
    allow_expired: bool,
) -> Result<Answers, FieldError> {
    let mut next = current.clone();
    for key in ANSWER_KEYS {
        let Some(value) = patch.get(key) else {
            continue;
        };
        match key {
            "salutation" => {
                next.salutation = intake::one_of(text_of(value, key)?, key, &SALUTATIONS)?
            }
            "first_name" => next.first_name = intake::clean_name(text_of(value, key)?, key)?,
            "last_name" => next.last_name = intake::clean_name(text_of(value, key)?, key)?,
            "former_names" => {
                next.former_names = intake::clean_text(text_of(value, key)?, key, 200)?;
            }
            "date_of_birth" => next.date_of_birth = past_date(text_of(value, key)?, key, today)?,
            "birth_place" => next.birth_place = intake::clean_text(text_of(value, key)?, key, 200)?,
            "birth_country" => next.birth_country = country_of(text_of(value, key)?, key)?,
            "citizenships" => {
                next.citizenships = normalize_citizenships(&list_of(value, key)?)
                    .map_err(|_| field_error(key, "Use ISO 3166-1 alpha-2 country codes"))?;
            }
            "address_supplement" => {
                next.address_supplement = intake::clean_text(text_of(value, key)?, key, 200)?
            }
            "street" => next.street = intake::clean_text(text_of(value, key)?, key, 200)?,
            "city" => {
                let typed = text_of(value, key)?;
                next.city =
                    if crate::services::person_fields::changed(typed, current.city.as_deref()) {
                        intake::clean_city(typed, key)?
                    } else {
                        current.city.clone()
                    };
            }
            "zip" => next.zip = intake::clean_text(text_of(value, key)?, key, 20)?,
            "country" => next.country = country_of(text_of(value, key)?, key)?,
            "habitual_residence_country" => {
                next.habitual_residence_country = country_of(text_of(value, key)?, key)?;
            }
            "phone" => next.phone = payer_phone(text_of(value, key)?, current.phone.as_deref())?,
            "language" => next.language = intake::one_of(text_of(value, key)?, key, &LANGUAGES)?,
            "id_document_type" => {
                next.id_document_type =
                    intake::one_of(text_of(value, key)?, key, &intake::ID_DOCUMENT_TYPE_VALUES)?;
            }
            "id_document_number" => {
                next.id_document_number =
                    crate::services::identity_document::document_number(text_of(value, key)?, key)?;
            }
            "id_issuing_authority" => {
                next.id_issuing_authority = intake::clean_text(text_of(value, key)?, key, 200)?;
            }
            "id_issuing_country" => {
                next.id_issuing_country = country_of(text_of(value, key)?, key)?;
            }
            "id_issued_on" => next.id_issued_on = past_date(text_of(value, key)?, key, today)?,
            "id_valid_until" => {
                let valid_until = intake::optional_date(text_of(value, key)?, key)?;
                if !allow_expired && valid_until.is_some_and(|date| date < today) {
                    return Err(FieldError {
                        code: "id_document_expired",
                        field: key,
                        message: "The identity document has expired",
                    });
                }
                next.id_valid_until = valid_until;
            }
            "organisation_name" => {
                next.organisation_name = intake::clean_text(text_of(value, key)?, key, 200)?;
            }
            "register_court" => {
                next.register_court = intake::clean_text(text_of(value, key)?, key, 200)?;
            }
            "register_number" => {
                next.register_number = intake::clean_text(text_of(value, key)?, key, 60)?;
            }
            "representative_first_name" => {
                next.representative_first_name =
                    intake::clean_text(text_of(value, key)?, key, 100)?;
            }
            "representative_last_name" => {
                next.representative_last_name = intake::clean_text(text_of(value, key)?, key, 100)?;
            }
            "representative_role" => {
                next.representative_role = intake::clean_text(text_of(value, key)?, key, 100)?;
            }
            "representative_citizenships" => {
                next.representative_citizenships = normalize_citizenships(&list_of(value, key)?)
                    .map_err(|_| field_error(key, "Use ISO 3166-1 alpha-2 country codes"))?;
            }
            "beneficial_owners" => next.beneficial_owners = owners_of(value, today)?,
            "beneficial_owners_none" => next.beneficial_owners_none = bool_of(value, key)?,
            "relationship_kind" => {
                next.relationship_kind =
                    intake::one_of(text_of(value, key)?, key, lead_payer::RELATIONSHIP_KINDS)?;
            }
            "relationship" => {
                next.relationship = intake::clean_text(text_of(value, key)?, key, 200)?
            }
            "occupation" => next.occupation = intake::clean_text(text_of(value, key)?, key, 200)?,
            "industry" => next.industry = intake::clean_text(text_of(value, key)?, key, 200)?,
            "legal_form" => next.legal_form = intake::clean_text(text_of(value, key)?, key, 100)?,
            "vat_id" => next.vat_id = intake::clean_text(text_of(value, key)?, key, 20)?,
            "payment_reason" => next.payment_reason = long_text(text_of(value, key)?, key)?,
            "funds_sources" => {
                let options = funds_source_options(organisation);
                let chosen = list_of(value, key)?;
                if chosen
                    .iter()
                    .any(|source| !options.contains(&source.trim()))
                {
                    return Err(field_error(key, "Not one of the sources of funds"));
                }
                next.funds_sources = options
                    .iter()
                    .filter(|source| chosen.iter().any(|value| value.trim() == **source))
                    .map(|source| source.to_string())
                    .collect();
            }
            "funds_description" => next.funds_description = long_text(text_of(value, key)?, key)?,
            "pep_self" => next.pep_self = bool_of(value, key)?,
            "pep_self_details" => next.pep_self_details = long_text(text_of(value, key)?, key)?,
            "pep_related" => next.pep_related = bool_of(value, key)?,
            "pep_related_details" => {
                next.pep_related_details = long_text(text_of(value, key)?, key)?;
            }
            "high_risk_country" => next.high_risk_country = bool_of(value, key)?,
            "high_risk_country_code" => {
                next.high_risk_country_code = country_of(text_of(value, key)?, key)?;
            }
            "sanctions_links" => next.sanctions_links = bool_of(value, key)?,
            "sanctions_links_details" => {
                next.sanctions_links_details = long_text(text_of(value, key)?, key)?;
            }
            _ => {}
        }
    }
    if next.pep_self != Some(true) {
        next.pep_self_details = None;
    }
    if next.pep_related != Some(true) {
        next.pep_related_details = None;
    }
    if next.high_risk_country != Some(true) {
        next.high_risk_country_code = None;
    }
    if next.sanctions_links != Some(true) {
        next.sanctions_links_details = None;
    }
    if next.beneficial_owners_none == Some(true) {
        next.beneficial_owners.clear();
    }
    for key in DEFAULTED_KEYS {
        if !patch.contains_key(key) {
            continue;
        }
        let value = next.value(key);
        let empty = value.is_null() || value.as_array().is_some_and(Vec::is_empty);
        next.cleared.retain(|cleared| cleared != key);
        if empty {
            next.cleared.push(key.to_string());
        }
    }
    next.cleared.sort();
    if ["id_issued_on", "id_valid_until"]
        .iter()
        .any(|key| patch.contains_key(*key))
    {
        crate::services::identity_document::check_dates(
            next.id_issued_on,
            next.id_valid_until,
            next.date_of_birth,
            today,
        )?;
    }
    Ok(next)
}
