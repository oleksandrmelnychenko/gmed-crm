use super::*;

pub(crate) async fn fill_section_seven(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &mut Declaration,
) -> Result<(), sqlx::Error> {
    let section = match load_for_lead(conn, lead_id).await? {
        Some(recipient) => recipient.section_seven(declaration),
        None => SectionSeven::default(),
    };
    section.write_to(declaration);
    Ok(())
}

fn text_value(value: &Value, field: &'static str) -> Result<String, FieldError> {
    match value {
        Value::Null => Ok(String::new()),
        Value::String(text) => Ok(text.clone()),
        _ => Err(field_error(field, "A text is expected")),
    }
}

fn choice(
    value: &Value,
    field: &'static str,
    allowed: &[&str],
) -> Result<Option<String>, FieldError> {
    let text = text_value(value, field)?;
    let text = text.trim();
    if text.is_empty() {
        Ok(None)
    } else if allowed.contains(&text) {
        Ok(Some(text.to_string()))
    } else {
        Err(field_error(field, "Not one of the allowed values"))
    }
}

pub(crate) fn apply(
    current: &Recipient,
    body: &Map<String, Value>,
) -> Result<Recipient, FieldError> {
    let mut next = current.clone();
    next.from_section_seven = false;
    for (key, value) in body {
        match key.as_str() {
            "invoice_recipient" => {
                next.recipient = choice(
                    value,
                    "invoice_recipient",
                    &[RECIPIENT_SELF, RECIPIENT_THIRD_PARTY],
                )?;
            }
            "invoice_recipient_is_payer" => {
                next.is_payer = match value {
                    Value::Null => None,
                    Value::Bool(answer) => Some(*answer),
                    _ => {
                        return Err(field_error(
                            "invoice_recipient_is_payer",
                            "true, false or null is expected",
                        ));
                    }
                };
            }
            "recipient_representative_id" => {
                let text = text_value(value, "recipient_representative_id")?;
                next.representative_contact_id = if text.trim().is_empty() {
                    None
                } else {
                    Some(Uuid::parse_str(text.trim()).map_err(|_| {
                        field_error(
                            "recipient_representative_id",
                            "A representative id is expected",
                        )
                    })?)
                };
            }
            "recipient_type" => {
                next.recipient_type = choice(
                    value,
                    "recipient_type",
                    &[RECIPIENT_TYPE_PERSON, RECIPIENT_TYPE_ORGANISATION],
                )?;
            }
            "recipient_first_name" => {
                next.first_name = clean_name(
                    &text_value(value, "recipient_first_name")?,
                    "recipient_first_name",
                )?;
            }
            "recipient_last_name" => {
                next.last_name = clean_name(
                    &text_value(value, "recipient_last_name")?,
                    "recipient_last_name",
                )?;
            }
            "recipient_organisation_name" => {
                next.organisation_name = clean_text(
                    &text_value(value, "recipient_organisation_name")?,
                    "recipient_organisation_name",
                    200,
                )?;
            }
            "recipient_legal_form" => {
                next.legal_form = clean_text(
                    &text_value(value, "recipient_legal_form")?,
                    "recipient_legal_form",
                    100,
                )?;
            }
            "recipient_contact_name" => {
                next.contact_name = clean_text(
                    &text_value(value, "recipient_contact_name")?,
                    "recipient_contact_name",
                    200,
                )?;
            }
            "recipient_address_supplement" => {
                next.address_supplement = clean_text(
                    &text_value(value, "recipient_address_supplement")?,
                    "recipient_address_supplement",
                    200,
                )?;
            }
            "recipient_street" => {
                next.street = clean_text(
                    &text_value(value, "recipient_street")?,
                    "recipient_street",
                    200,
                )?;
            }
            "recipient_zip" => {
                next.zip = clean_text(&text_value(value, "recipient_zip")?, "recipient_zip", 20)?;
            }
            "recipient_city" => {
                next.city = clean_city(&text_value(value, "recipient_city")?, "recipient_city")?;
            }
            "recipient_country" => {
                let text = text_value(value, "recipient_country")?;
                next.country = normalize_country_code(Some(text.as_str()))
                    .map_err(|_| field_error("recipient_country", "Use an ISO country code"))?;
            }
            "recipient_email" => {
                let email = clean_text(
                    &text_value(value, "recipient_email")?,
                    "recipient_email",
                    254,
                )?;
                if let Some(email) = email.as_deref() {
                    if !crate::email_address::has_valid_format(email) {
                        return Err(field_error("recipient_email", "Invalid e-mail address"));
                    }
                    if crate::email_address::no_mail_domain_of_change(
                        current.email.as_deref(),
                        email,
                    )
                    .is_some()
                    {
                        return Err(FieldError {
                            code: crate::email_address::EMAIL_DOMAIN_NO_MAIL,
                            field: "recipient_email",
                            message: "The domain of this e-mail address accepts no mail",
                        });
                    }
                }
                next.email = email;
            }
            "recipient_phone" => {
                next.phone =
                    clean_phone(&text_value(value, "recipient_phone")?, "recipient_phone")?;
            }
            "recipient_relationship_kind" => {
                next.relationship_kind =
                    choice(value, "recipient_relationship_kind", RELATIONSHIP_KINDS)?;
            }
            "recipient_relationship" => {
                next.relationship = clean_text(
                    &text_value(value, "recipient_relationship")?,
                    "recipient_relationship",
                    200,
                )?;
            }
            "recipient_payment_reason" => {
                next.payment_reason = clean_long_text(
                    &text_value(value, "recipient_payment_reason")?,
                    "recipient_payment_reason",
                    2000,
                )?;
            }
            _ => return Err(field_error("body", "Unknown field")),
        }
    }
    if (next.recipient != current.recipient
        || next.representative_contact_id != current.representative_contact_id)
        && !body.contains_key("recipient_email")
    {
        next.email = None;
    }
    if next.recipient.is_none() {
        next.is_payer = None;
    } else if next.is_payer.is_none() {
        next.is_payer = Some(true);
    }
    if !next.is_third_party() {
        let email = next.email.take();
        next = Recipient {
            representative_contact_id: next.representative_contact_id,
            recipient: next.recipient,
            is_payer: next.is_payer,
            email,
            ..Recipient::default()
        };
    }
    if next.recipient.as_deref() != Some(RECIPIENT_SELF) {
        next.representative_contact_id = None;
    }
    match next.recipient_type.as_deref() {
        Some(RECIPIENT_TYPE_ORGANISATION) => {
            next.first_name = None;
            next.last_name = None;
            next.relationship_kind = None;
            next.relationship = None;
        }
        Some(_) => {
            next.organisation_name = None;
            next.legal_form = None;
            next.contact_name = None;
            next.payment_reason = None;
        }
        None => {}
    }
    if next.relationship_kind.as_deref() != Some(RELATIONSHIP_KIND_OTHER) {
        next.relationship = None;
    }
    if next.is_payer == Some(true) {
        next.payment_reason = None;
    }
    if !next.is_third_party() || next.recipient_type.is_some() {
        next.legacy_name = None;
    }
    Ok(next)
}

pub(crate) fn changed_keys(before: &Recipient, after: &Recipient) -> Vec<&'static str> {
    let (left, right) = (before.portal_json(), after.portal_json());
    let mut changed = Vec::new();
    if left["invoice_recipient"] != right["invoice_recipient"] {
        changed.push("invoice_recipient");
    }
    if left["invoice_recipient_is_payer"] != right["invoice_recipient_is_payer"] {
        changed.push("invoice_recipient_is_payer");
    }
    for (key, field) in [
        ("recipient_representative_id", "representative_id"),
        ("recipient_type", "type"),
        ("recipient_first_name", "first_name"),
        ("recipient_last_name", "last_name"),
        ("recipient_organisation_name", "organisation_name"),
        ("recipient_legal_form", "legal_form"),
        ("recipient_contact_name", "contact_name"),
        ("recipient_address_supplement", "address_supplement"),
        ("recipient_street", "street"),
        ("recipient_zip", "zip"),
        ("recipient_city", "city"),
        ("recipient_country", "country"),
        ("recipient_email", "email"),
        ("recipient_phone", "phone"),
        ("recipient_relationship_kind", "relationship_kind"),
        ("recipient_relationship", "relationship"),
        ("recipient_payment_reason", "payment_reason"),
    ] {
        if left["recipient"][field] != right["recipient"][field] {
            changed.push(key);
        }
    }
    changed
}

pub(crate) async fn store(
    conn: &mut PgConnection,
    lead_id: Uuid,
    recipient: &Recipient,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO lead_invoice_recipients (
               lead_id, recipient, recipient_is_payer, recipient_type, first_name, last_name,
               organisation_name, legal_form, contact_name, address_supplement, street, zip, city, country, email,
               phone, relationship_kind, relationship, payment_reason, updated_by, representative_contact_id,
               legacy_name, from_section_seven)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $23, $10, $11, $12, $13, $14, $15, $16,
                   $17, $18, $19, $20, $21, $22)
           ON CONFLICT (lead_id) DO UPDATE SET
               recipient = EXCLUDED.recipient,
               recipient_is_payer = EXCLUDED.recipient_is_payer,
               recipient_type = EXCLUDED.recipient_type,
               first_name = EXCLUDED.first_name,
               last_name = EXCLUDED.last_name,
               organisation_name = EXCLUDED.organisation_name,
               legal_form = EXCLUDED.legal_form,
               contact_name = EXCLUDED.contact_name,
               address_supplement = EXCLUDED.address_supplement,
               street = EXCLUDED.street,
               zip = EXCLUDED.zip,
               city = EXCLUDED.city,
               country = EXCLUDED.country,
               email = EXCLUDED.email,
               phone = EXCLUDED.phone,
               relationship_kind = EXCLUDED.relationship_kind,
               relationship = EXCLUDED.relationship,
               payment_reason = EXCLUDED.payment_reason,
               updated_by = EXCLUDED.updated_by,
               representative_contact_id = EXCLUDED.representative_contact_id,
               legacy_name = EXCLUDED.legacy_name,
               from_section_seven = EXCLUDED.from_section_seven,
               updated_at = now()"#,
    )
    .bind(lead_id)
    .bind(&recipient.recipient)
    .bind(recipient.is_payer)
    .bind(&recipient.recipient_type)
    .bind(&recipient.first_name)
    .bind(&recipient.last_name)
    .bind(&recipient.organisation_name)
    .bind(&recipient.legal_form)
    .bind(&recipient.contact_name)
    .bind(&recipient.street)
    .bind(&recipient.zip)
    .bind(&recipient.city)
    .bind(&recipient.country)
    .bind(&recipient.email)
    .bind(&recipient.phone)
    .bind(&recipient.relationship_kind)
    .bind(&recipient.relationship)
    .bind(&recipient.payment_reason)
    .bind(actor)
    .bind(recipient.representative_contact_id)
    .bind(&recipient.legacy_name)
    .bind(recipient.from_section_seven)
    .bind(&recipient.address_supplement)
    .execute(conn)
    .await
    .map(|_| ())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SectionSeven {
    pub(crate) invoice_to: Option<String>,
    pub(crate) invoice_name: Option<String>,
    pub(crate) invoice_address_supplement: Option<String>,
    pub(crate) invoice_street: Option<String>,
    pub(crate) invoice_zip: Option<String>,
    pub(crate) invoice_city: Option<String>,
    pub(crate) invoice_country: Option<String>,
    pub(crate) invoice_email: Option<String>,
}

impl SectionSeven {
    pub(crate) fn of_declaration(declaration: &Declaration) -> Self {
        Self {
            invoice_to: declaration.invoice_to.clone(),
            invoice_name: declaration.invoice_name.clone(),
            invoice_address_supplement: declaration.invoice_address_supplement.clone(),
            invoice_street: declaration.invoice_street.clone(),
            invoice_zip: declaration.invoice_zip.clone(),
            invoice_city: declaration.invoice_city.clone(),
            invoice_country: declaration.invoice_country.clone(),
            invoice_email: declaration.invoice_email.clone(),
        }
    }

    pub(crate) fn of_recipient(recipient: &Recipient, declaration: &Declaration) -> Self {
        match (recipient.recipient.as_deref(), recipient.is_payer) {
            (Some(RECIPIENT_SELF), _) if recipient.representative_contact_id.is_some() => Self {
                invoice_to: Some(INVOICE_TO_OTHER.into()),
                invoice_name: recipient.name(),
                invoice_address_supplement: recipient.address_supplement.clone(),
                invoice_street: recipient.street.clone(),
                invoice_zip: recipient.zip.clone(),
                invoice_city: recipient.city.clone(),
                invoice_country: recipient.country.clone(),
                invoice_email: recipient
                    .email
                    .clone()
                    .or_else(|| recipient.parent_email.clone()),
            },
            (Some(RECIPIENT_SELF), _) => Self {
                invoice_to: Some(INVOICE_TO_SELF.into()),
                invoice_email: recipient.email.clone(),
                ..Self::default()
            },
            (Some(RECIPIENT_THIRD_PARTY), Some(true))
                if recipient_matches_payer(recipient, declaration) =>
            {
                Self {
                    invoice_to: Some(INVOICE_TO_PAYER.into()),
                    ..Self::default()
                }
            }
            (Some(RECIPIENT_THIRD_PARTY), Some(false)) => Self {
                invoice_to: Some(INVOICE_TO_OTHER.into()),
                invoice_name: recipient.name(),
                invoice_address_supplement: recipient.address_supplement.clone(),
                invoice_street: recipient.street.clone(),
                invoice_zip: recipient.zip.clone(),
                invoice_city: recipient.city.clone(),
                invoice_country: recipient.country.clone(),
                invoice_email: recipient.email.clone(),
            },
            _ => Self::default(),
        }
    }

    pub(crate) fn write_to(self, declaration: &mut Declaration) {
        declaration.invoice_to = self.invoice_to;
        declaration.invoice_name = self.invoice_name;
        declaration.invoice_address_supplement = self.invoice_address_supplement;
        declaration.invoice_street = self.invoice_street;
        declaration.invoice_zip = self.invoice_zip;
        declaration.invoice_city = self.invoice_city;
        declaration.invoice_country = self.invoice_country;
        declaration.invoice_email = self.invoice_email;
    }

    pub(crate) fn changed_keys(&self, other: &Self) -> Vec<&'static str> {
        [
            ("invoice_to", self.invoice_to != other.invoice_to),
            ("invoice_name", self.invoice_name != other.invoice_name),
            (
                "invoice_address_supplement",
                self.invoice_address_supplement != other.invoice_address_supplement,
            ),
            (
                "invoice_street",
                self.invoice_street != other.invoice_street,
            ),
            ("invoice_zip", self.invoice_zip != other.invoice_zip),
            ("invoice_city", self.invoice_city != other.invoice_city),
            (
                "invoice_country",
                self.invoice_country != other.invoice_country,
            ),
            ("invoice_email", self.invoice_email != other.invoice_email),
        ]
        .into_iter()
        .filter_map(|(key, changed)| changed.then_some(key))
        .collect()
    }
}

pub(crate) async fn audit_section_seven_change(
    conn: &mut PgConnection,
    lead_id: Uuid,
    before: Option<&Declaration>,
    actor: Uuid,
    access_kind: &str,
) -> Result<Vec<&'static str>, sqlx::Error> {
    let Some(after) = lead_payer::load_declaration(&mut *conn, lead_id).await? else {
        return Ok(Vec::new());
    };
    let changed = before
        .map(SectionSeven::of_declaration)
        .unwrap_or_default()
        .changed_keys(&SectionSeven::of_declaration(&after));
    if changed.is_empty() {
        return Ok(changed);
    }
    crate::audit::write_in_transaction(
        conn,
        &crate::audit::domain_event(
            "lead_portal_update_billing",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({
                "fields": changed,
                "access_kind": access_kind,
                "source": "invoice_recipient",
            }),
        ),
    )
    .await?;
    Ok(changed)
}

pub(crate) async fn forget_removed_parent(
    conn: &mut PgConnection,
    lead_id: Uuid,
    representative_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let cleared = sqlx::query(
        "DELETE FROM lead_invoice_recipients WHERE lead_id = $1 AND representative_contact_id = $2",
    )
    .bind(lead_id)
    .bind(representative_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if cleared > 0 {
        crate::audit::write_in_transaction(
            conn,
            &crate::audit::domain_event(
                "lead_invoice_recipient_cleared",
                Some(actor),
                "lead",
                Some(lead_id),
                json!({ "lead_id": lead_id, "reason": "representative_removed" }),
            ),
        )
        .await?;
    }
    Ok(())
}
