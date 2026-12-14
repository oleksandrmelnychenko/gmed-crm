use super::*;

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortalPayerInput {
    pub(crate) payer_kind: String,
    pub(crate) payer_representative_id: Option<Uuid>,
    pub(super) payer_type: Option<String>,
    pub(super) organisation_name: Option<String>,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) date_of_birth: Option<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street: Option<String>,
    pub(super) zip: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    #[serde(default)]
    pub(super) citizenships: Vec<String>,
    pub(super) relationship_kind: Option<String>,
    pub(super) relationship: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) messenger: Option<Option<String>>,
    pub(super) contact_consent: Option<bool>,
    #[serde(default)]
    pub(super) contact_consent_recorded_how: Option<String>,
    #[serde(default)]
    pub(super) contact_consent_recorded_note: Option<String>,
    pub(super) acts_on_own_account: Option<bool>,
    pub(super) beneficial_owner: Option<String>,
}

pub(crate) enum PortalPayerError {
    Invalid {
        code: &'static str,
        field: &'static str,
    },
    Database(sqlx::Error),
}

impl From<sqlx::Error> for PortalPayerError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

pub(super) fn portal_field_of(code: &str) -> &'static str {
    match code {
        "payer_kind_invalid" | "payer_self_minor" => "payer_kind",
        "payer_representative_missing"
        | "payer_representative_invalid"
        | "payer_representative_not_minor" => "payer_representative_id",
        "payer_type_invalid" => "payer_type",
        "payer_organisation_name_too_long" => "payer_organisation_name",
        "payer_relationship_kind_invalid" => "payer_relationship_kind",
        "payer_date_of_birth_invalid" => "payer_date_of_birth",
        "payer_email_invalid" | "payer_email_domain_no_mail" => "payer_email",
        "payer_phone_invalid" => "payer_phone",
        "payer_messenger_too_long" => "payer_messenger",
        "payer_country_invalid" => "payer_country",
        "payer_citizenships_invalid" => "payer_citizenships",
        "payer_beneficial_owner_too_long" => "payer_beneficial_owner",
        _ => "payer",
    }
}

pub(super) fn changed_json_fields(before: &Value, after: &Value) -> Vec<String> {
    let keys: std::collections::BTreeSet<_> = before
        .as_object()
        .into_iter()
        .flat_map(|v| v.keys())
        .chain(after.as_object().into_iter().flat_map(|v| v.keys()))
        .collect();
    keys.into_iter()
        .filter(|key| before.get(*key) != after.get(*key))
        .cloned()
        .collect()
}

pub(crate) fn same_payer_key(earlier: &Value, later: &Value) -> bool {
    same_key_completed(earlier, later, PAYER_KEY_COMPLETABLE, PAYER_KEY_TYPE)
}

pub(super) const PAYER_KEY_TYPE: usize = 0;

pub(super) const IDENTITY_KEY_TYPE: usize = 1;

pub(super) const PAYER_KEY_COMPLETABLE: &[usize] = &[4];

pub(super) const IDENTITY_KEY_COMPLETABLE: &[usize] = &[5, 6, 7, 8, 9];

pub(super) fn same_key_completed(
    earlier: &Value,
    later: &Value,
    completable: &[usize],
    payer_type: usize,
) -> bool {
    match (earlier.as_array(), later.as_array()) {
        (Some(earlier), Some(later)) if earlier.len() == later.len() => earlier
            .iter()
            .zip(later)
            .enumerate()
            .all(|(index, (earlier, later))| {
                if index == payer_type {
                    return normalized_payer_type(earlier) == normalized_payer_type(later);
                }
                let earlier = normalized_key_part(earlier);
                earlier == normalized_key_part(later)
                    || (earlier.is_null() && completable.contains(&index))
            }),
        _ => earlier == later,
    }
}

pub(super) fn normalized_key_part(part: &Value) -> Value {
    match part {
        Value::String(text) => match normalized_payer_name(text) {
            normalized if normalized.is_empty() => Value::Null,
            normalized => Value::String(normalized),
        },
        other => other.clone(),
    }
}

pub(super) fn normalized_payer_type(part: &Value) -> Value {
    match part.as_str() {
        Some(PAYER_TYPE_PERSON) | None => part.clone(),
        Some(_) => json!("organisation"),
    }
}

pub(super) fn normalized_payer_name(text: &str) -> String {
    text.split(|character: char| character.is_whitespace() || character == '-')
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

impl Declaration {
    pub(super) fn keep_patient_consents(&mut self, previous: Option<&Self>) {
        let same = previous.filter(|previous| {
            self.is_third_party() && previous.is_third_party() && previous.same_payer(self)
        });
        self.contact_consent_at = same.and_then(|previous| previous.contact_consent_at);
        self.cost_estimate_consent_at = same.and_then(|previous| previous.cost_estimate_consent_at);
    }

    pub(crate) fn payer_key(&self) -> Value {
        json!([
            self.payer_type,
            self.organisation_name,
            self.first_name,
            self.last_name,
            self.date_of_birth,
        ])
    }

    pub(crate) fn same_payer(&self, other: &Self) -> bool {
        same_payer_key(&self.payer_key(), &other.payer_key())
    }

    pub(crate) fn same_identity(&self, other: &Self) -> bool {
        same_key_completed(
            &self.identity_key(),
            &other.identity_key(),
            IDENTITY_KEY_COMPLETABLE,
            IDENTITY_KEY_TYPE,
        )
    }

    pub(super) fn portal_json(&self) -> Value {
        let mut value = json!({
            "payer_kind": self.payer_kind,
            "payer_type": self.payer_type,
            "organisation_name": self.organisation_name,
            "first_name": self.first_name,
            "last_name": self.last_name,
            "date_of_birth": self.date_of_birth.map(|date| date.format("%Y-%m-%d").to_string()),
            "address_supplement": self.address_supplement,
            "street": self.street,
            "zip": self.zip,
            "city": self.city,
            "country": self.country,
            "citizenships": self.citizenships,
            "relationship_kind": self.relationship_kind,
            "relationship": self.relationship,
            "email": self.email,
            "phone": self.phone,
            "contact_consent_at": self.contact_consent_at,
            "acts_on_own_account": self.own_account_answered.then_some(self.acts_on_own_account),
            "beneficial_owner": self
                .beneficial_owner_name
                .as_ref()
                .filter(|_| self.own_account_answered && !self.acts_on_own_account),
        });
        if let Some(messenger) = &self.messenger {
            value["messenger"] = json!(messenger);
        }
        if let Some(id) = self.payer_representative_id {
            value["payer_representative_id"] = json!(id);
        }
        value
    }
}

pub(crate) async fn load_declaration(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Declaration>, sqlx::Error> {
    let Some(mut declaration) = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {DECLARATION_COLUMNS} FROM lead_payer_declarations WHERE lead_id = $1"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .as_ref()
    .map(Declaration::from_row) else {
        return Ok(None);
    };
    crate::routes::lead_invoice_recipient::fill_section_seven(conn, lead_id, &mut declaration)
        .await?;
    Ok(Some(declaration))
}

#[derive(Clone, Debug)]
pub(crate) struct PatientDeclaration {
    pub lead_id: Uuid,
    pub declaration: Declaration,
    pub converted_at: DateTime<Utc>,
    pub declared_at: Option<DateTime<Utc>>,
}

pub(crate) async fn patient_declaration(
    conn: &mut PgConnection,
    patient_id: Uuid,
) -> Result<Option<PatientDeclaration>, sqlx::Error> {
    let declaration_columns = DECLARATION_COLUMNS
        .split(',')
        .map(|column| format!("d.{}", column.trim()))
        .collect::<Vec<_>>()
        .join(", ");
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.lead_id, l.status_changed_at AS converted_at, {declaration_columns}
           FROM lead_payer_declarations d
           JOIN leads l ON l.id = d.lead_id
           WHERE d.patient_id = $1 AND l.converted_patient_id = $1
           ORDER BY l.status_changed_at DESC NULLS LAST, d.updated_at DESC, d.lead_id DESC
           LIMIT 1"#
    )))
    .bind(patient_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let lead_id: Uuid = row.try_get("lead_id").unwrap_or_default();
    let mut declaration = Declaration::from_row(&row);
    crate::routes::lead_invoice_recipient::fill_section_seven(conn, lead_id, &mut declaration)
        .await?;
    Ok(Some(PatientDeclaration {
        lead_id,
        declaration,
        converted_at: row
            .try_get::<DateTime<Utc>, _>("converted_at")
            .unwrap_or_else(|_| Utc::now()),
        declared_at: row
            .try_get::<Option<DateTime<Utc>>, _>("identity_changed_at")
            .ok()
            .flatten()
            .or_else(|| {
                row.try_get::<Option<DateTime<Utc>>, _>("created_at")
                    .ok()
                    .flatten()
            }),
    }))
}

pub(super) const PAYER_ANSWERED_HIDDEN_KEYS: [&str; 10] = [
    "date_of_birth",
    "address_supplement",
    "street",
    "zip",
    "city",
    "country",
    "citizenships",
    "email",
    "phone",
    "messenger",
];

pub(crate) fn portal_payload(declaration: Option<&Declaration>, answered_by_payer: bool) -> Value {
    let Some(declaration) = declaration else {
        return Value::Null;
    };
    let mut value = declaration.portal_json();
    if answered_by_payer {
        for key in PAYER_ANSWERED_HIDDEN_KEYS {
            value[key] = Value::Null;
        }
    }
    value["answered_by_payer"] = json!(answered_by_payer);
    value["cost_estimate_consent_at"] = json!(declaration.cost_estimate_consent_at);
    value
}

pub(crate) fn portal_missing(declaration: Option<&Declaration>) -> Vec<&'static str> {
    let Some(declaration) = declaration else {
        return vec!["payer_kind"];
    };
    let mut missing = Vec::new();
    if declaration.is_third_party() {
        if declaration.is_organisation() {
            if blank(&declaration.organisation_name) {
                missing.push("payer_organisation_name");
            }
        } else {
            if blank(&declaration.first_name) {
                missing.push("payer_first_name");
            }
            if blank(&declaration.last_name) {
                missing.push("payer_last_name");
            }
            if declaration.citizenships.is_empty() {
                missing.push("payer_citizenships");
            }
        }
        match declaration.relationship_kind.as_deref() {
            None => missing.push("payer_relationship_kind"),
            Some(RELATIONSHIP_KIND_OTHER) if blank(&declaration.relationship) => {
                missing.push("payer_relationship");
            }
            Some(_) => {}
        }
        if declaration.is_organisation() && declaration.country.is_none() {
            missing.push("payer_country");
        }
        if declaration.contact_consent_at.is_none() {
            missing.push("payer_contact_consent");
        }
        if declaration.cost_estimate_consent_at.is_none() {
            missing.push("payer_cost_estimate_consent");
        }
    }
    missing
}

pub(crate) fn portal_missing_contact(declaration: Option<&Declaration>) -> Vec<&'static str> {
    let Some(declaration) = declaration.filter(|declaration| declaration.is_third_party()) else {
        return Vec::new();
    };
    let mut missing = Vec::new();
    if blank(&declaration.email) {
        missing.push("payer_email");
    }
    if !declaration.is_organisation() && declaration.country.is_none() {
        missing.push("payer_country");
    }
    missing
}

pub(crate) fn portal_missing_own_account(declaration: Option<&Declaration>) -> Vec<&'static str> {
    match declaration.filter(|declaration| declaration.own_account_answered) {
        None => vec!["payer_own_account"],
        Some(declaration)
            if !declaration.acts_on_own_account && blank(&declaration.beneficial_owner_name) =>
        {
            vec!["payer_beneficial_owner"]
        }
        Some(_) => Vec::new(),
    }
}

pub(crate) fn portal_marker_value(declaration: &Declaration) -> String {
    declaration.portal_json().to_string()
}

pub(super) fn declaration_from_portal(
    previous: Option<&Declaration>,
    input: &PortalPayerInput,
    today: NaiveDate,
    now: DateTime<Utc>,
) -> Result<Declaration, &'static str> {
    if input.payer_type.as_deref().map(str::trim) == Some("insurance") {
        return Err("payer_type_invalid");
    }
    if input
        .beneficial_owner
        .as_deref()
        .is_some_and(|value| value.trim().chars().count() > LONG_TEXT_MAX)
    {
        return Err("payer_beneficial_owner_too_long");
    }
    let own_account_sent = input.acts_on_own_account.is_some() || input.beneficial_owner.is_some();
    let staff = DeclarationInput {
        payer_kind: input.payer_kind.clone(),
        payer_representative_id: input.payer_representative_id,
        acts_on_own_account: Some(
            input
                .acts_on_own_account
                .unwrap_or_else(|| previous.is_none_or(|previous| previous.acts_on_own_account)),
        ),
        beneficial_owner_name: if own_account_sent {
            input.beneficial_owner.clone()
        } else {
            previous.and_then(|previous| previous.beneficial_owner_name.clone())
        },
        beneficial_owner_note: previous.and_then(|previous| previous.beneficial_owner_note.clone()),
        source_of_funds: previous.and_then(|previous| previous.source_of_funds.clone()),
        source_of_funds_description: previous
            .and_then(|previous| previous.source_of_funds_description.clone()),
        source_of_funds_document_id: previous
            .and_then(|previous| previous.source_of_funds_document_id),
        payer_type: Some(input.payer_type.clone()),
        organisation_name: Some(input.organisation_name.clone()),
        first_name: input.first_name.clone(),
        last_name: input.last_name.clone(),
        date_of_birth: input.date_of_birth.clone(),
        place_of_birth: None,
        address_supplement: input.address_supplement.clone(),
        street: input.street.clone(),
        zip: input.zip.clone(),
        city: input.city.clone(),
        country: input.country.clone(),
        citizenships: input.citizenships.clone(),
        relationship_kind: Some(input.relationship_kind.clone()),
        relationship: input.relationship.clone(),
        email: input.email.clone(),
        phone: input.phone.clone(),
        messenger: input.messenger.clone(),
        payer_informed: false,
        self_funds_source: None,
        self_funds_description: None,
        invoice_vat_id: None,
        invoice_tax_number: None,
        organisation_legal_form: None,
        organisation_register_number: None,
    };
    let mut declaration = declaration_from_input(&staff, previous, today)?;
    declaration.own_account_answered = input.acts_on_own_account.is_some()
        || previous.is_some_and(|previous| previous.own_account_answered);
    if previous
        .is_none_or(|previous| previous.beneficial_owner_name != declaration.beneficial_owner_name)
    {
        declaration.beneficial_owner_note = None;
    }
    let same_payer = previous.filter(|previous| {
        previous.is_third_party()
            && declaration.is_third_party()
            && previous.same_payer(&declaration)
    });
    if let Some(previous) = same_payer {
        declaration.place_of_birth = previous.place_of_birth.clone();
        declaration.payer_informed_at = previous.payer_informed_at;
        declaration.payer_informed_by = previous.payer_informed_by;
        declaration.payer_informed_via = previous.payer_informed_via.clone();
    }
    if declaration.is_third_party() {
        let recorded = same_payer.and_then(|previous| previous.contact_consent_at);
        declaration.contact_consent_at = match input.contact_consent {
            Some(true) => Some(recorded.unwrap_or(now)),
            Some(false) => None,
            None => recorded,
        };
        declaration.cost_estimate_consent_at =
            same_payer.and_then(|previous| previous.cost_estimate_consent_at);
    }
    Ok(declaration)
}

pub(super) async fn consent_recorded_ways(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> sqlx::Result<Vec<(&'static str, Value)>> {
    const COLUMNS: [&str; 4] = [
        "contact_consent_recorded_how",
        "contact_consent_recorded_note",
        "cost_estimate_consent_recorded_how",
        "cost_estimate_consent_recorded_note",
    ];
    let row = sqlx::query(
        r#"SELECT contact_consent_recorded_how, contact_consent_recorded_note,
                  cost_estimate_consent_recorded_how, cost_estimate_consent_recorded_note
           FROM lead_payer_declarations WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    COLUMNS
        .into_iter()
        .map(|column| {
            let value = match row.as_ref() {
                Some(row) => row.try_get::<Option<String>, _>(column)?,
                None => None,
            };
            Ok((column, value.map_or(Value::Null, Value::from)))
        })
        .collect()
}

pub(super) fn staff_contact_consent_record(
    input: &PortalPayerInput,
) -> Result<(String, Option<String>), PortalPayerError> {
    let how = input
        .contact_consent_recorded_how
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    if !crate::routes::lead_portal_intake::STAFF_CONSENT_CHANNELS.contains(&how) {
        return Err(PortalPayerError::Invalid {
            code: "consent_recorded_how_required",
            field: "payer_contact_consent",
        });
    }
    let note = input
        .contact_consent_recorded_note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty());
    if note.is_some_and(|note| note.chars().count() > 500) {
        return Err(PortalPayerError::Invalid {
            code: "invalid_field",
            field: "payer_contact_consent",
        });
    }
    Ok((how.to_string(), note.map(str::to_string)))
}

impl PortalPayerInput {
    pub(crate) fn answers_own_account(&self) -> bool {
        self.acts_on_own_account.is_some()
    }
}

pub(crate) async fn save_own_account_from_portal(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
    input: &PortalPayerInput,
) -> Result<Option<Declaration>, PortalPayerError> {
    let Some(acts) = input.acts_on_own_account else {
        return Ok(None);
    };
    let Some(mut declaration) = load_declaration(conn, lead_id).await? else {
        return Ok(None);
    };
    let owner =
        text(&input.beneficial_owner, LONG_TEXT_MAX).map_err(|code| PortalPayerError::Invalid {
            code,
            field: "payer_beneficial_owner",
        })?;
    let owner = if acts { None } else { owner };
    if declaration.beneficial_owner_name != owner {
        declaration.beneficial_owner_note = None;
    }
    declaration.acts_on_own_account = acts;
    declaration.own_account_answered = true;
    declaration.beneficial_owner_name = owner;
    store_declaration(conn, lead_id, &declaration, Some(actor), false).await?;
    Ok(Some(declaration))
}

pub(crate) async fn save_from_portal(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
    access_kind: &str,
    input: &PortalPayerInput,
    today: NaiveDate,
) -> Result<Option<Declaration>, PortalPayerError> {
    let previous = load_declaration(conn, lead_id).await?;
    let now = crate::routes::lead_portal_intake::portal_update_time(conn).await?;
    let mut declaration =
        declaration_from_portal(previous.as_ref(), input, today, now).map_err(|code| {
            PortalPayerError::Invalid {
                code,
                field: portal_field_of(code),
            }
        })?;
    let representation = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default()
        .representation;
    let given_birth_date = declaration.date_of_birth;
    fit_to_representation(&mut declaration, &representation, previous.as_ref()).map_err(
        |code| PortalPayerError::Invalid {
            code,
            field: portal_field_of(code),
        },
    )?;
    fill_paying_parent_birth_date(
        conn,
        lead_id,
        &representation,
        &declaration,
        given_birth_date,
        actor,
    )
    .await?;
    if previous.as_ref() == Some(&declaration) {
        return Ok(None);
    }
    let consent_changed = declaration.contact_consent_at
        != previous
            .as_ref()
            .and_then(|previous| previous.contact_consent_at);
    let consent_recorded =
        if consent_changed && declaration.contact_consent_at.is_some() && access_kind == "staff" {
            Some(staff_contact_consent_record(input)?)
        } else {
            None
        };
    let identity_changed = previous
        .as_ref()
        .is_none_or(|previous| !previous.same_identity(&declaration));
    store_declaration(conn, lead_id, &declaration, Some(actor), identity_changed).await?;
    record_payer_person_change(&mut *conn, lead_id, previous.as_ref(), &declaration).await?;
    if consent_changed {
        let (how, note) = consent_recorded.unzip();
        sqlx::query(
            r#"UPDATE lead_payer_declarations
               SET contact_consent_recorded_how = $2, contact_consent_recorded_note = $3
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .bind(how)
        .bind(note.flatten())
        .execute(&mut *conn)
        .await?;
    }
    crate::routes::lead_payer_link::payer_changed_in_tx(
        conn,
        lead_id,
        previous.as_ref(),
        &mut declaration,
        Some(actor),
    )
    .await?;
    let changed_fields = changed_json_fields(
        &previous
            .as_ref()
            .map(Declaration::to_json)
            .unwrap_or(Value::Null),
        &declaration.to_json(),
    );
    let mut event = audit::domain_event(
        "lead_portal_update_payer_declaration",
        Some(actor),
        "lead",
        Some(lead_id),
        Value::Null,
    );
    event.context = json!({
        "changed_fields": changed_fields,
        "lead_id": lead_id,
        "payer_kind": declaration.payer_kind,
        "identity_changed": identity_changed,
        "access_kind": access_kind,
        "missing": declaration.missing().iter().map(|reason| reason.code()).collect::<Vec<_>>(),
    });
    audit::write_in_transaction(conn, &event).await?;
    sync_order_payers(conn, lead_id, &declaration, Some(actor)).await?;
    Ok(Some(declaration))
}

pub(crate) async fn adopt_payer_identity(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
    actor: Option<Uuid>,
    link_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let previous = load_declaration(conn, lead_id).await?;
    let mut declaration = declaration.clone();
    if link_id.is_some() && declaration.is_third_party() {
        declaration.identity_adopted_at =
            Some(crate::routes::lead_portal_intake::portal_update_time(conn).await?);
        declaration.identity_adopted_key = Some(declaration.payer_key());
    } else {
        declaration.carry_identity_adoption(previous.as_ref());
    }
    let declaration = &declaration;
    if previous.as_ref() == Some(declaration) {
        return Ok(());
    }
    let identity_changed = previous
        .as_ref()
        .is_none_or(|previous| !previous.same_identity(declaration));
    store_declaration(conn, lead_id, declaration, actor, identity_changed).await?;
    record_payer_person_change(&mut *conn, lead_id, previous.as_ref(), declaration).await?;
    let changed_fields = changed_json_fields(
        &previous
            .as_ref()
            .map(Declaration::to_json)
            .unwrap_or(Value::Null),
        &declaration.to_json(),
    );
    let mut event = audit::domain_event(
        "payer_link_adopt_payer_declaration",
        actor,
        "lead",
        Some(lead_id),
        Value::Null,
    );
    event.context = json!({
        "changed_fields": changed_fields,
        "lead_id": lead_id,
        "link_id": link_id,
        "payer_kind": declaration.payer_kind,
        "identity_changed": identity_changed,
    });
    audit::write_in_transaction(conn, &event).await?;
    sync_order_payers(conn, lead_id, declaration, actor).await
}

pub(crate) fn apply_payment_route_patch(
    current: &Declaration,
    patch: &PortalBillingPatch,
) -> Result<(Declaration, Vec<&'static str>), PortalBillingError> {
    let next = apply_billing_patch(current, patch)?;
    let changed = changed_billing_fields(current, &next);
    Ok((next, changed))
}

pub(crate) async fn store_payment_route(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
) -> Result<(), sqlx::Error> {
    store_declaration(conn, lead_id, declaration, None, false).await?;
    set_payment_route_entered_by(conn, lead_id, ROUTE_ENTERED_BY_PAYER).await
}

pub(crate) async fn store_payment_route_by_staff(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    store_declaration(conn, lead_id, declaration, Some(actor), false).await?;
    set_payment_route_entered_by(conn, lead_id, ROUTE_ENTERED_BY_STAFF).await?;
    sqlx::query("UPDATE lead_payer_statements SET payment_route_marker = NULL WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut *conn)
        .await
        .map(|_| ())
}

pub(super) const ROUTE_ENTERED_BY_PAYER: &str = "payer";

pub(super) const ROUTE_ENTERED_BY_STAFF: &str = "staff";

pub(super) async fn set_payment_route_entered_by(
    conn: &mut PgConnection,
    lead_id: Uuid,
    entered_by: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payment_route_entered_by = CASE
               WHEN payment_method IS NULL AND payment_method_details IS NULL
                    AND account_country IS NULL AND account_holder IS NULL
                    AND bank_name IS NULL AND via_third_party IS NULL
                    AND via_third_party_details IS NULL
               THEN NULL ELSE $2 END
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(entered_by)
    .execute(conn)
    .await
    .map(|_| ())
}

pub(super) async fn payment_route_entered_by(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT payment_route_entered_by FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_optional(conn)
    .await
    .map(Option::flatten)
}

pub(crate) fn payment_route_source(
    declaration: &Declaration,
    entered_by: Option<&str>,
) -> Option<&'static str> {
    if !declaration.has_payment_route() {
        return None;
    }
    Some(match entered_by {
        Some(ROUTE_ENTERED_BY_STAFF) => ROUTE_ENTERED_BY_STAFF,
        Some(ROUTE_ENTERED_BY_PAYER) => ROUTE_ENTERED_BY_PAYER,
        _ if declaration.is_third_party() => ROUTE_ENTERED_BY_PAYER,
        _ => "lead",
    })
}

pub(super) async fn sync_order_payers(
    tx: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let orders = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT o.id, {} FROM orders o WHERE o.source_lead_id = $1 FOR UPDATE",
        payer_columns("o", "")
    )))
    .bind(lead_id)
    .fetch_all(&mut *tx)
    .await?;
    if orders.is_empty() {
        return Ok(());
    }
    let representation = if declaration.is_representative() || declaration.is_third_party() {
        lead_representatives::load(&mut *tx, lead_id)
            .await?
            .unwrap_or_default()
            .representation
    } else {
        lead_representatives::Representation::default()
    };
    let parent_pays =
        lead_representatives::payer_same_person(&representation, Some(declaration)).is_some();
    let legal_form = payer_legal_form(&mut *tx, lead_id).await?;
    for order in orders {
        let order_id: Uuid = order.try_get("id")?;
        let previous = PayerRecord::from_row(&order, "");
        let next = if parent_pays {
            match declaration.representative_payer_record(&representation, previous.notes.clone()) {
                Some(next) => next,
                None => continue,
            }
        } else if declaration.is_third_party() {
            match declaration.order_payer_record(previous.notes.clone(), legal_form.as_deref()) {
                Some(next) => next,
                None => continue,
            }
        } else if previous.payer_role.as_deref() == Some(PAYER_ROLE_COST_BEARER) {
            PayerRecord::default()
        } else {
            continue;
        };
        if next.same_apart_from_organisation_box(&previous) {
            continue;
        }
        write_order_payer(
            tx,
            order_id,
            &previous,
            &next,
            actor,
            json!({ "source": "lead_payer_declaration", "lead_id": lead_id }),
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn write_order_payer(
    tx: &mut PgConnection,
    order_id: Uuid,
    previous: &PayerRecord,
    next: &PayerRecord,
    actor: Option<Uuid>,
    context: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE orders SET
            payer_patient_id = $2,
            payer_patient_relation_id = $3,
            payer_contact_name = $4,
            payer_contact_email = $5,
            payer_contact_phone = $6,
            payer_contact_relationship = $7,
            payer_notes = $8,
            payer_address_supplement = $16,
            payer_address_street = $9,
            payer_address_zip = $10,
            payer_address_city = $11,
            payer_address_country = $12,
            payer_role = $13,
            payer_updated_by = $14,
            payer_updated_at = now(),
            updated_at = now(),
            payer_contact_is_organisation = $15
         WHERE id = $1",
    )
    .bind(order_id)
    .bind(next.payer_patient_id)
    .bind(next.payer_patient_relation_id)
    .bind(&next.contact_name)
    .bind(&next.contact_email)
    .bind(&next.contact_phone)
    .bind(&next.contact_relationship)
    .bind(&next.notes)
    .bind(&next.address_street)
    .bind(&next.address_zip)
    .bind(&next.address_city)
    .bind(&next.address_country)
    .bind(&next.payer_role)
    .bind(actor)
    .bind(next.contact_is_organisation)
    .bind(&next.address_supplement)
    .execute(&mut *tx)
    .await?;
    let mut context = context;
    let changed_fields = changed_json_fields(&previous.to_audit_json(), &next.to_audit_json());
    context["changed_fields"] = json!(changed_fields);
    let event = audit::domain_event("set_order_payer", actor, "order", Some(order_id), context);
    audit::write_in_transaction(&mut *tx, &event).await?;
    if changed_fields
        .iter()
        .any(|field| field != "payer_contact_relationship")
    {
        reset_order_signature_for_payer(tx, order_id, actor).await?;
    }
    Ok(())
}

pub(super) async fn reset_order_signature_for_payer(
    tx: &mut PgConnection,
    order_id: Uuid,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let reset: Option<(bool, bool)> = sqlx::query_as(
        r#"WITH previous AS (
               SELECT id, signed_patient, signed_agency FROM orders
               WHERE id = $1 AND (signed_patient OR signed_agency)
           )
           UPDATE orders
           SET signed_patient = false, signed_agency = false,
               signed_patient_at = NULL, signed_agency_at = NULL, signed_at = NULL,
               updated_at = now()
           FROM previous
           WHERE orders.id = previous.id
           RETURNING previous.signed_patient, previous.signed_agency"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((signed_patient, signed_agency)) = reset else {
        return Ok(());
    };
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "reset_order_client_signature",
            actor,
            "order",
            Some(order_id),
            json!({
                "source": "order_payer",
                "reason": "payer_changed",
                "previous_signed_patient": signed_patient,
                "previous_signed_agency": signed_agency,
            }),
        ),
    )
    .await
}

pub(crate) async fn outdate_framework_for_contracting_parents(
    tx: &mut PgConnection,
    lead_id: Uuid,
    before: &[Uuid],
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let now = crate::routes::documents::contracting_parents_of_lead(&mut *tx, lead_id).await?;
    if before == now.as_slice() {
        return Ok(());
    }
    let contracts: Vec<(Uuid, String)> = sqlx::query_as(
        r#"WITH previous AS (
               SELECT id, status FROM framework_contracts
               WHERE lead_id = $1 AND status <> 'terminated'
               FOR UPDATE
           )
           UPDATE framework_contracts contract
           SET party_changed_at = clock_timestamp(),
               status = CASE WHEN previous.status IN ('signed', 'sent')
                             THEN 'draft' ELSE previous.status END,
               signed_at = NULL
           FROM previous
           WHERE contract.id = previous.id
           RETURNING contract.id, previous.status"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *tx)
    .await?;
    for (contract_id, previous_status) in contracts {
        audit::write_in_transaction(
            &mut *tx,
            &audit::domain_event(
                "update_framework_contract_status",
                actor,
                "framework_contract",
                Some(contract_id),
                json!({
                    "status": "draft",
                    "previous_status": previous_status,
                    "source": "lead_payer_declaration",
                    "reason": "contracting_parent_changed",
                    "lead_id": lead_id,
                }),
            ),
        )
        .await?;
    }
    let orders: Vec<Uuid> = sqlx::query_scalar(
        r#"WITH changed AS (SELECT clock_timestamp() AS at)
           UPDATE orders
           SET contracting_party_changed_at = changed.at,
               payer_terms_changed_at = changed.at
           FROM changed
           WHERE source_lead_id = $1 AND status <> 'cancelled'
           RETURNING id"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *tx)
    .await?;
    for order_id in orders {
        reset_order_signature_for_payer(tx, order_id, actor).await?;
    }
    Ok(())
}

pub(crate) async fn sync_lead_order_payers(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    let state = load_payer_state(&mut tx, lead_id).await?;
    if let Some(declaration) = state.declaration {
        sync_order_payers(&mut tx, lead_id, &declaration, Some(actor)).await?;
    }
    tx.commit().await
}

pub(crate) async fn preset_order_payer_from_patient(
    tx: &mut PgConnection,
    order_id: Uuid,
    patient_id: Uuid,
    actor: Uuid,
) -> Result<bool, sqlx::Error> {
    let Some(order) = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM orders o WHERE o.id = $1 FOR UPDATE",
        payer_columns("o", "")
    )))
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let previous = PayerRecord::from_row(&order, "");
    if previous.is_set() {
        return Ok(false);
    }
    let has_default_payer: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM patient_relations WHERE patient_id = $1 AND is_default_payer)",
    )
    .bind(patient_id)
    .fetch_one(&mut *tx)
    .await?;
    if has_default_payer {
        return Ok(false);
    }
    let Some(declared) = patient_declaration(&mut *tx, patient_id).await? else {
        return Ok(false);
    };
    let legal_form = payer_legal_form(&mut *tx, declared.lead_id).await?;
    let Some(next) = declared
        .declaration
        .order_payer_record(previous.notes.clone(), legal_form.as_deref())
    else {
        return Ok(false);
    };
    write_order_payer(
        tx,
        order_id,
        &previous,
        &next,
        Some(actor),
        json!({
            "source": "patient_payer_declaration",
            "lead_id": declared.lead_id,
            "patient_id": patient_id,
        }),
    )
    .await?;
    Ok(true)
}

pub(crate) async fn preset_patient_order_payer(
    db: &gmed_db::DbPool,
    order_id: Uuid,
    patient_id: Uuid,
    actor: Uuid,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let written = preset_order_payer_from_patient(&mut tx, order_id, patient_id, actor).await?;
    tx.commit().await?;
    Ok(written)
}
