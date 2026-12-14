use super::*;

pub fn other_representative_payer_sql(invoice: &str, viewer: &str) -> String {
    let own = format!(
        r#"(own_relation.source_contact_id IN (
                SELECT access.trusted_contact_id
                FROM lead_portal_access access
                JOIN leads access_lead ON access_lead.id = access.lead_id
                WHERE access.user_id = {viewer}::uuid AND access.kind = 'guardian'
                  AND access.trusted_contact_id IS NOT NULL
                  AND access_lead.converted_patient_id = own_relation.patient_id)
            OR own_relation.related_patient_id IN (
                SELECT own_record.patient_id FROM patient_assignments own_record
                WHERE own_record.user_id = {viewer}::uuid AND own_record.revoked_at IS NULL
                  AND own_record.source = 'manual')
            OR (NULLIF(btrim(own_relation.email), '') IS NOT NULL
                AND lower(btrim(own_relation.email)) = (
                    SELECT lower(btrim(viewer_user.email)) FROM users viewer_user
                    WHERE viewer_user.id = {viewer}::uuid)))"#
    );
    format!(
        r#"({viewer}::uuid IS NOT NULL
            AND EXISTS (
                SELECT 1 FROM patient_assignments viewer_access
                WHERE viewer_access.user_id = {viewer}::uuid
                  AND viewer_access.patient_id = {invoice}.patient_id
                  AND viewer_access.source = 'lead_guardian'
                  AND viewer_access.revoked_at IS NULL)
            AND EXISTS (
                SELECT 1 FROM patient_relations own_relation
                WHERE own_relation.patient_id = {invoice}.patient_id AND {own})
            AND (
                ({invoice}.payer_patient_relation_id IS NOT NULL
                 AND NOT EXISTS (
                     SELECT 1 FROM patient_relations own_relation
                     WHERE own_relation.id = {invoice}.payer_patient_relation_id AND {own}))
                OR ({invoice}.payer_patient_relation_id IS NULL
                    AND {invoice}.payer_role = 'contracting_party'
                    AND {invoice}.payer_patient_id IS NOT NULL
                    AND NOT EXISTS (
                        SELECT 1 FROM patient_relations own_relation
                        WHERE own_relation.patient_id = {invoice}.patient_id
                          AND own_relation.related_patient_id = {invoice}.payer_patient_id
                          AND {own})
                    AND NOT EXISTS (
                        SELECT 1 FROM patient_assignments own_record
                        WHERE own_record.user_id = {viewer}::uuid
                          AND own_record.patient_id = {invoice}.payer_patient_id
                          AND own_record.revoked_at IS NULL
                          AND own_record.source = 'manual'))
                OR ({invoice}.payer_patient_relation_id IS NULL
                    AND {invoice}.payer_role = 'contracting_party'
                    AND {invoice}.payer_patient_id IS NULL
                    AND NULLIF(btrim({invoice}.payer_contact_name), '') IS NOT NULL
                    AND NOT EXISTS (
                        SELECT 1 FROM patient_relations own_relation
                        WHERE own_relation.patient_id = {invoice}.patient_id
                          AND {own}
                          AND (
                              (NULLIF(btrim({invoice}.payer_contact_email), '') IS NOT NULL
                               AND (
                                   (NULLIF(btrim(own_relation.email), '') IS NOT NULL
                                    AND lower(btrim(own_relation.email))
                                      = lower(btrim({invoice}.payer_contact_email)))
                                   OR lower(btrim({invoice}.payer_contact_email)) = (
                                       SELECT lower(btrim(viewer_user.email))
                                       FROM users viewer_user
                                       WHERE viewer_user.id = {viewer}::uuid)))
                              OR (NULLIF(btrim(own_relation.related_name), '') IS NOT NULL
                                  AND lower(regexp_replace(btrim(own_relation.related_name), '\s+', ' ', 'g'))
                                    = lower(regexp_replace(btrim({invoice}.payer_contact_name), '\s+', ' ', 'g'))))))
            ))"#
    )
}

pub const PAYER_ROLE_CONTRACTING_PARTY: &str = "contracting_party";
pub const PAYER_ROLE_COST_BEARER: &str = "cost_bearer";
pub const PAYER_ROLE_INVOICE_ADDRESS: &str = "invoice_address";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PayerRecord {
    pub payer_patient_id: Option<Uuid>,
    pub payer_patient_relation_id: Option<Uuid>,
    pub contact_name: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
    pub contact_relationship: Option<String>,
    pub notes: Option<String>,
    pub address_supplement: Option<String>,
    pub address_street: Option<String>,
    pub address_zip: Option<String>,
    pub address_city: Option<String>,
    pub address_country: Option<String>,
    pub payer_role: Option<String>,
    pub contact_is_organisation: Option<bool>,
}

pub fn payer_columns(alias: &str, prefix: &str) -> String {
    [
        "payer_patient_id",
        "payer_patient_relation_id",
        "payer_contact_name",
        "payer_contact_email",
        "payer_contact_phone",
        "payer_contact_relationship",
        "payer_notes",
        "payer_address_supplement",
        "payer_address_street",
        "payer_address_zip",
        "payer_address_city",
        "payer_address_country",
        "payer_role",
        "payer_contact_is_organisation",
    ]
    .iter()
    .map(|column| format!("{alias}.{column} AS {prefix}{column}"))
    .collect::<Vec<_>>()
    .join(", ")
}

impl PayerRecord {
    pub fn is_set(&self) -> bool {
        self.payer_patient_id.is_some()
            || self.payer_patient_relation_id.is_some()
            || self.contact_name.is_some()
    }

    pub(super) fn has_own_address(&self) -> bool {
        self.address_supplement.is_some()
            || self.address_street.is_some()
            || self.address_zip.is_some()
            || self.address_city.is_some()
            || self.address_country.is_some()
    }

    pub fn from_row(row: &PgRow, prefix: &str) -> Self {
        let uuid = |column: &str| {
            row.try_get::<Option<Uuid>, _>(format!("{prefix}{column}").as_str())
                .unwrap_or_default()
        };
        let text = |column: &str| {
            normalize_optional(
                row.try_get::<Option<String>, _>(format!("{prefix}{column}").as_str())
                    .unwrap_or_default()
                    .as_deref(),
            )
        };
        Self {
            payer_patient_id: uuid("payer_patient_id"),
            payer_patient_relation_id: uuid("payer_patient_relation_id"),
            contact_name: text("payer_contact_name"),
            contact_email: text("payer_contact_email"),
            contact_phone: text("payer_contact_phone"),
            contact_relationship: text("payer_contact_relationship"),
            notes: text("payer_notes"),
            address_supplement: text("payer_address_supplement"),
            address_street: text("payer_address_street"),
            address_zip: text("payer_address_zip"),
            address_city: text("payer_address_city"),
            address_country: text("payer_address_country"),
            payer_role: text("payer_role"),
            contact_is_organisation: row
                .try_get::<Option<bool>, _>(
                    format!("{prefix}payer_contact_is_organisation").as_str(),
                )
                .unwrap_or_default(),
        }
    }

    pub fn to_audit_json(&self) -> Value {
        json!({
            "payer_patient_id": self.payer_patient_id,
            "payer_patient_relation_id": self.payer_patient_relation_id,
            "payer_contact_name": self.contact_name,
            "payer_contact_email": self.contact_email,
            "payer_contact_phone": self.contact_phone,
            "payer_contact_relationship": self.contact_relationship,
            "payer_address_supplement": self.address_supplement,
            "payer_address_street": self.address_street,
            "payer_address_zip": self.address_zip,
            "payer_address_city": self.address_city,
            "payer_address_country": self.address_country,
            "payer_role": self.payer_role,
            "payer_contact_is_organisation": self.contact_is_organisation,
        })
    }

    pub fn same_apart_from_organisation_box(&self, other: &Self) -> bool {
        Self {
            contact_is_organisation: other.contact_is_organisation,
            ..self.clone()
        } == *other
    }

    pub fn contact_is_organisation_shown(&self) -> Option<bool> {
        contact_organisation_shown(self.contact_name.clone(), self.contact_is_organisation)
    }

    pub fn contact_is_organisation_shown_with(
        &self,
        is_org: impl FnOnce(&str) -> bool,
    ) -> Option<bool> {
        contact_organisation_shown_with(
            self.contact_name.clone(),
            self.contact_is_organisation,
            is_org,
        )
    }

    pub fn keep_organisation_answer_of(&mut self, previous: &Self) {
        if self.contact_is_organisation.is_none()
            && self.contact_name.is_some()
            && self.contact_name == previous.contact_name
        {
            self.contact_is_organisation = previous.contact_is_organisation;
        }
    }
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

fn default_contact_name_is_organisation(name: &str) -> bool {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.len() <= 1 {
        return true;
    }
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

pub fn contact_organisation_shown_with(
    contact_name: Option<String>,
    answer: Option<bool>,
    is_org: impl FnOnce(&str) -> bool,
) -> Option<bool> {
    let name = contact_name.filter(|name| !name.trim().is_empty())?;
    Some(answer.unwrap_or_else(|| is_org(&name)))
}

pub fn contact_organisation_shown(
    contact_name: Option<String>,
    answer: Option<bool>,
) -> Option<bool> {
    contact_organisation_shown_with(contact_name, answer, default_contact_name_is_organisation)
}

pub fn is_plausible_email(value: &str) -> bool {
    gmed_doc_engine::email_address::is_valid_email(value)
}

#[derive(Deserialize, Default)]
pub struct PayerInput {
    pub payer_patient_id: Option<Uuid>,
    pub payer_patient_relation_id: Option<Uuid>,
    pub payer_contact_name: Option<String>,
    pub payer_contact_email: Option<String>,
    pub payer_contact_phone: Option<String>,
    pub payer_contact_relationship: Option<String>,
    pub payer_notes: Option<String>,
    pub payer_address_supplement: Option<String>,
    pub payer_address_street: Option<String>,
    pub payer_address_zip: Option<String>,
    pub payer_address_city: Option<String>,
    pub payer_address_country: Option<String>,
    pub payer_role: Option<String>,
    pub payer_contact_is_organisation: Option<bool>,
    pub payer_patient_pid: Option<String>,
    pub recipient_provider_id: Option<Uuid>,
    pub recipient_provider_doctor_id: Option<Uuid>,
    pub recipient_entity_type: Option<String>,
    pub recipient_entity_id: Option<Uuid>,
    pub payer_vat_id: Option<String>,
    pub payer_tax_number: Option<String>,
    pub payer_buyer_reference: Option<String>,
}

impl PayerInput {
    pub async fn resolve_patient_pid(
        &mut self,
        db: &sqlx::PgPool,
    ) -> Result<(), Option<sqlx::Error>> {
        let Some(pid) = normalize_optional(self.payer_patient_pid.as_deref()) else {
            return Ok(());
        };
        if self.payer_patient_id.is_some() {
            return Ok(());
        }
        match sqlx::query_scalar::<_, Uuid>("SELECT id FROM patients WHERE patient_id = $1")
            .bind(&pid)
            .fetch_optional(db)
            .await
        {
            Ok(Some(id)) => {
                self.payer_patient_id = Some(id);
                Ok(())
            }
            Ok(None) => Err(None),
            Err(error) => Err(Some(error)),
        }
    }
}

pub fn payer_pid_error(error: Option<sqlx::Error>) -> axum::response::Response {
    match error {
        None => coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "payer_patient_not_found",
            "Payer patient not found",
            json!({}),
        ),
        Some(error) => {
            tracing::error!(%error, "resolve payer patient number");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update payer")
        }
    }
}

pub fn payer_from_input(
    input: &PayerInput,
    patient_id: Option<Uuid>,
) -> Result<PayerRecord, (&'static str, &'static str)> {
    let text = |value: &Option<String>| normalize_optional(value.as_deref());
    let contact_name = text(&input.payer_contact_name);
    let mut record = PayerRecord {
        payer_patient_id: input.payer_patient_id,
        payer_patient_relation_id: input.payer_patient_relation_id,
        contact_is_organisation: input
            .payer_contact_is_organisation
            .filter(|_| contact_name.is_some()),
        contact_name,
        contact_email: text(&input.payer_contact_email),
        contact_phone: text(&input.payer_contact_phone),
        contact_relationship: text(&input.payer_contact_relationship),
        notes: text(&input.payer_notes),
        address_supplement: text(&input.payer_address_supplement),
        address_street: text(&input.payer_address_street),
        address_zip: text(&input.payer_address_zip),
        address_city: text(&input.payer_address_city),
        address_country: text(&input.payer_address_country),
        payer_role: text(&input.payer_role),
    };
    if record.payer_patient_id.is_some() && record.payer_patient_relation_id.is_some() {
        return Err((
            "payer_single_record",
            "A payer is either a relative or a patient record, not both",
        ));
    }
    if record.payer_patient_id.is_some() && record.payer_patient_id == patient_id {
        return Err((
            "payer_is_patient",
            "The patient cannot be their own payer; clear the payer instead",
        ));
    }
    if record
        .contact_email
        .as_deref()
        .is_some_and(|email| !is_plausible_email(email))
    {
        return Err(("payer_email_invalid", "Invalid payer e-mail address"));
    }
    let too_long = [
        &record.contact_name,
        &record.contact_relationship,
        &record.contact_phone,
        &record.address_supplement,
        &record.address_street,
        &record.address_zip,
        &record.address_city,
        &record.address_country,
    ]
    .into_iter()
    .flatten()
    .any(|value| value.chars().count() > 200);
    if too_long
        || record
            .notes
            .as_ref()
            .is_some_and(|v| v.chars().count() > 2000)
    {
        return Err(("payer_field_too_long", "Payer field is too long"));
    }
    match record.payer_role.as_deref() {
        None
        | Some(
            PAYER_ROLE_CONTRACTING_PARTY | PAYER_ROLE_COST_BEARER | PAYER_ROLE_INVOICE_ADDRESS,
        ) => {}
        Some(_) => return Err(("payer_role_invalid", "Invalid payer role")),
    }
    if !record.is_set() {
        record = PayerRecord::default();
    }
    Ok(record)
}

pub async fn validate_payer_links(
    conn: &mut PgConnection,
    record: &PayerRecord,
    patient_id: Uuid,
) -> Result<Option<(&'static str, &'static str)>, sqlx::Error> {
    if let Some(relation_id) = record.payer_patient_relation_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM patient_relations WHERE id = $1 AND patient_id = $2)",
        )
        .bind(relation_id)
        .bind(patient_id)
        .fetch_one(&mut *conn)
        .await?;
        if !belongs {
            return Ok(Some((
                "payer_relation_mismatch",
                "Payer relation does not belong to the patient",
            )));
        }
    }
    if let Some(payer_patient_id) = record.payer_patient_id {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
                .bind(payer_patient_id)
                .fetch_one(&mut *conn)
                .await?;
        if !exists {
            return Ok(Some(("payer_patient_not_found", "Payer patient not found")));
        }
    }
    Ok(None)
}

pub async fn adapt_payer_to_patient(
    conn: &mut PgConnection,
    mut record: PayerRecord,
    patient_id: Uuid,
) -> Result<PayerRecord, sqlx::Error> {
    if let Some(relation_id) = record.payer_patient_relation_id {
        let relation = sqlx::query(
            r#"SELECT patient_id, related_patient_id, related_name, relation_type, email, phone,
                      address_supplement, address_street, address_zip, address_city, address_country,
                      is_organisation
               FROM patient_relations WHERE id = $1"#,
        )
        .bind(relation_id)
        .fetch_optional(&mut *conn)
        .await?;
        match relation {
            Some(row) if row.try_get::<Uuid, _>("patient_id")? == patient_id => {}
            Some(row) => {
                record.payer_patient_relation_id = None;
                let text = |column: &str| {
                    normalize_optional(
                        row.try_get::<Option<String>, _>(column)
                            .unwrap_or_default()
                            .as_deref(),
                    )
                };
                if !record.has_own_address() {
                    record.address_supplement = text("address_supplement");
                    record.address_street = text("address_street");
                    record.address_zip = text("address_zip");
                    record.address_city = text("address_city");
                    record.address_country = text("address_country");
                }
                record.contact_email = record.contact_email.or_else(|| text("email"));
                match row.try_get::<Option<Uuid>, _>("related_patient_id")? {
                    Some(person) if person != patient_id => record.payer_patient_id = Some(person),
                    Some(_) => return Ok(PayerRecord::default()),
                    None => {
                        if record.contact_name.is_none() {
                            record.contact_is_organisation = row
                                .try_get::<Option<bool>, _>("is_organisation")
                                .unwrap_or_default();
                        }
                        record.contact_name = record.contact_name.or_else(|| text("related_name"));
                        record.contact_phone = record.contact_phone.or_else(|| text("phone"));
                        record.contact_relationship = record
                            .contact_relationship
                            .or_else(|| text("relation_type"));
                    }
                }
            }
            None => record.payer_patient_relation_id = None,
        }
    }
    if record.payer_patient_id == Some(patient_id) {
        record.payer_patient_id = None;
    }
    if !record.is_set() {
        return Ok(PayerRecord::default());
    }
    Ok(record)
}
