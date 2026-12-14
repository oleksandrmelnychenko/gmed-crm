use super::*;

pub(crate) const RECIPIENT_SELF: &str = "self";
pub(crate) const RECIPIENT_THIRD_PARTY: &str = "third_party";
pub(crate) const RECIPIENT_TYPE_PERSON: &str = "person";
pub(crate) const RECIPIENT_TYPE_ORGANISATION: &str = "organisation";

pub(super) const RELATIONSHIP_KIND_OTHER: &str = "other";

pub(crate) const RECIPIENT_KEYS: [&str; 18] = [
    "invoice_recipient",
    "invoice_recipient_is_payer",
    "recipient_representative_id",
    "recipient_type",
    "recipient_first_name",
    "recipient_last_name",
    "recipient_organisation_name",
    "recipient_legal_form",
    "recipient_contact_name",
    "recipient_street",
    "recipient_zip",
    "recipient_city",
    "recipient_country",
    "recipient_email",
    "recipient_phone",
    "recipient_relationship_kind",
    "recipient_relationship",
    "recipient_payment_reason",
];

pub(crate) const RECIPIENT_EXPECTED_KEY: &str = "recipient_expected";

pub(crate) const PAYER_REPLACEMENT_CONFIRMED_KEY: &str = "payer_replacement_confirmed";

pub(crate) const PAYER_REPLACEMENT_UNCONFIRMED: &str = "payer_replacement_unconfirmed";

pub(crate) fn recipient_changed_since(
    expected: &Value,
    stored: Option<&Recipient>,
    resolved: &Recipient,
    patch: &Map<String, Value>,
) -> bool {
    if patch.contains_key("invoice_recipient") || patch.contains_key("recipient_representative_id")
    {
        return false;
    }
    let kind = expected
        .get("invoice_recipient")
        .and_then(Value::as_str)
        .filter(|kind| !kind.is_empty());
    if kind != stored.and_then(|stored| stored.recipient.as_deref()) {
        return true;
    }
    let Some(parent) = expected
        .get("representative_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .and_then(|id| id.parse::<Uuid>().ok())
    else {
        return false;
    };
    stored.and_then(|stored| stored.representative_contact_id) != Some(parent)
        && resolved.representative_contact_id != Some(parent)
}

pub(crate) fn names_the_non_paying_parent(
    next: &Recipient,
    representation: &crate::routes::lead_representatives::Representation,
    payer: Option<&Declaration>,
) -> bool {
    if !representation.minor || next.is_third_party() || next.is_payer == Some(true) {
        return false;
    }
    let Some(named) = next.representative_contact_id else {
        return false;
    };
    crate::routes::lead_representatives::payer_same_person(representation, payer)
        .is_some_and(|paying| paying != named)
}

pub(crate) const RECIPIENT_NOT_CONTRACTING: &str = "recipient_not_contracting";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Recipient {
    pub(crate) representative_contact_id: Option<Uuid>,
    pub(crate) parent_email: Option<String>,
    pub(crate) parent_date_of_birth: Option<chrono::NaiveDate>,
    pub(crate) recipient: Option<String>,
    pub(crate) is_payer: Option<bool>,
    pub(crate) recipient_type: Option<String>,
    pub(crate) first_name: Option<String>,
    pub(crate) last_name: Option<String>,
    pub(crate) organisation_name: Option<String>,
    pub(crate) legal_form: Option<String>,
    pub(crate) contact_name: Option<String>,
    pub(crate) address_supplement: Option<String>,
    pub(crate) street: Option<String>,
    pub(crate) zip: Option<String>,
    pub(crate) city: Option<String>,
    pub(crate) country: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) phone: Option<String>,
    pub(crate) relationship_kind: Option<String>,
    pub(crate) relationship: Option<String>,
    pub(crate) payment_reason: Option<String>,
    pub(crate) legacy_name: Option<String>,
    pub(crate) from_section_seven: bool,
}

impl Recipient {
    fn from_row(row: &PgRow) -> Self {
        let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
        Self {
            representative_contact_id: row.try_get("representative_contact_id").ok().flatten(),
            recipient: text("recipient"),
            is_payer: row.try_get("recipient_is_payer").ok().flatten(),
            recipient_type: text("recipient_type"),
            first_name: text("first_name"),
            last_name: text("last_name"),
            organisation_name: text("organisation_name"),
            legal_form: text("legal_form"),
            contact_name: text("contact_name"),
            address_supplement: text("address_supplement"),
            street: text("street"),
            zip: text("zip"),
            city: text("city"),
            country: text("country"),
            email: text("email"),
            phone: text("phone"),
            relationship_kind: text("relationship_kind"),
            relationship: text("relationship"),
            payment_reason: text("payment_reason"),
            legacy_name: text("legacy_name"),
            from_section_seven: row
                .try_get::<bool, _>("from_section_seven")
                .unwrap_or(false),
            ..Self::default()
        }
    }

    pub(crate) fn is_third_party(&self) -> bool {
        self.recipient.as_deref() == Some(RECIPIENT_THIRD_PARTY)
    }

    pub(crate) fn is_organisation(&self) -> bool {
        self.is_third_party() && self.recipient_type.as_deref() == Some(RECIPIENT_TYPE_ORGANISATION)
    }

    pub(crate) fn name(&self) -> Option<String> {
        if !self.is_third_party() && self.representative_contact_id.is_none() {
            return None;
        }
        let name = if self.is_organisation() {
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
        Some(name)
            .filter(|name| !name.trim().is_empty())
            .or_else(|| self.legacy_name.clone())
    }

    fn party_json(&self) -> Value {
        let mut party = json!({
            "type": self.recipient_type,
            "name": self.name(),
            "first_name": self.first_name,
            "last_name": self.last_name,
            "organisation_name": self.organisation_name,
            "legal_form": self.legal_form,
            "contact_name": self.contact_name,
            "address_supplement": self.address_supplement,
            "street": self.street,
            "zip": self.zip,
            "city": self.city,
            "country": self.country,
            "email": self.email.as_ref().or(self.parent_email.as_ref()),
            "phone": self.phone,
            "relationship_kind": self.relationship_kind,
            "relationship": self.relationship,
            "payment_reason": self.payment_reason,
        });
        if let Some(id) = self.representative_contact_id {
            party["representative_id"] = json!(id);
        }
        party
    }

    pub(crate) fn portal_json(&self) -> Value {
        json!({
            "invoice_recipient": self.recipient,
            "invoice_recipient_is_payer": self.is_payer,
            "recipient": self.party_json(),
        })
    }

    pub(crate) fn marker_value(&self) -> String {
        self.portal_json().to_string()
    }
}

pub(crate) async fn load(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Recipient>, sqlx::Error> {
    Ok(
        sqlx::query("SELECT * FROM lead_invoice_recipients WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_optional(conn)
            .await?
            .as_ref()
            .map(Recipient::from_row),
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LeadRecipient {
    pub(crate) answers: Recipient,
    pub(crate) parent_removed: bool,
}

impl LeadRecipient {
    pub(crate) fn section_seven(&self, declaration: &Declaration) -> SectionSeven {
        if self.parent_removed {
            SectionSeven::default()
        } else {
            SectionSeven::of_recipient(&self.answers, declaration)
        }
    }
}

pub(crate) async fn load_for_lead(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<LeadRecipient>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT r.*, l.converted_patient_id IS NOT NULL AS lead_converted,
                  l.status_changed_at AS lead_status_changed_at
           FROM lead_invoice_recipients r
           JOIN leads l ON l.id = r.lead_id
           WHERE r.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let mut answers = Recipient::from_row(&row);
    let names_parent = answers.recipient.as_deref() == Some(RECIPIENT_SELF)
        && !(answers.from_section_seven && answers.representative_contact_id.is_none());
    if !names_parent {
        return Ok(Some(LeadRecipient {
            answers,
            parent_removed: false,
        }));
    }
    let converted = row.try_get::<bool, _>("lead_converted").unwrap_or(false);
    let on = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("lead_status_changed_at")
        .ok()
        .flatten()
        .filter(|_| converted)
        .map(crate::app_time::date_of)
        .unwrap_or_else(crate::app_time::today);
    let representation = crate::routes::lead_representatives::load_on(conn, lead_id, on)
        .await?
        .unwrap_or_default();
    let parent_removed = resolve_parent(&mut answers, &representation.representation).is_err();
    Ok(Some(LeadRecipient {
        answers,
        parent_removed,
    }))
}
