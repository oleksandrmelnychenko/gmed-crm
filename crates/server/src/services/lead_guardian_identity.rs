//! The basic identity of a lead's parents and representatives.
//!
//! A trusted contact may explicitly point to an existing patient
//! (`related_patient_id`) or belong to an active guardian login
//! (`lead_portal_access`) whose user also owns an open adult lead or acts as a
//! guardian on a sibling open request. The contact and the lead-specific
//! representative answers stay authoritative; the linked record's current
//! basic identity only fills missing values. No lookup by name or e-mail,
//! medical data, consents or documents is part of this loader. It can use an
//! existing transaction and batches all reads.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

/// An effective identity, without changing the stored contact or patient.
#[derive(Clone, Debug)]
pub struct CanonicalGuardianIdentity {
    /// Old contacts without a UUID remain screenable under their position.
    pub contact_id: Option<Uuid>,
    pub related_patient_id: Option<Uuid>,
    pub position: usize,
    pub name: String,
    pub citizenships: Vec<String>,
    pub residences: Vec<String>,
    pub role: String,
    /// Safe contact projection, using the existing trusted-contact keys.
    pub contact: Value,
    /// Safe representative projection, using the existing identity keys.
    pub extras: Value,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn uuid(value: &Value, key: &str) -> Option<Uuid> {
    text(value, key).and_then(|value| Uuid::parse_str(&value).ok())
}

fn codes(value: &Value, key: &str) -> Vec<String> {
    let values = match value.get(key) {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
        Some(Value::String(value)) => vec![value.as_str()],
        _ => Vec::new(),
    };
    crate::sanctions::normalize::country_codes(values)
}

/// An ISO 3166-1 alpha-2 code for a stored country: a code as it is, or a
/// country name a patient record holds as free text ("Ukraine",
/// "Deutschland"); `None` for anything else.
pub(crate) fn iso_country(value: &str) -> Option<String> {
    crate::sanctions::normalize::country_code(value)
        .filter(|code| crate::services::citizenships::is_country_code(code))
}

/// The countries of a representative are ISO codes wherever they are read
/// (the cabinet's country select, the invoice recipient, the declaration). A
/// linked patient's free-text address country (DEV 2026-10-21: "Ukraine"
/// broke the invoice recipient's `country` check) becomes its code; a value
/// that names no known country is left out.
fn normalize_countries(extras: &mut Value) {
    for key in ["country", "birth_country", "id_issuing_country"] {
        let Some(value) = extras.get(key).and_then(Value::as_str) else {
            continue;
        };
        let code = iso_country(value);
        extras[key] = json!(code);
    }
}

fn fill_text(target: &mut Value, key: &str, fallback: Option<String>) {
    if text(target, key).is_none()
        && let Some(value) = fallback
    {
        target[key] = json!(value);
    }
}

const CONTACT_KEYS: [&str; 12] = [
    "id",
    "related_patient_id",
    "name",
    "email",
    "phone",
    "relation",
    "birth_date",
    "address",
    "country",
    "residence_country",
    "citizenships",
    "date_of_birth",
];

const EXTRA_KEYS: [&str; 22] = [
    "lead_id",
    "contact_id",
    "role",
    "contact_origin",
    "first_name",
    "last_name",
    "birth_place",
    "birth_country",
    "citizenships",
    "address_supplement",
    "street",
    "zip",
    "city",
    "country",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
    "id_document_unreadable",
    "id_document_expires_before_end",
];

fn project(value: &Value, keys: &[&str]) -> Value {
    let mut projection = json!({});
    for key in keys {
        if let Some(value) = value.get(*key) {
            projection[*key] = value.clone();
        }
    }
    projection
}

fn identity(
    lead_id: Uuid,
    position: usize,
    entry: &Value,
    row: Option<&Value>,
    patient: Option<&Value>,
) -> CanonicalGuardianIdentity {
    let sources: Vec<&Value> = patient.into_iter().collect();
    identity_with_sources(lead_id, position, entry, row, &sources)
}

fn identity_with_sources(
    lead_id: Uuid,
    position: usize,
    entry: &Value,
    row: Option<&Value>,
    sources: &[&Value],
) -> CanonicalGuardianIdentity {
    let mut contact = project(entry, &CONTACT_KEYS);
    let mut extras = project(row.unwrap_or(&Value::Null), &EXTRA_KEYS);
    let contact_id = uuid(entry, "id");
    let related_patient_id = uuid(entry, "related_patient_id");
    let role = text(&extras, "role").unwrap_or_default();
    extras["lead_id"] = json!(lead_id);
    extras["contact_id"] = json!(contact_id);

    let local_has_country = text(&contact, "country").is_some()
        || text(&contact, "residence_country").is_some()
        || row.and_then(|row| text(row, "country")).is_some();

    for source in sources {
        if text(&contact, "name").is_none() {
            fill_text(&mut extras, "first_name", text(source, "first_name"));
            fill_text(&mut extras, "last_name", text(source, "last_name"));
        }
        let first = text(&extras, "first_name");
        let last = text(&extras, "last_name");
        let local_name = [first.clone(), last.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let source_name = [text(source, "first_name"), text(source, "last_name")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let fallback_name = if local_name.is_empty() {
            source_name
        } else {
            local_name
        };
        if !fallback_name.is_empty() {
            fill_text(&mut contact, "name", Some(fallback_name));
        }
        let name = text(&contact, "name").unwrap_or_default();
        if !name.is_empty() {
            let (given, surname) = crate::routes::lead_representatives::name_parts(
                &name,
                first
                    .as_deref()
                    .or_else(|| source.get("first_name").and_then(Value::as_str)),
                last.as_deref()
                    .or_else(|| source.get("last_name").and_then(Value::as_str)),
            );
            fill_text(
                &mut extras,
                "first_name",
                (!given.is_empty()).then_some(given),
            );
            fill_text(
                &mut extras,
                "last_name",
                (!surname.is_empty()).then_some(surname),
            );
        }
        for key in ["birth_date", "email", "phone"] {
            fill_text(&mut contact, key, text(source, key));
        }
        // Document data describe one document. Missing fields of a different
        // locally stated document cannot be filled from the linked passport.
        let same_document = ["id_document_number", "id_document_type"]
            .into_iter()
            .all(|key| text(&extras, key).is_none_or(|value| Some(value) == text(source, key)));
        for key in EXTRA_KEYS.into_iter().skip(6) {
            if key != "citizenships"
                && key != "country"
                && (!key.starts_with("id_") || same_document)
            {
                fill_text(&mut extras, key, text(source, key));
            }
        }
        // An explicit country/citizenship on this lead wins over the linked
        // record's countries. Do not union conflicting canonical values.
        let local_citizenships = codes(&extras, "citizenships")
            .into_iter()
            .chain(codes(&contact, "citizenships"))
            .collect::<Vec<_>>();
        if local_citizenships.is_empty() {
            let source_citizenships = codes(source, "citizenships");
            if !source_citizenships.is_empty() {
                extras["citizenships"] = json!(source_citizenships);
            }
        }
        if !local_has_country
            && text(&contact, "country").is_none()
            && text(&contact, "residence_country").is_none()
            && text(&extras, "country").is_none()
        {
            fill_text(&mut contact, "country", text(source, "country"));
            fill_text(
                &mut contact,
                "residence_country",
                text(source, "residence_country"),
            );
            fill_text(&mut extras, "country", text(source, "country"));
        }
    }

    if local_has_country {
        if let Some(country) = row.and_then(|row| text(row, "country")) {
            extras["country"] = json!(country);
        } else {
            // The contact country is authoritative; a canonical address
            // country must not create a second conflicting country.
            extras["country"] =
                json!(text(&contact, "country").or_else(|| text(&contact, "residence_country")));
        }
    }

    normalize_countries(&mut extras);
    if codes(&extras, "citizenships").is_empty() {
        let contact_citizenships = codes(&contact, "citizenships");
        if !contact_citizenships.is_empty() {
            extras["citizenships"] = json!(contact_citizenships);
        }
    }
    fill_text(
        &mut extras,
        "country",
        codes(&contact, "country")
            .into_iter()
            .chain(codes(&contact, "residence_country"))
            .next(),
    );

    let citizenships = crate::sanctions::normalize::country_codes(
        codes(&contact, "citizenships")
            .iter()
            .chain(codes(&extras, "citizenships").iter())
            .map(String::as_str),
    );
    let residences = crate::sanctions::normalize::country_codes(
        codes(&contact, "country")
            .iter()
            .chain(codes(&contact, "residence_country").iter())
            .chain(codes(&extras, "country").iter())
            .map(String::as_str),
    );
    CanonicalGuardianIdentity {
        contact_id,
        related_patient_id,
        position,
        name: text(&contact, "name").unwrap_or_default(),
        citizenships,
        residences,
        role,
        contact,
        extras,
    }
}

/// The GwG statements of a patient's own request: the newest declaration of
/// the lead the patient came from or of a lead converted into this patient.
/// Joined as `g` next to `patients p`; at most one row per patient.
pub(crate) const PATIENT_GWG_JOIN: &str = r#"LEFT JOIN LATERAL (
        SELECT d.* FROM lead_gwg_declarations d JOIN leads l ON l.id = d.lead_id
        WHERE l.id = p.source_lead_id OR l.converted_patient_id = p.id
        ORDER BY d.updated_at DESC, d.lead_id LIMIT 1
    ) g ON true"#;

/// The basic identity of a patient (`p`) with their own GwG statements (`g`,
/// [`PATIENT_GWG_JOIN`]) as one JSON object: what a linked parent's identity
/// fills in ([`load`]) and what the guardian picker offers
/// ([`person_details`]), so the dialog shows what the saved parent will have.
/// Only identity columns: no legal status, medical data, consents or files.
/// The card's document (`passport_number` with the type, authority, country
/// and issue date added 2026-10-25) wins; the declaration's document data
/// fill in only when they describe the same document.
pub(crate) const PATIENT_IDENTITY_JSON: &str = r#"jsonb_build_object(
     'first_name', p.first_name, 'last_name', p.last_name,
     'birth_date', p.birth_date, 'email', p.email, 'phone', p.phone_primary,
     'citizenships', CASE WHEN cardinality(p.citizenships) > 0
         THEN to_jsonb(p.citizenships) ELSE to_jsonb(p.nationality) END,
     'address_supplement', p.address_supplement,
     'street', p.address_street, 'zip', p.address_zip, 'city', p.address_city,
     'country', COALESCE(NULLIF(btrim(p.address_country), ''), NULLIF(btrim(p.residence_country), '')),
     'residence_country', p.residence_country,
     'birth_place', g.birth_place, 'birth_country', g.birth_country,
     'id_document_type', CASE WHEN NULLIF(btrim(p.passport_number), '') IS NOT NULL
         THEN COALESCE(NULLIF(btrim(p.id_document_type), ''), 'passport') ELSE g.id_document_type END,
     'id_document_number', COALESCE(NULLIF(btrim(p.passport_number), ''), g.id_document_number),
     'id_issuing_authority', COALESCE(
         CASE WHEN NULLIF(btrim(p.passport_number), '') IS NOT NULL THEN NULLIF(btrim(p.id_issuing_authority), '') END,
         CASE WHEN NULLIF(btrim(p.passport_number), '') IS NULL
             OR btrim(p.passport_number) = btrim(g.id_document_number) THEN g.id_issuing_authority END),
     'id_issuing_country', COALESCE(
         CASE WHEN NULLIF(btrim(p.passport_number), '') IS NOT NULL THEN NULLIF(btrim(p.id_issuing_country), '') END,
         CASE WHEN NULLIF(btrim(p.passport_number), '') IS NULL
             OR btrim(p.passport_number) = btrim(g.id_document_number) THEN g.id_issuing_country END),
     'id_issued_on', COALESCE(
         CASE WHEN NULLIF(btrim(p.passport_number), '') IS NOT NULL THEN p.id_issued_on END,
         CASE WHEN NULLIF(btrim(p.passport_number), '') IS NULL
             OR btrim(p.passport_number) = btrim(g.id_document_number) THEN g.id_issued_on END),
     'id_valid_until', COALESCE(p.passport_expiry, CASE
         WHEN NULLIF(btrim(p.passport_number), '') IS NULL
         OR btrim(p.passport_number) = btrim(g.id_document_number) THEN g.id_valid_until END))"#;

/// The person-level keys the guardian picker offers with a candidate.
pub(crate) const PERSON_DETAIL_KEYS: [&str; 14] = [
    "address_supplement",
    "street",
    "zip",
    "city",
    "country",
    "citizenships",
    "birth_place",
    "birth_country",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
];

/// A person's address parts, birth data, citizenships and identity document
/// as the representative form takes them: trimmed texts (`null` when empty),
/// countries and citizenships as ISO 3166-1 alpha-2 codes (a patient card's
/// free-text "Ukraine" becomes "UA"; a value naming no known country is left
/// out), the same normalisation as a linked parent's identity.
pub(crate) fn person_details(raw: &Value) -> Value {
    let mut details = json!({});
    for key in PERSON_DETAIL_KEYS {
        if key != "citizenships" {
            details[key] = json!(text(raw, key));
        }
    }
    normalize_countries(&mut details);
    details["citizenships"] = json!(
        codes(raw, "citizenships")
            .into_iter()
            .filter(|code| crate::services::citizenships::is_country_code(code))
            .collect::<Vec<_>>()
    );
    details
}

/// The same keys, all empty: for a role that may not read the person's data.
pub(crate) fn empty_person_details() -> Value {
    let mut details = json!({});
    for key in PERSON_DETAIL_KEYS {
        details[key] = if key == "citizenships" {
            json!([])
        } else {
            Value::Null
        };
    }
    details
}

/// Load one lead with the same transaction as its other form data.
pub async fn load(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<CanonicalGuardianIdentity>, sqlx::Error> {
    load_on(conn, lead_id, crate::app_time::today()).await
}

/// Preserve the representation as of the conversion day when reading a
/// converted child's file after their eighteenth birthday.
pub async fn load_on(
    conn: &mut PgConnection,
    lead_id: Uuid,
    on: NaiveDate,
) -> Result<Vec<CanonicalGuardianIdentity>, sqlx::Error> {
    Ok(load_many_on(conn, &[lead_id], on)
        .await?
        .remove(&lead_id)
        .unwrap_or_default())
}

/// One trusted contact of a lead merged with its `lead_representatives` row,
/// whatever the relation ("Neue Anfrage für diese Person", owner decision
/// 2026-10-25: a spouse or a friend named on the request becomes a lead of
/// their own too). Same merge and country normalisation as [`load`]; a linked
/// patient is not read (the caller refuses a contact that already has an own
/// record). `None` when the lead or the contact does not exist.
pub async fn load_contact(
    conn: &mut PgConnection,
    lead_id: Uuid,
    contact_id: Uuid,
) -> Result<Option<CanonicalGuardianIdentity>, sqlx::Error> {
    let contacts: Option<Option<Value>> =
        sqlx::query_scalar("SELECT trusted_contacts FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((position, contact)) = contacts
        .flatten()
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .find(|(_, contact)| uuid(contact, "id") == Some(contact_id))
        .map(|(position, contact)| (position, contact.clone()))
    else {
        return Ok(None);
    };
    let row: Option<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(r) FROM lead_representatives r WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(contact_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(Some(identity(
        lead_id,
        position,
        &contact,
        row.as_ref(),
        None,
    )))
}

/// Safe basic-identity projection built from a parent's representative entry on
/// another open request of the same login (`trusted_contacts` +
/// `lead_representatives`). Never includes medical data, consents, country
/// questions or files; drops identity-document metadata when the source scan
/// was refused as unreadable or expired on `on`.
fn sibling_representative_identity(
    contact: Option<&Value>,
    rep_row: Option<&Value>,
    on: NaiveDate,
) -> Option<Value> {
    if contact.is_none() && rep_row.is_none() {
        return None;
    }
    let contact = contact.unwrap_or(&Value::Null);
    let rep_row = rep_row.unwrap_or(&Value::Null);
    let (given, surname) = crate::routes::lead_representatives::name_parts(
        &text(contact, "name").unwrap_or_default(),
        rep_row.get("first_name").and_then(Value::as_str),
        rep_row.get("last_name").and_then(Value::as_str),
    );
    let first_name = text(rep_row, "first_name").or_else(|| (!given.is_empty()).then_some(given));
    let last_name = text(rep_row, "last_name").or_else(|| (!surname.is_empty()).then_some(surname));
    let citizenships = {
        let row_codes = codes(rep_row, "citizenships");
        if row_codes.is_empty() {
            codes(contact, "citizenships")
        } else {
            row_codes
        }
    };
    let country = text(rep_row, "country")
        .or_else(|| text(contact, "country"))
        .or_else(|| text(contact, "residence_country"));
    let residence_country = text(contact, "residence_country")
        .or_else(|| text(contact, "country"))
        .or_else(|| text(rep_row, "country"));
    let id_unreadable = rep_row
        .get("id_document_unreadable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let id_expired = text(rep_row, "id_valid_until")
        .and_then(|value| NaiveDate::parse_from_str(&value, "%Y-%m-%d").ok())
        .is_some_and(|valid_until| valid_until < on);
    let id_usable = !id_unreadable && !id_expired;
    let id_text = |key: &str| id_usable.then(|| text(rep_row, key)).flatten();
    Some(json!({
        "first_name": first_name,
        "last_name": last_name,
        "birth_date": text(contact, "birth_date").or_else(|| text(contact, "date_of_birth")),
        "email": text(contact, "email"),
        "phone": text(contact, "phone"),
        "citizenships": citizenships,
        "address_supplement": text(rep_row, "address_supplement"),
        "street": text(rep_row, "street"),
        "zip": text(rep_row, "zip"),
        "city": text(rep_row, "city"),
        "country": country,
        "residence_country": residence_country,
        "birth_place": text(rep_row, "birth_place"),
        "birth_country": text(rep_row, "birth_country"),
        "id_document_type": id_text("id_document_type"),
        "id_document_number": id_text("id_document_number"),
        "id_issuing_authority": id_text("id_issuing_authority"),
        "id_issuing_country": id_text("id_issuing_country"),
        "id_issued_on": id_text("id_issued_on"),
        "id_valid_until": id_text("id_valid_until"),
    }))
}

/// Batched reads, regardless of the number of leads or parents.
pub async fn load_many(
    conn: &mut PgConnection,
    lead_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<CanonicalGuardianIdentity>>, sqlx::Error> {
    load_many_on(conn, lead_ids, crate::app_time::today()).await
}

async fn load_many_on(
    conn: &mut PgConnection,
    lead_ids: &[Uuid],
    on: NaiveDate,
) -> Result<HashMap<Uuid, Vec<CanonicalGuardianIdentity>>, sqlx::Error> {
    if lead_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let contacts: Vec<(Uuid, Option<Value>, Option<NaiveDate>)> =
        sqlx::query_as("SELECT id, trusted_contacts, date_of_birth FROM leads WHERE id = ANY($1)")
            .bind(lead_ids)
            .fetch_all(&mut *conn)
            .await?;
    let rows: Vec<(Uuid, Uuid, Value)> = sqlx::query_as(
        "SELECT lead_id, contact_id, to_jsonb(r) FROM lead_representatives r WHERE lead_id = ANY($1)",
    )
    .bind(lead_ids)
    .fetch_all(&mut *conn)
    .await?;
    let rows: HashMap<(Uuid, Uuid), Value> = rows
        .into_iter()
        .map(|(lead, contact, row)| ((lead, contact), row))
        .collect();
    let mut eligible = Vec::new();
    let mut patient_ids = HashSet::new();
    let mut unlinked_leads = HashSet::new();
    for (lead_id, contacts, date_of_birth) in contacts {
        let minor = crate::routes::leads::is_minor_on(date_of_birth, on);
        for (position, contact) in contacts
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let row = uuid(contact, "id").and_then(|id| rows.get(&(lead_id, id)));
            let parent = crate::sanctions::screening::is_guardian_relation(
                &text(contact, "relation").unwrap_or_default(),
            );
            if !parent
                && !row.is_some_and(|row| {
                    matches!(
                        text(row, "role").as_deref(),
                        Some("authorised_representative" | "legal_guardian")
                    )
                })
            {
                continue;
            }
            if let Some(id) = uuid(contact, "related_patient_id") {
                patient_ids.insert(id);
            } else if uuid(contact, "id").is_some() {
                unlinked_leads.insert(lead_id);
            }
            let row = row.filter(|row| {
                let role = text(row, "role").unwrap_or_default();
                if minor {
                    role == "legal_representative"
                } else {
                    role == "authorised_representative" || role == "legal_guardian"
                }
            });
            let effective_row = row
                .cloned()
                .or_else(|| (minor && parent).then(|| json!({"role": "legal_representative"})));
            eligible.push((lead_id, position, contact.clone(), effective_row));
        }
    }
    // Only identity columns are projected from the explicitly linked patient
    // and their own original lead declaration. Whole snapshots, legal status,
    // medical records, consent answers and files never enter the result.
    let patients: HashMap<Uuid, Value> = if patient_ids.is_empty() {
        HashMap::new()
    } else {
        let sql = format!(
            "SELECT p.id, {PATIENT_IDENTITY_JSON} FROM patients p {PATIENT_GWG_JOIN}
             WHERE p.id = ANY($1) AND p.lifecycle_status <> 'deleted'
               AND p.legal_status->>'anonymized_at' IS NULL"
        );
        let rows: Vec<(Uuid, Value)> = sqlx::query_as(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(patient_ids.into_iter().collect::<Vec<_>>())
            .fetch_all(&mut *conn)
            .await?;
        rows.into_iter().collect()
    };

    // For a parent/representative who is not linked to a converted patient yet
    // (`related_patient_id IS NULL`), fall back via their active guardian login
    // (`lead_portal_access`) to basic identity fields already entered on their
    // own open adult lead or on a sibling child's open request.
    let mut contact_logins: HashMap<(Uuid, Uuid), Vec<Uuid>> = HashMap::new();
    let mut guardian_user_ids: HashSet<Uuid> = HashSet::new();
    if !unlinked_leads.is_empty() {
        let access_rows: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
            r#"SELECT a.lead_id, a.trusted_contact_id, a.user_id
               FROM lead_portal_access a
               WHERE a.lead_id = ANY($1)
                 AND a.kind = 'guardian'
                 AND a.revoked_at IS NULL
                 AND a.trusted_contact_id IS NOT NULL
               ORDER BY a.created_at, a.id"#,
        )
        .bind(unlinked_leads.into_iter().collect::<Vec<_>>())
        .fetch_all(&mut *conn)
        .await?;
        for (lead_id, contact_id, user_id) in access_rows {
            guardian_user_ids.insert(user_id);
            let entry = contact_logins.entry((lead_id, contact_id)).or_default();
            if !entry.contains(&user_id) {
                entry.push(user_id);
            }
        }
    }

    let mut own_lead_identities: HashMap<Uuid, Vec<(Uuid, Value)>> = HashMap::new();
    let mut sibling_rep_identities: HashMap<Uuid, Vec<(Uuid, Value)>> = HashMap::new();
    if !guardian_user_ids.is_empty() {
        let user_id_list: Vec<Uuid> = guardian_user_ids.into_iter().collect();
        let own_rows: Vec<(Uuid, Uuid, Option<NaiveDate>, Value)> = sqlx::query_as(
            r#"SELECT l.portal_user_id, l.id, l.date_of_birth,
                      jsonb_build_object(
                          'first_name', l.first_name,
                          'last_name', l.last_name,
                          'birth_date', l.date_of_birth,
                          'email', l.email,
                          'phone', l.phone,
                          'citizenships', to_jsonb(l.citizenships),
                          'address_supplement', l.address_supplement,
                          'street', l.street_address,
                          'zip', l.zip_code,
                          'city', l.city,
                          'country', l.country,
                          'residence_country', l.country,
                          'birth_place', g.birth_place,
                          'birth_country', g.birth_country,
                          'id_document_type', CASE
                              WHEN NOT COALESCE(g.id_document_unreadable, false)
                               AND (g.id_valid_until IS NULL OR g.id_valid_until >= $2)
                              THEN g.id_document_type END,
                          'id_document_number', CASE
                              WHEN NOT COALESCE(g.id_document_unreadable, false)
                               AND (g.id_valid_until IS NULL OR g.id_valid_until >= $2)
                              THEN g.id_document_number END,
                          'id_issuing_authority', CASE
                              WHEN NOT COALESCE(g.id_document_unreadable, false)
                               AND (g.id_valid_until IS NULL OR g.id_valid_until >= $2)
                              THEN g.id_issuing_authority END,
                          'id_issuing_country', CASE
                              WHEN NOT COALESCE(g.id_document_unreadable, false)
                               AND (g.id_valid_until IS NULL OR g.id_valid_until >= $2)
                              THEN g.id_issuing_country END,
                          'id_issued_on', CASE
                              WHEN NOT COALESCE(g.id_document_unreadable, false)
                               AND (g.id_valid_until IS NULL OR g.id_valid_until >= $2)
                              THEN g.id_issued_on END,
                          'id_valid_until', CASE
                              WHEN NOT COALESCE(g.id_document_unreadable, false)
                               AND (g.id_valid_until IS NULL OR g.id_valid_until >= $2)
                              THEN g.id_valid_until END
                      ) AS identity
               FROM leads l
               LEFT JOIN lead_gwg_declarations g ON g.lead_id = l.id
               WHERE l.portal_user_id = ANY($1)
                 AND l.qualification_status NOT IN ('deleted', 'archived')
                 AND l.converted_patient_id IS NULL
                 AND COALESCE(l.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')
               ORDER BY l.updated_at DESC, l.id DESC"#,
        )
        .bind(&user_id_list)
        .bind(on)
        .fetch_all(&mut *conn)
        .await?;
        for (user_id, source_lead_id, dob, projection) in own_rows {
            if !crate::routes::leads::is_minor_on(dob, on) {
                own_lead_identities
                    .entry(user_id)
                    .or_default()
                    .push((source_lead_id, projection));
            }
        }

        let sibling_rows: Vec<(Uuid, Uuid, Option<Value>, Option<Value>)> = sqlx::query_as(
            r#"SELECT a.user_id, a.lead_id, contact.value, to_jsonb(r)
               FROM lead_portal_access a
               JOIN leads other ON other.id = a.lead_id
               LEFT JOIN LATERAL (
                   SELECT item.value
                   FROM jsonb_array_elements(
                       CASE WHEN jsonb_typeof(other.trusted_contacts) = 'array'
                            THEN other.trusted_contacts ELSE '[]'::jsonb END
                   ) AS item(value)
                   WHERE item.value ->> 'id' = a.trusted_contact_id::text
                   LIMIT 1
               ) contact ON true
               LEFT JOIN lead_representatives r
                      ON r.lead_id = a.lead_id AND r.contact_id = a.trusted_contact_id
               WHERE a.user_id = ANY($1)
                 AND a.kind = 'guardian'
                 AND a.revoked_at IS NULL
                 AND a.trusted_contact_id IS NOT NULL
                 AND other.qualification_status NOT IN ('deleted', 'archived')
                 AND other.converted_patient_id IS NULL
                 AND COALESCE(other.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')
               ORDER BY COALESCE(r.updated_at, other.updated_at) DESC, a.lead_id DESC"#,
        )
        .bind(&user_id_list)
        .fetch_all(&mut *conn)
        .await?;
        for (user_id, source_lead_id, contact, rep_row) in sibling_rows {
            if let Some(projection) =
                sibling_representative_identity(contact.as_ref(), rep_row.as_ref(), on)
            {
                sibling_rep_identities
                    .entry(user_id)
                    .or_default()
                    .push((source_lead_id, projection));
            }
        }
    }

    let mut result: HashMap<Uuid, Vec<CanonicalGuardianIdentity>> = HashMap::new();
    for (lead_id, position, contact, row) in eligible {
        let mut sources: Vec<&Value> = Vec::new();
        if let Some(patient_id) = uuid(&contact, "related_patient_id") {
            if let Some(patient) = patients.get(&patient_id) {
                sources.push(patient);
            }
        } else if let Some(contact_id) = uuid(&contact, "id")
            && let Some(user_ids) = contact_logins.get(&(lead_id, contact_id))
        {
            for user_id in user_ids {
                if let Some(own) = own_lead_identities.get(user_id) {
                    for (source_lead_id, projection) in own {
                        if *source_lead_id != lead_id {
                            sources.push(projection);
                        }
                    }
                }
            }
            for user_id in user_ids {
                if let Some(siblings) = sibling_rep_identities.get(user_id) {
                    for (source_lead_id, projection) in siblings {
                        if *source_lead_id != lead_id {
                            sources.push(projection);
                        }
                    }
                }
            }
        }
        result
            .entry(lead_id)
            .or_default()
            .push(identity_with_sources(
                lead_id,
                position,
                &contact,
                row.as_ref(),
                &sources,
            ));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_patients_free_text_country_becomes_its_iso_code() {
        let contact = json!({
            "id": Uuid::nil().to_string(),
            "relation": "mother",
            "name": "Olena Test",
        });
        let patient = json!({
            "first_name": "Olena",
            "last_name": "Test",
            "country": "Ukraine",
            "residence_country": "Ukraine",
            "birth_country": "Atlantis",
        });
        let identity = identity(
            Uuid::nil(),
            0,
            &contact,
            Some(&json!({ "role": "legal_representative" })),
            Some(&patient),
        );
        assert_eq!(identity.extras["country"], json!("UA"));
        assert_eq!(identity.extras["birth_country"], Value::Null);
        assert_eq!(identity.residences, vec!["UA".to_string()]);
    }

    #[test]
    fn person_details_carry_iso_countries_and_trimmed_texts() {
        let details = person_details(&json!({
            "street": " Testova 13 ",
            "zip": "29000",
            "city": "Lwiw",
            "country": "Ukraine",
            "citizenships": "Ukraine",
            "birth_place": "",
            "birth_country": "ua",
            "id_document_type": "passport",
            "id_document_number": "FA123456",
            "id_issuing_country": "Atlantis",
            "id_issued_on": "2020-01-02",
            "first_name": "Not a detail",
        }));
        assert_eq!(details["street"], "Testova 13");
        assert_eq!(details["country"], "UA");
        assert_eq!(details["citizenships"], json!(["UA"]));
        assert_eq!(details["birth_place"], Value::Null);
        assert_eq!(details["birth_country"], "UA");
        assert_eq!(details["id_issuing_country"], Value::Null);
        assert_eq!(details["id_issued_on"], "2020-01-02");
        assert!(details.get("first_name").is_none());
        let empty = empty_person_details();
        for key in PERSON_DETAIL_KEYS {
            assert!(empty.get(key).is_some(), "{key} must be present");
        }
        assert_eq!(empty["citizenships"], json!([]));
    }

    #[test]
    fn stored_country_codes_stay_codes() {
        let mut extras = json!({ "country": "de", "birth_country": "UA" });
        normalize_countries(&mut extras);
        assert_eq!(extras, json!({ "country": "DE", "birth_country": "UA" }));
    }

    #[test]
    fn own_open_lead_and_sibling_request_fill_missing_fields_while_local_wins() {
        let contact = json!({
            "id": Uuid::nil().to_string(),
            "relation": "mother",
            "name": "Oksana Chip",
            "email": "oksana@example.com",
        });
        let local_row = json!({
            "role": "legal_representative",
            "street": "Local Str. 5",
        });
        let own_lead = json!({
            "first_name": "Oksana",
            "last_name": "Chip",
            "birth_date": "1986-07-14",
            "email": "oksana@example.com",
            "phone": "+491701234567",
            "citizenships": ["UA"],
            "street": "Own Lead Str. 1",
            "zip": "10115",
            "city": "Berlin",
            "country": "DE",
            "residence_country": "DE",
            "birth_place": "Kyiv",
            "birth_country": "UA",
        });
        let sibling_child = json!({
            "first_name": "Oksana",
            "last_name": "Chip",
            "birth_date": "1980-01-01",
            "address_supplement": "c/o Family Chip",
            "country": "AT",
            "citizenships": ["PL"],
            "id_document_type": "passport",
            "id_document_number": "FP998877",
            "id_valid_until": "2032-05-01",
        });

        let resolved = identity_with_sources(
            Uuid::nil(),
            0,
            &contact,
            Some(&local_row),
            &[&own_lead, &sibling_child],
        );

        // Local answer wins over all fallbacks.
        assert_eq!(resolved.extras["street"], json!("Local Str. 5"));
        // Own open lead fills missing fields before sibling child fallback.
        assert_eq!(resolved.contact["birth_date"], json!("1986-07-14"));
        assert_eq!(resolved.contact["phone"], json!("+491701234567"));
        assert_eq!(resolved.extras["zip"], json!("10115"));
        assert_eq!(resolved.extras["city"], json!("Berlin"));
        assert_eq!(resolved.extras["country"], json!("DE"));
        assert_eq!(resolved.extras["birth_place"], json!("Kyiv"));
        assert_eq!(resolved.extras["birth_country"], json!("UA"));
        assert_eq!(resolved.citizenships, vec!["UA".to_string()]);
        assert_eq!(resolved.residences, vec!["DE".to_string()]);
        // Sibling fallback fills only what both local and own lead left empty.
        assert_eq!(
            resolved.extras["address_supplement"],
            json!("c/o Family Chip")
        );
        assert_eq!(resolved.extras["id_document_type"], json!("passport"));
        assert_eq!(resolved.extras["id_document_number"], json!("FP998877"));
        assert_eq!(resolved.extras["id_valid_until"], json!("2032-05-01"));
    }

    #[test]
    fn sibling_projection_drops_unreadable_or_expired_document_metadata() {
        let on = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let contact = json!({
            "name": "Oksana Chip",
            "birth_date": "1986-07-14",
            "phone": "+491701234567",
        });
        let unreadable = sibling_representative_identity(
            Some(&contact),
            Some(&json!({
                "city": "Berlin",
                "country": "DE",
                "id_document_type": "passport",
                "id_document_number": "BAD123",
                "id_document_unreadable": true,
                "id_valid_until": "2032-05-01",
            })),
            on,
        )
        .unwrap();
        assert_eq!(unreadable["city"], json!("Berlin"));
        assert_eq!(unreadable["birth_date"], json!("1986-07-14"));
        assert!(unreadable["id_document_number"].is_null());
        assert!(unreadable["id_document_type"].is_null());

        let expired = sibling_representative_identity(
            Some(&contact),
            Some(&json!({
                "city": "Berlin",
                "country": "DE",
                "id_document_type": "passport",
                "id_document_number": "OLD123",
                "id_document_unreadable": false,
                "id_valid_until": "2026-12-07",
            })),
            on,
        )
        .unwrap();
        assert_eq!(expired["city"], json!("Berlin"));
        assert!(expired["id_document_number"].is_null());
        assert!(expired["id_valid_until"].is_null());
    }
}
