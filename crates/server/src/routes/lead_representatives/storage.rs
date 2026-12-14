use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Person {
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) date_of_birth: Option<NaiveDate>,
    pub(super) birth_place: Option<String>,
    pub(super) birth_country: Option<String>,
    pub(super) citizenships: Vec<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street: Option<String>,
    pub(super) zip: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) id_document_type: Option<String>,
    pub(super) id_document_number: Option<String>,
    pub(super) id_issuing_authority: Option<String>,
    pub(super) id_issuing_country: Option<String>,
    pub(super) id_issued_on: Option<NaiveDate>,
    pub(super) id_valid_until: Option<NaiveDate>,
}

impl Person {
    pub(super) fn of(person: &Representative) -> Self {
        let extras = &person.extras;
        let filled = |value: &str| (!value.is_empty()).then(|| value.to_string());
        Person {
            first_name: filled(&person.first_name),
            last_name: filled(&person.last_name),
            date_of_birth: person.date_of_birth,
            birth_place: extras.birth_place.clone(),
            birth_country: extras.birth_country.clone(),
            citizenships: extras.citizenships.clone(),
            address_supplement: extras.address_supplement.clone(),
            street: extras.street.clone(),
            zip: extras.zip.clone(),
            city: extras.city.clone(),
            country: extras.country.clone(),
            email: person.email.clone(),
            phone: person.phone.clone(),
            id_document_type: extras.id_document_type.clone(),
            id_document_number: extras.id_document_number.clone(),
            id_issuing_authority: extras.id_issuing_authority.clone(),
            id_issuing_country: extras.id_issuing_country.clone(),
            id_issued_on: extras.id_issued_on,
            id_valid_until: extras.id_valid_until,
        }
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "first_name": self.first_name,
            "last_name": self.last_name,
            "date_of_birth": date_text(self.date_of_birth),
            "birth_place": self.birth_place,
            "birth_country": self.birth_country,
            "citizenships": self.citizenships,
            "address_supplement": self.address_supplement,
            "street": self.street,
            "zip": self.zip,
            "city": self.city,
            "country": self.country,
            "email": self.email,
            "phone": self.phone,
            "id_document_type": self.id_document_type,
            "id_document_number": self.id_document_number,
            "id_issuing_authority": self.id_issuing_authority,
            "id_issuing_country": self.id_issuing_country,
            "id_issued_on": date_text(self.id_issued_on),
            "id_valid_until": date_text(self.id_valid_until),
        })
    }

    pub(super) fn name(&self) -> String {
        full_name(
            self.first_name.as_deref().unwrap_or_default(),
            self.last_name.as_deref().unwrap_or_default(),
        )
    }

    pub(super) fn address_line(&self) -> Option<String> {
        let locality = [self.zip.as_deref(), self.city.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let line = [
            self.address_supplement.clone(),
            self.street.clone(),
            Some(locality),
            self.country
                .as_deref()
                .map(crate::routes::documents::german_document_country),
        ]
        .into_iter()
        .flatten()
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
        (!line.is_empty()).then_some(line)
    }
}

pub(super) fn changed_person_fields(before: &Person, after: &Person) -> Vec<&'static str> {
    let (before, after) = (before.to_json(), after.to_json());
    PERSON_FIELDS
        .iter()
        .copied()
        .filter(|field| before[*field] != after[*field])
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct PersonPatch {
    pub(super) role: Option<String>,
    pub(super) relation: Option<String>,
    pub(super) texts: HashMap<&'static str, String>,
    pub(super) citizenships: Option<Vec<String>>,
}

impl PersonPatch {
    pub(super) fn text(&self, field: &str) -> Option<&str> {
        self.texts.get(field).map(String::as_str)
    }

    pub(super) fn sends_address(&self) -> bool {
        ["address_supplement", "street", "zip", "city", "country"]
            .iter()
            .any(|field| self.texts.contains_key(field))
    }
}

pub(super) fn invalid_key(key: &str, message: &str) -> axum::response::Response {
    intake::coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_field",
        message,
        json!({ "field": key }),
    )
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_person_patch(body: &Value) -> Result<PersonPatch, axum::response::Response> {
    let Some(object) = body.as_object() else {
        return Err(invalid_key("body", "A JSON object is expected"));
    };
    let mut patch = PersonPatch::default();
    for (key, value) in object {
        if key == "citizenships" {
            let codes = match value {
                Value::Null => Some(Vec::new()),
                Value::Array(items) => items
                    .iter()
                    .map(|item| item.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>(),
                _ => None,
            };
            let Some(codes) = codes else {
                return Err(invalid_key(key, "A list of country codes is expected"));
            };
            patch.citizenships = Some(codes);
            continue;
        }
        let text = match value {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            _ => return Err(invalid_key(key, "A text is expected")),
        };
        if key == "role" {
            patch.role = Some(text.trim().to_lowercase());
        } else if key == "relation" {
            patch.relation = Some(text.trim().to_lowercase());
        } else if let Some(field) = PERSON_FIELDS
            .iter()
            .copied()
            .find(|field| *field == key.as_str())
        {
            patch.texts.insert(field, text);
        } else {
            return Err(invalid_key(key, "Unknown field"));
        }
    }
    Ok(patch)
}

pub(super) fn iso_country(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    normalize_country_code(Some(value))
        .map_err(|_| field_error(field, "Use an ISO 3166-1 alpha-2 country code"))
}

pub(super) fn apply_person_patch(
    current: &Person,
    patch: &PersonPatch,
    today: NaiveDate,
) -> Result<Person, FieldError> {
    let earliest = NaiveDate::from_ymd_opt(1900, 1, 1).unwrap_or(today);
    let mut next = current.clone();
    if let Some(value) = patch.text("first_name") {
        next.first_name = intake::clean_name(value, "first_name")?;
    }
    if let Some(value) = patch.text("last_name") {
        next.last_name = intake::clean_name(value, "last_name")?;
    }
    if let Some(value) = patch.text("date_of_birth") {
        let date = intake::optional_date(value, "date_of_birth")?;
        if let Some(date) = date {
            if date > today {
                return Err(field_error(
                    "date_of_birth",
                    "Date of birth is in the future",
                ));
            }
            if date < earliest {
                return Err(field_error("date_of_birth", "Date of birth is too early"));
            }
            if crate::routes::leads::is_minor_on(Some(date), today) {
                return Err(field_error(
                    "date_of_birth",
                    "A representative is of full age",
                ));
            }
        }
        next.date_of_birth = date;
    }
    if let Some(value) = patch.text("birth_place") {
        next.birth_place = intake::clean_text(value, "birth_place", 200)?;
    }
    if let Some(value) = patch.text("birth_country") {
        next.birth_country = iso_country(value, "birth_country")?;
    }
    if let Some(values) = &patch.citizenships {
        next.citizenships = normalize_citizenships(values)
            .map_err(|message| field_error("citizenships", message))?;
    }
    if let Some(value) = patch.text("address_supplement") {
        next.address_supplement = intake::clean_text(value, "address_supplement", 200)?;
    }
    if let Some(value) = patch.text("street") {
        next.street = intake::clean_text(value, "street", 200)?;
    }
    if let Some(value) = patch.text("zip") {
        next.zip = intake::clean_text(value, "zip", 20)?;
    }
    if let Some(value) = patch.text("city") {
        next.city = intake::clean_city(value, "city")?;
    }
    if let Some(value) = patch.text("country") {
        next.country = iso_country(value, "country")?;
    }
    if let Some(value) = patch.text("email") {
        let email = intake::clean_text(value, "email", 254)?.map(|email| email.to_lowercase());
        if let Some(email) = email.as_deref() {
            if !crate::email_address::has_valid_format(email) {
                return Err(field_error("email", "Invalid e-mail address"));
            }
            if crate::email_address::no_mail_domain_of_change(current.email.as_deref(), email)
                .is_some()
            {
                return Err(FieldError {
                    code: crate::email_address::EMAIL_DOMAIN_NO_MAIL,
                    field: "email",
                    message: "The domain of this e-mail address accepts no mail",
                });
            }
        }
        next.email = email;
    }
    if let Some(value) = patch.text("phone") {
        next.phone = intake::clean_phone(value, "phone")?;
    }
    if let Some(value) = patch.text("id_document_type") {
        next.id_document_type =
            intake::one_of(value, "id_document_type", &intake::ID_DOCUMENT_TYPE_VALUES)?;
    }
    if let Some(value) = patch.text("id_document_number") {
        next.id_document_number =
            crate::services::identity_document::document_number(value, "id_document_number")?;
    }
    if let Some(value) = patch.text("id_issuing_authority") {
        next.id_issuing_authority = intake::clean_text(value, "id_issuing_authority", 200)?;
    }
    if let Some(value) = patch.text("id_issuing_country") {
        next.id_issuing_country = iso_country(value, "id_issuing_country")?;
    }
    if let Some(value) = patch.text("id_issued_on") {
        let issued_on = intake::optional_date(value, "id_issued_on")?;
        if issued_on.is_some_and(|date| date > today) {
            return Err(field_error(
                "id_issued_on",
                "Date of issue is in the future",
            ));
        }
        if issued_on.is_some_and(|date| date < earliest) {
            return Err(field_error("id_issued_on", "Date of issue is too early"));
        }
        next.id_issued_on = issued_on;
    }
    if let Some(value) = patch.text("id_valid_until") {
        let valid_until = intake::optional_date(value, "id_valid_until")?;
        if valid_until.is_some_and(|date| date < today) {
            return Err(FieldError {
                code: "id_document_expired",
                field: "id_valid_until",
                message: "The identity document has expired",
            });
        }
        next.id_valid_until = valid_until;
    }
    if patch.text("id_issued_on").is_some() || patch.text("id_valid_until").is_some() {
        crate::services::identity_document::check_dates(
            next.id_issued_on,
            next.id_valid_until,
            next.date_of_birth,
            today,
        )?;
    }
    if next.last_name.is_none() {
        return Err(field_error("last_name", "Required"));
    }
    Ok(next)
}

pub(super) fn write_entry(
    contacts: &mut Vec<Value>,
    id: Uuid,
    person: &Person,
    relation: &str,
    address_sent: bool,
) {
    let name = person.name();
    let birth_date = date_text(person.date_of_birth);
    if let Some(entry) = contacts
        .iter_mut()
        .find(|entry| entry_id(entry) == Some(id))
        .and_then(Value::as_object_mut)
    {
        entry.insert("name".into(), json!(name));
        entry.insert("birth_date".into(), json!(birth_date));
        entry.insert("email".into(), json!(person.email));
        entry.insert("phone".into(), json!(person.phone));
        if address_sent {
            entry.insert("address".into(), json!(person.address_line()));
        }
        return;
    }
    contacts.push(json!({
        "id": id,
        "related_patient_id": null,
        "name": name,
        "email": person.email,
        "phone": person.phone,
        "relation": relation,
        "birth_date": birth_date,
        "address": person.address_line(),
    }));
}

pub(super) async fn store_row(
    conn: &mut PgConnection,
    lead_id: Uuid,
    contact_id: Uuid,
    role: &str,
    origin: &str,
    person: &Person,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO lead_representatives (
               lead_id, contact_id, role, contact_origin, first_name, last_name, birth_place,
               birth_country, citizenships, address_supplement, street, zip, city, country, id_document_type,
               id_document_number, id_issuing_authority, id_issuing_country, id_issued_on,
               id_valid_until, updated_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $21, $10, $11, $12, $13, $14, $15, $16,
                   $17, $18, $19, $20)
           ON CONFLICT (lead_id, contact_id) DO UPDATE SET
               role = EXCLUDED.role,
               first_name = EXCLUDED.first_name,
               last_name = EXCLUDED.last_name,
               birth_place = EXCLUDED.birth_place,
               birth_country = EXCLUDED.birth_country,
               citizenships = EXCLUDED.citizenships,
               address_supplement = EXCLUDED.address_supplement,
               street = EXCLUDED.street,
               zip = EXCLUDED.zip,
               city = EXCLUDED.city,
               country = EXCLUDED.country,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()"#,
    )
    .bind(lead_id)
    .bind(contact_id)
    .bind(role)
    .bind(origin)
    .bind(&person.first_name)
    .bind(&person.last_name)
    .bind(&person.birth_place)
    .bind(&person.birth_country)
    .bind(&person.citizenships)
    .bind(&person.street)
    .bind(&person.zip)
    .bind(&person.city)
    .bind(&person.country)
    .bind(&person.id_document_type)
    .bind(&person.id_document_number)
    .bind(&person.id_issuing_authority)
    .bind(&person.id_issuing_country)
    .bind(person.id_issued_on)
    .bind(person.id_valid_until)
    .bind(actor)
    .bind(&person.address_supplement)
    .execute(conn)
    .await
    .map(|_| ())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn store_staff_person(
    conn: &mut PgConnection,
    lead_id: Uuid,
    representation: &Representation,
    representative_id: Uuid,
    role: &str,
    next: &Person,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let parent_payer = lead_payer::load_declaration(&mut *conn, lead_id)
        .await?
        .filter(|payer| {
            payer.is_third_party()
                && payer_same_person(representation, Some(payer)) == Some(representative_id)
        });
    if let Some(mut payer) = parent_payer {
        payer.place_of_birth = next.birth_place.clone();
        payer.citizenships = next.citizenships.clone();
        payer.address_supplement = next.address_supplement.clone();
        payer.street = next.street.clone();
        payer.zip = next.zip.clone();
        payer.city = next.city.clone();
        payer.country = next.country.clone();
        lead_payer::adopt_payer_identity(&mut *conn, lead_id, &payer, Some(actor), None).await?;
    }
    store_row(
        conn,
        lead_id,
        representative_id,
        role,
        ORIGIN_STAFF,
        next,
        actor,
    )
    .await
}

pub(crate) const CONTACT_DETAIL_FIELDS: [&str; 3] =
    ["citizenships", "birth_place", "birth_country"];

#[derive(Clone, Debug, Default)]
pub(crate) struct ContactDetailsEdit {
    pub index: usize,
    pub contact_id: Uuid,
    pub values: Map<String, Value>,
    pub base: Option<Map<String, Value>>,
}

pub(super) fn contact_details_refusal(
    edit: &ContactDetailsEdit,
    code: &str,
    contact_field: &str,
    message: &str,
) -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": code,
            "code": code,
            "message": message,
            "field": "trusted_contacts",
            "contact_index": edit.index,
            "contact_id": edit.contact_id,
            "contact_field": contact_field,
        })),
    )
        .into_response()
}

pub(crate) async fn sync_wizard_contacts(
    conn: &mut PgConnection,
    lead_id: Uuid,
    edits: &[ContactDetailsEdit],
    actor: Uuid,
) -> Result<Result<bool, axum::response::Response>, sqlx::Error> {
    let Some(loaded) = load(&mut *conn, lead_id).await? else {
        return Ok(Ok(false));
    };
    let mut changed = false;
    for person in &loaded.representation.representatives {
        let current = Person::of(person);
        if !person.has_data
            || (person.extras.first_name == current.first_name
                && person.extras.last_name == current.last_name)
        {
            continue;
        }
        sqlx::query(
            r#"UPDATE lead_representatives
               SET first_name = $3, last_name = $4, updated_by = $5, updated_at = now()
               WHERE lead_id = $1 AND contact_id = $2"#,
        )
        .bind(lead_id)
        .bind(person.id)
        .bind(&current.first_name)
        .bind(&current.last_name)
        .bind(actor)
        .execute(&mut *conn)
        .await?;
    }
    let today = crate::app_time::today();
    let empty = |value: &Value| match value {
        Value::String(text) if text.trim().is_empty() => Value::Null,
        Value::Array(items) if items.is_empty() => Value::Null,
        value => value.clone(),
    };
    for edit in edits {
        let mut sent = Map::new();
        for (key, value) in &edit.values {
            if !CONTACT_DETAIL_FIELDS.contains(&key.as_str()) {
                return Ok(Err(contact_details_refusal(
                    edit,
                    "invalid_field",
                    key,
                    "Unknown field",
                )));
            }
            if parse_person_patch(&json!({ key.as_str(): value })).is_err() {
                return Ok(Err(contact_details_refusal(
                    edit,
                    "invalid_field",
                    key,
                    if key == "citizenships" {
                        "A list of country codes is expected"
                    } else {
                        "A text is expected"
                    },
                )));
            }
            let as_loaded = edit
                .base
                .as_ref()
                .and_then(|base| base.get(key))
                .is_some_and(|loaded| empty(loaded) == empty(value));
            if !as_loaded {
                sent.insert(key.clone(), value.clone());
            }
        }
        let Some(first_key) = sent.keys().next().cloned() else {
            continue;
        };
        let Some(person) = loaded.representation.find(edit.contact_id) else {
            return Ok(Err(contact_details_refusal(
                edit,
                "trusted_contact_not_representative",
                &first_key,
                "Only a parent, guardian or representative has these data",
            )));
        };
        let patch = match parse_person_patch(&Value::Object(sent)) {
            Ok(patch) => patch,
            Err(_) => {
                return Ok(Err(contact_details_refusal(
                    edit,
                    "invalid_field",
                    &first_key,
                    "Invalid value",
                )));
            }
        };
        let current = Person::of(person);
        let next = match apply_person_patch(&current, &patch, today) {
            Ok(next) => next,
            Err(error) => {
                return Ok(Err(contact_details_refusal(
                    edit,
                    error.code,
                    error.field,
                    error.message,
                )));
            }
        };
        let fields = changed_person_fields(&current, &next);
        if fields.is_empty() {
            continue;
        }
        store_staff_person(
            &mut *conn,
            lead_id,
            &loaded.representation,
            person.id,
            person.role,
            &next,
            actor,
        )
        .await?;
        audit::write_in_transaction(
            &mut *conn,
            &audit::domain_event(
                "update_lead_representative_details",
                Some(actor),
                "lead",
                Some(lead_id),
                json!({
                    "representative_id": person.id,
                    "role": person.role,
                    "fields": fields,
                    "source": "trusted_contacts",
                }),
            ),
        )
        .await?;
        changed = true;
    }
    Ok(Ok(changed))
}

pub(crate) async fn ensure_row_for_upload(
    conn: &mut PgConnection,
    lead_id: Uuid,
    representative_id: Uuid,
    actor: Uuid,
) -> Result<bool, sqlx::Error> {
    let Some(loaded) = load(&mut *conn, lead_id).await? else {
        return Ok(false);
    };
    let Some(person) = loaded.representation.find(representative_id) else {
        return Ok(false);
    };
    if !person.has_data {
        store_row(
            conn,
            lead_id,
            representative_id,
            person.role,
            ORIGIN_STAFF,
            &Person::of(person),
            actor,
        )
        .await?;
    }
    Ok(true)
}

pub(crate) async fn upload_target(
    state: &AppState,
    lead_id: Uuid,
    representative_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    Ok(load(&mut conn, lead_id).await?.and_then(|loaded| {
        loaded
            .representation
            .find(representative_id)
            .map(Representative::name)
    }))
}

pub(super) async fn store_lead(
    conn: &mut PgConnection,
    lead_id: Uuid,
    contacts: Option<&[Value]>,
    marker: &Value,
) -> Result<(), sqlx::Error> {
    let Some(contacts) = contacts else {
        return sqlx::query(
            r#"UPDATE leads
               SET portal_field_updates = portal_field_updates || $2::jsonb, updated_at = now()
               WHERE id = $1"#,
        )
        .bind(lead_id)
        .bind(marker)
        .execute(conn)
        .await
        .map(|_| ());
    };
    let first = contacts.first();
    let text = |key: &str| first.and_then(|entry| entry_text(entry, key));
    sqlx::query(
        r#"UPDATE leads
           SET trusted_contacts = $2::jsonb,
               trusted_contact_name = $3,
               trusted_contact_phone = $4,
               trusted_contact_relation = $5,
               trusted_contact_birth_date = $6,
               trusted_contact_address = $7,
               trusted_contact_email = $8,
               portal_field_updates = portal_field_updates || $9::jsonb,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(Value::Array(contacts.to_vec()))
    .bind(text("name"))
    .bind(text("phone"))
    .bind(text("relation"))
    .bind(text("birth_date").and_then(|value| NaiveDate::parse_from_str(&value, "%Y-%m-%d").ok()))
    .bind(text("address"))
    .bind(text("email"))
    .bind(marker)
    .execute(conn)
    .await
    .map(|_| ())
}

pub(super) async fn finish_cabinet_write(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    contacts: Option<&[Value]>,
    actor: Uuid,
    kind: AccessKind,
) -> Result<(), sqlx::Error> {
    if let Some(contacts) = contacts {
        store_lead(&mut *tx, lead_id, Some(contacts), &json!({})).await?;
    }
    crate::routes::lead_portal_guardians::auto_link_parent_logins_in_tx(tx, lead_id, Some(actor))
        .await?;
    let state = load(&mut *tx, lead_id).await?.unwrap_or_default();
    let now = intake::portal_update_time(&mut *tx).await?;
    let marker = json!({
        REPRESENTATION_MARKER: {
            "at": now,
            "by": actor,
            "kind": kind.as_str(),
            "hash": intake::value_marker(
                lead_id,
                REPRESENTATION_MARKER,
                Some(&marker_value(&state)),
            ),
        }
    });
    store_lead(&mut *tx, lead_id, None, &marker).await
}

#[derive(Default)]
pub(super) struct StagedFiles(pub(super) Vec<StagedDocumentDelete>);

impl StagedFiles {
    pub(super) async fn rollback(&self) {
        for staged in &self.0 {
            crate::routes::documents::rollback_staged_document_delete(staged).await;
        }
    }

    pub(super) async fn finalize(&self) {
        for staged in &self.0 {
            crate::routes::documents::finalize_staged_document_delete(staged).await;
        }
    }
}

pub(super) fn in_use() -> axum::response::Response {
    intake::coded(
        StatusCode::CONFLICT,
        "representative_in_use",
        "This person cannot be removed here; please contact GMED",
        json!({}),
    )
}

pub(super) async fn remove_person(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    staged: &mut StagedFiles,
    lead_id: Uuid,
    contacts: &mut Vec<Value>,
    representative_id: Uuid,
    actor: Uuid,
    kind: AccessKind,
) -> Result<usize, axum::response::Response> {
    let uploads = sqlx::query(
        r#"SELECT u.document_id, u.kind, u.reviewed_at, d.storage_key, d.patient_id, d.lead_id,
                  d.signed_at,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id)
                      AS in_review
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.lead_id = $1
             AND u.representative_id = $2
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           ORDER BY u.created_at, u.document_id
           FOR UPDATE OF u, d"#,
    )
    .bind(lead_id)
    .bind(representative_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| intake::internal(error, "lock representative uploads"))?;
    let used = uploads.iter().any(|upload| {
        intake::upload_taken_over(upload)
            || upload
                .try_get::<Option<Uuid>, _>("patient_id")
                .ok()
                .flatten()
                .is_some()
            || upload.try_get::<Option<Uuid>, _>("lead_id").ok().flatten() != Some(lead_id)
            || upload.try_get::<bool, _>("shared").unwrap_or(true)
            || upload.try_get::<bool, _>("in_review").unwrap_or(true)
    });
    if used {
        return Err(in_use());
    }
    for upload in &uploads {
        let document_id: Uuid = upload
            .try_get("document_id")
            .map_err(|error| intake::internal(error, "read representative upload"))?;
        let storage_key: Option<String> = upload.try_get("storage_key").ok().flatten();
        let file =
            crate::routes::documents::stage_document_file_delete(storage_key.as_deref()).await?;
        let file_removed = file.is_some();
        staged.0.extend(file);
        let withdrawn = async {
            sqlx::query(
                r#"UPDATE documents
                   SET status = 'archived',
                       visibility = 'internal',
                       storage_key = NULL,
                       file_deleted_at = now(),
                       file_deleted_by = $2,
                       file_delete_reason = 'Removed by the patient in the portal before review'
                   WHERE id = $1"#,
            )
            .bind(document_id)
            .bind(actor)
            .execute(&mut **tx)
            .await?;
            sqlx::query(
                "UPDATE lead_portal_uploads SET withdrawn_at = now() WHERE document_id = $1",
            )
            .bind(document_id)
            .execute(&mut **tx)
            .await?;
            audit::write_in_transaction(
                &mut *tx,
                &audit::domain_event(
                    "lead_portal_withdraw_document",
                    Some(actor),
                    "document",
                    Some(document_id),
                    json!({
                        "lead_id": lead_id,
                        "access_kind": kind.as_str(),
                        "kind": upload.try_get::<String, _>("kind").unwrap_or_default(),
                        "file_removed_from_disk": file_removed,
                        "representative_removed": true,
                    }),
                ),
            )
            .await
        }
        .await;
        withdrawn.map_err(|error| intake::internal(error, "withdraw representative upload"))?;
        let derived = crate::routes::documents::purge_document_derived_content_in_tx(
            tx,
            &[document_id],
            Some(actor),
        )
        .await
        .map_err(|error| {
            intake::internal(error, "remove derived content of representative upload")
        })?;
        for storage_key in &derived.translated_document_files {
            staged.0.extend(
                crate::routes::documents::stage_document_file_delete(Some(storage_key.as_str()))
                    .await?,
            );
        }
    }
    sqlx::query("DELETE FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2")
        .bind(lead_id)
        .bind(representative_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| intake::internal(error, "delete representative"))?;
    crate::routes::lead_invoice_recipient::forget_removed_parent(
        &mut *tx,
        lead_id,
        representative_id,
        actor,
    )
    .await
    .map_err(|error| intake::internal(error, "clear invoice recipient"))?;
    contacts.retain(|entry| entry_id(entry) != Some(representative_id));
    audit::write_in_transaction(
        &mut *tx,
        &audit::domain_event(
            "lead_portal_remove_representative",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({
                "representative_id": representative_id,
                "access_kind": kind.as_str(),
                "documents_withdrawn": uploads.len(),
            }),
        ),
    )
    .await
    .map_err(|error| intake::internal(error, "audit representative removal"))?;
    Ok(uploads.len())
}

pub(super) async fn request_response(
    state: &AppState,
    lead_id: Uuid,
    user_id: Uuid,
    kind: AccessKind,
    status: StatusCode,
) -> axum::response::Response {
    match intake::request_payload(state, lead_id, user_id, kind).await {
        Ok(payload) => (status, Json(payload)).into_response(),
        Err(error) => intake::internal(error, "load request"),
    }
}

pub(crate) async fn publish_cabinet_change(
    state: &AppState,
    lead_id: Uuid,
    user_id: Uuid,
    kind: AccessKind,
) {
    crate::realtime::publish_lead_event(
        state,
        Some(user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": REPRESENTATION_MARKER, "access_kind": kind.as_str() }),
    )
    .await;
}
