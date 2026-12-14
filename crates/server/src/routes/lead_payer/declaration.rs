use super::*;

pub const PAYER_KIND_SELF: &str = "self";

pub const PAYER_KIND_THIRD_PARTY: &str = "third_party";

pub(crate) const INFORMED_VIA_LINK: &str = "link";

pub const PAYER_KIND_REPRESENTATIVE: &str = "representative";

pub const PAYER_TYPE_PERSON: &str = "person";

pub const PAYER_TYPES: &[&str] = &[PAYER_TYPE_PERSON, "company", "organisation", "insurance"];

pub const RELATIONSHIP_KINDS: &[&str] = &[
    "spouse",
    "parent",
    "child",
    "sibling",
    "grandparent",
    "relative",
    "employer",
    "friend",
    "business_partner",
    RELATIONSHIP_KIND_OTHER,
];

pub(super) const RELATIONSHIP_KIND_OTHER: &str = "other";

pub const FIRST_CIRCLE_RELATIONSHIPS: &[&str] = &["spouse", "parent", "child"];

pub const SOURCE_OF_FUNDS: &[&str] = &[
    "employment",
    "business_income",
    "savings",
    "asset_sale",
    "inheritance_gift",
    "other",
];

pub const STATED_FUNDS_SOURCES: &[&str] = &[
    "income",
    "savings",
    "asset_sale",
    "inheritance_gift",
    "other",
];

pub(crate) fn stated_funds_source_label(source: &str) -> &str {
    match source {
        "income" => "Einkommen",
        "savings" => "Ersparnisse",
        "asset_sale" => "Verkauf von Vermögenswerten",
        "inheritance_gift" => "Erbschaft",
        "other" => "Sonstiges",
        other => other,
    }
}

pub(crate) fn outside_first_circle(declaration: Option<&Declaration>) -> bool {
    let Some(declaration) = declaration.filter(|declaration| declaration.is_third_party()) else {
        return false;
    };
    if declaration.is_organisation() {
        return true;
    }
    declaration
        .relationship_kind
        .as_deref()
        .is_some_and(|kind| !FIRST_CIRCLE_RELATIONSHIPS.contains(&kind))
}

pub const INVOICE_TO_SELF: &str = "self";

pub const INVOICE_TO_PAYER: &str = "payer";

pub const INVOICE_TO_OTHER: &str = "other";

pub const INVOICE_TO_VALUES: &[&str] = &[INVOICE_TO_SELF, INVOICE_TO_PAYER, INVOICE_TO_OTHER];

pub const PAYMENT_METHOD_BANK_TRANSFER: &str = "bank_transfer";

pub const PAYMENT_METHOD_CARD: &str = "card";

pub const PAYMENT_METHOD_CASH: &str = "cash";

pub const PAYMENT_METHOD_CRYPTO: &str = "crypto";

pub const PAYMENT_METHOD_OTHER: &str = "other";

pub const PAYMENT_METHODS: &[&str] = &[
    PAYMENT_METHOD_BANK_TRANSFER,
    PAYMENT_METHOD_CARD,
    PAYMENT_METHOD_CASH,
];

pub const COST_ASSUMPTION_TEMPLATE: &str = "cost_coverage_declaration";

pub const PAYER_IDENTITY_BINDING_KEY: &str = "_payer_identity_version";

pub(super) const SHORT_TEXT_MAX: usize = 200;

pub(super) const LONG_TEXT_MAX: usize = 2000;

pub(super) const INVOICE_VAT_ID_MAX: usize = 20;

pub(super) const INVOICE_TAX_NUMBER_MAX: usize = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Declaration {
    pub payer_kind: String,
    pub payer_representative_id: Option<Uuid>,
    pub acts_on_own_account: bool,
    pub own_account_answered: bool,
    pub beneficial_owner_name: Option<String>,
    pub beneficial_owner_note: Option<String>,
    pub source_of_funds: Option<String>,
    pub source_of_funds_description: Option<String>,
    pub source_of_funds_document_id: Option<Uuid>,
    pub payer_type: Option<String>,
    pub organisation_name: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub date_of_birth: Option<NaiveDate>,
    pub place_of_birth: Option<String>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub citizenships: Vec<String>,
    pub relationship_kind: Option<String>,
    pub relationship: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub messenger: Option<String>,
    pub payer_informed_at: Option<DateTime<Utc>>,
    pub payer_informed_by: Option<Uuid>,
    pub payer_informed_via: Option<String>,
    pub contact_consent_at: Option<DateTime<Utc>>,
    pub cost_estimate_consent_at: Option<DateTime<Utc>>,
    pub invoice_to: Option<String>,
    pub invoice_name: Option<String>,
    pub invoice_address_supplement: Option<String>,
    pub invoice_street: Option<String>,
    pub invoice_zip: Option<String>,
    pub invoice_city: Option<String>,
    pub invoice_country: Option<String>,
    pub invoice_email: Option<String>,
    pub invoice_vat_id: Option<String>,
    pub invoice_tax_number: Option<String>,
    pub payment_method: Option<String>,
    pub payment_method_details: Option<String>,
    pub account_country: Option<String>,
    pub account_holder: Option<String>,
    pub bank_name: Option<String>,
    pub via_third_party: Option<bool>,
    pub via_third_party_details: Option<String>,
    pub identity_adopted_at: Option<DateTime<Utc>>,
    pub identity_adopted_key: Option<Value>,
    pub self_funds_source: Option<String>,
    pub self_funds_description: Option<String>,
    pub self_funds_entered_by: Option<String>,
    pub payer_funds_source_stated: Option<String>,
    pub payer_funds_description_stated: Option<String>,
}

pub(super) const DECLARATION_COLUMNS: &str = "payer_kind, payer_representative_id, acts_on_own_account, \
     own_account_answered, \
     beneficial_owner_name, beneficial_owner_note, source_of_funds, source_of_funds_description, \
     source_of_funds_document_id, payer_type, organisation_name, first_name, last_name, \
     date_of_birth, place_of_birth, address_supplement, street, zip, city, country, citizenships, \
     relationship_kind, relationship, email, phone, messenger, payer_informed_at, \
     payer_informed_by, payer_informed_via, contact_consent_at, invoice_vat_id, \
     invoice_tax_number, payment_method, payment_method_details, account_country, \
     account_holder, bank_name, via_third_party, via_third_party_details, identity_adopted_at, \
     identity_adopted_key, identity_changed_at, payer_person_changed_at, \
     cost_estimate_consent_at, self_funds_source, \
     self_funds_description, self_funds_entered_by, payer_funds_source_stated, \
     payer_funds_description_stated, patient_id, created_at, updated_at";

pub(super) const MESSENGER_MAX: usize = 60;

pub(super) const SECTION_SEVEN_FIELDS: usize = 8;

pub(super) const BILLING_PORTAL_FIELDS: [&str; 15] = [
    "invoice_to",
    "invoice_name",
    "invoice_address_supplement",
    "invoice_street",
    "invoice_zip",
    "invoice_city",
    "invoice_country",
    "invoice_email",
    "payment_method",
    "payment_method_details",
    "account_country",
    "account_holder",
    "bank_name",
    "via_third_party",
    "via_third_party_details",
];

impl Declaration {
    pub(crate) fn is_third_party(&self) -> bool {
        self.payer_kind == PAYER_KIND_THIRD_PARTY
    }

    pub(crate) fn is_representative(&self) -> bool {
        self.payer_kind == PAYER_KIND_REPRESENTATIVE
    }

    pub(crate) fn with_representative(
        &self,
        representation: &lead_representatives::Representation,
    ) -> Self {
        let Some(person) = self
            .payer_representative_id
            .filter(|_| self.is_representative())
            .and_then(|id| representation.find(id))
        else {
            return self.clone();
        };
        let present = |value: &str| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        };
        Self {
            payer_type: Some(PAYER_TYPE_PERSON.to_string()),
            first_name: present(&person.first_name),
            last_name: present(&person.last_name),
            date_of_birth: person.date_of_birth,
            place_of_birth: person.extras.birth_place.clone(),
            address_supplement: person.extras.address_supplement.clone(),
            street: person.extras.street.clone(),
            zip: person.extras.zip.clone(),
            city: person.extras.city.clone(),
            country: person.extras.country.clone(),
            citizenships: person.extras.citizenships.clone(),
            relationship_kind: Some("parent".to_string()),
            email: person.email.clone(),
            phone: person.phone.clone(),
            ..self.clone()
        }
    }

    pub(crate) fn is_organisation(&self) -> bool {
        self.is_third_party()
            && self
                .payer_type
                .as_deref()
                .is_some_and(|payer_type| payer_type != PAYER_TYPE_PERSON)
    }

    pub(super) fn from_row(row: &PgRow) -> Self {
        let payer_kind: String = row.try_get("payer_kind").unwrap_or_default();
        let payer_type = row
            .try_get::<Option<String>, _>("payer_type")
            .unwrap_or_default()
            .or_else(|| {
                (payer_kind == PAYER_KIND_THIRD_PARTY).then(|| PAYER_TYPE_PERSON.to_string())
            });
        Self {
            payer_kind,
            payer_representative_id: row.try_get("payer_representative_id").unwrap_or_default(),
            acts_on_own_account: row.try_get("acts_on_own_account").unwrap_or(true),
            own_account_answered: row.try_get("own_account_answered").unwrap_or(false),
            beneficial_owner_name: row.try_get("beneficial_owner_name").unwrap_or_default(),
            beneficial_owner_note: row.try_get("beneficial_owner_note").unwrap_or_default(),
            source_of_funds: row.try_get("source_of_funds").unwrap_or_default(),
            source_of_funds_description: row
                .try_get("source_of_funds_description")
                .unwrap_or_default(),
            source_of_funds_document_id: row
                .try_get("source_of_funds_document_id")
                .unwrap_or_default(),
            payer_type,
            organisation_name: row.try_get("organisation_name").unwrap_or_default(),
            first_name: row.try_get("first_name").unwrap_or_default(),
            last_name: row.try_get("last_name").unwrap_or_default(),
            date_of_birth: row.try_get("date_of_birth").unwrap_or_default(),
            place_of_birth: row.try_get("place_of_birth").unwrap_or_default(),
            address_supplement: row.try_get("address_supplement").unwrap_or_default(),
            street: row.try_get("street").unwrap_or_default(),
            zip: row.try_get("zip").unwrap_or_default(),
            city: row.try_get("city").unwrap_or_default(),
            country: row.try_get("country").unwrap_or_default(),
            citizenships: row.try_get("citizenships").unwrap_or_default(),
            relationship_kind: row.try_get("relationship_kind").unwrap_or_default(),
            relationship: row.try_get("relationship").unwrap_or_default(),
            email: row.try_get("email").unwrap_or_default(),
            phone: row.try_get("phone").unwrap_or_default(),
            messenger: row.try_get("messenger").unwrap_or_default(),
            payer_informed_at: row.try_get("payer_informed_at").unwrap_or_default(),
            payer_informed_by: row.try_get("payer_informed_by").unwrap_or_default(),
            payer_informed_via: row.try_get("payer_informed_via").unwrap_or_default(),
            contact_consent_at: row.try_get("contact_consent_at").unwrap_or_default(),
            cost_estimate_consent_at: row.try_get("cost_estimate_consent_at").unwrap_or_default(),
            invoice_to: None,
            invoice_name: None,
            invoice_address_supplement: None,
            invoice_street: None,
            invoice_zip: None,
            invoice_city: None,
            invoice_country: None,
            invoice_email: None,
            invoice_vat_id: row.try_get("invoice_vat_id").unwrap_or_default(),
            invoice_tax_number: row.try_get("invoice_tax_number").unwrap_or_default(),
            payment_method: row.try_get("payment_method").unwrap_or_default(),
            payment_method_details: row.try_get("payment_method_details").unwrap_or_default(),
            account_country: row.try_get("account_country").unwrap_or_default(),
            account_holder: row.try_get("account_holder").unwrap_or_default(),
            bank_name: row.try_get("bank_name").unwrap_or_default(),
            via_third_party: row.try_get("via_third_party").unwrap_or_default(),
            via_third_party_details: row.try_get("via_third_party_details").unwrap_or_default(),
            identity_adopted_at: row.try_get("identity_adopted_at").unwrap_or_default(),
            identity_adopted_key: row.try_get("identity_adopted_key").unwrap_or_default(),
            self_funds_source: row.try_get("self_funds_source").unwrap_or_default(),
            self_funds_description: row.try_get("self_funds_description").unwrap_or_default(),
            self_funds_entered_by: row.try_get("self_funds_entered_by").unwrap_or_default(),
            payer_funds_source_stated: row.try_get("payer_funds_source_stated").unwrap_or_default(),
            payer_funds_description_stated: row
                .try_get("payer_funds_description_stated")
                .unwrap_or_default(),
        }
    }

    pub(crate) fn payer_full_name(&self, legal_form: Option<&str>) -> Option<String> {
        let name = self.payer_name()?;
        Some(if self.is_organisation() {
            organisation_full_name(name, legal_form)
        } else {
            name
        })
    }

    pub(crate) fn payer_name(&self) -> Option<String> {
        let name = if self.is_organisation() {
            self.organisation_name
                .as_deref()
                .map(str::trim)
                .unwrap_or_default()
                .to_string()
        } else {
            [self.first_name.as_deref(), self.last_name.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        (!name.is_empty()).then_some(name)
    }

    pub(crate) fn relationship_label(&self) -> Option<String> {
        if !blank(&self.relationship) {
            return self.relationship.clone();
        }
        let label = match self.relationship_kind.as_deref()? {
            "spouse" => "Ehepartner/in",
            "parent" => "Elternteil",
            "child" => "Kind",
            "sibling" => "Bruder/Schwester",
            "grandparent" => "Großmutter/Großvater",
            "relative" => "Verwandte/r",
            "employer" => "Arbeitgeber",
            "friend" => "Freund/in",
            "business_partner" => "Geschäftspartner/in",
            _ => return None,
        };
        Some(label.to_string())
    }

    pub(crate) fn order_payer_record(
        &self,
        notes: Option<String>,
        legal_form: Option<&str>,
    ) -> Option<PayerRecord> {
        if !self.is_third_party() {
            return None;
        }
        Some(PayerRecord {
            payer_patient_id: None,
            payer_patient_relation_id: None,
            contact_name: Some(self.payer_full_name(legal_form)?),
            contact_email: self.email.clone(),
            contact_phone: self.phone.clone(),
            contact_relationship: self.relationship_label(),
            notes,
            address_supplement: self.address_supplement.clone(),
            address_street: self.street.clone(),
            address_zip: self.zip.clone(),
            address_city: self.city.clone(),
            address_country: self.country.clone(),
            payer_role: Some(PAYER_ROLE_COST_BEARER.to_string()),
            contact_is_organisation: Some(self.is_organisation()),
        })
    }

    pub(crate) fn representative_payer_record(
        &self,
        representation: &lead_representatives::Representation,
        notes: Option<String>,
    ) -> Option<PayerRecord> {
        let id = lead_representatives::payer_same_person(representation, Some(self))?;
        let person = representation.find(id)?;
        let name = person.name();
        if name.trim().is_empty() {
            return None;
        }
        let relationship = if person.is_guardian_of_minor(representation.answers.custody()) {
            "Vormund"
        } else {
            "Elternteil"
        };
        Some(PayerRecord {
            payer_patient_id: None,
            payer_patient_relation_id: None,
            contact_name: Some(name),
            contact_email: person.email.clone(),
            contact_phone: person.phone.clone(),
            contact_relationship: Some(relationship.to_string()),
            notes,
            address_supplement: person.extras.address_supplement.clone(),
            address_street: person.extras.street.clone(),
            address_zip: person.extras.zip.clone(),
            address_city: person.extras.city.clone(),
            address_country: person.extras.country.clone(),
            payer_role: Some(PAYER_ROLE_CONTRACTING_PARTY.to_string()),
            contact_is_organisation: Some(false),
        })
    }

    pub(crate) fn billing_json(&self) -> Value {
        json!({
            "payer_kind": self.payer_kind,
            "payer_representative_id": self.payer_representative_id,
            "payer_type": self.payer_type,
            "name": self.payer_name(),
            "organisation_name": self.organisation_name,
            "first_name": self.first_name,
            "last_name": self.last_name,
            "relationship_kind": self.relationship_kind,
            "relationship": self.relationship,
            "address_supplement": self.address_supplement,
            "street": self.street,
            "zip": self.zip,
            "city": self.city,
            "country": self.country,
            "email": self.email,
            "phone": self.phone,
            "contact_consent_at": self.contact_consent_at.map(|at| at.to_rfc3339()),
            "payer_informed_at": self.payer_informed_at.map(|at| at.to_rfc3339()),
            "payer_informed_via": self.payer_informed_via,
            "invoice_to": self.invoice_to,
            "invoice_name": self.invoice_name,
            "invoice_address_supplement": self.invoice_address_supplement,
            "invoice_street": self.invoice_street,
            "invoice_zip": self.invoice_zip,
            "invoice_city": self.invoice_city,
            "invoice_country": self.invoice_country,
            "invoice_email": self.invoice_email,
            "invoice_vat_id": self.invoice_vat_id,
            "invoice_tax_number": self.invoice_tax_number,
        })
    }

    pub(super) fn identity_key(&self) -> Value {
        json!([
            self.payer_kind,
            self.payer_type,
            self.organisation_name,
            self.first_name,
            self.last_name,
            self.date_of_birth,
            self.address_supplement,
            self.street,
            self.zip,
            self.city,
            self.country,
            self.payer_representative_id,
        ])
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "payer_kind": self.payer_kind,
            "payer_representative_id": self.payer_representative_id,
            "acts_on_own_account": self.acts_on_own_account,
            "own_account_answered": self.own_account_answered,
            "beneficial_owner_name": self.beneficial_owner_name,
            "beneficial_owner_note": self.beneficial_owner_note,
            "source_of_funds": self.source_of_funds,
            "source_of_funds_description": self.source_of_funds_description,
            "source_of_funds_document_id": self.source_of_funds_document_id,
            "payer_type": self.payer_type,
            "organisation_name": self.organisation_name,
            "first_name": self.first_name,
            "last_name": self.last_name,
            "date_of_birth": self.date_of_birth.map(|date| date.format("%Y-%m-%d").to_string()),
            "place_of_birth": self.place_of_birth,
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
            "messenger": self.messenger,
            "payer_informed_at": self.payer_informed_at.map(|at| at.to_rfc3339()),
            "payer_informed_by": self.payer_informed_by,
            "payer_informed_via": self.payer_informed_via,
            "contact_consent_at": self.contact_consent_at.map(|at| at.to_rfc3339()),
            "cost_estimate_consent_at": self.cost_estimate_consent_at.map(|at| at.to_rfc3339()),
            "invoice_to": self.invoice_to,
            "invoice_name": self.invoice_name,
            "invoice_address_supplement": self.invoice_address_supplement,
            "invoice_street": self.invoice_street,
            "invoice_zip": self.invoice_zip,
            "invoice_city": self.invoice_city,
            "invoice_country": self.invoice_country,
            "invoice_email": self.invoice_email,
            "invoice_vat_id": self.invoice_vat_id,
            "invoice_tax_number": self.invoice_tax_number,
            "payment_method": self.payment_method,
            "payment_method_details": self.payment_method_details,
            "account_country": self.account_country,
            "account_holder": self.account_holder,
            "bank_name": self.bank_name,
            "via_third_party": self.via_third_party,
            "via_third_party_details": self.via_third_party_details,
            "identity_adopted_at": self.identity_adopted_at.map(|at| at.to_rfc3339()),
            "self_funds_source": self.self_funds_source,
            "self_funds_description": self.self_funds_description,
            "self_funds_entered_by": self.self_funds_entered_by,
            "payer_funds_source_stated": self.payer_funds_source_stated,
            "payer_funds_description_stated": self.payer_funds_description_stated,
        })
    }

    pub(crate) fn source_of_funds_stated(
        &self,
        statement: Option<&crate::routes::lead_funds::StatementFunds>,
    ) -> bool {
        crate::routes::lead_funds::lead_funds(Some(self), statement)
            .relevant()
            .stated()
    }

    pub(super) fn missing(&self) -> Vec<PayerReason> {
        self.missing_with(true, None)
    }

    pub(crate) fn missing_with(
        &self,
        funds_required: bool,
        statement: Option<&crate::routes::lead_funds::StatementFunds>,
    ) -> Vec<PayerReason> {
        let mut reasons = Vec::new();
        if !self.acts_on_own_account && blank(&self.beneficial_owner_name) {
            reasons.push(PayerReason::BeneficialOwnerMissing);
        }
        if funds_required && !self.source_of_funds_stated(statement) {
            reasons.push(PayerReason::SourceOfFundsMissing);
        }
        let address_incomplete =
            blank(&self.street) || blank(&self.zip) || blank(&self.city) || self.country.is_none();
        let identity_incomplete = if self.is_organisation() {
            blank(&self.organisation_name) || address_incomplete
        } else {
            blank(&self.first_name)
                || blank(&self.last_name)
                || self.date_of_birth.is_none()
                || address_incomplete
                || self.citizenships.is_empty()
        };
        if self.is_third_party() && identity_incomplete {
            reasons.push(PayerReason::PayerIdentityIncomplete);
        }
        if self.is_third_party() && self.payer_informed_at.is_none() {
            reasons.push(PayerReason::PayerNotInformed);
        }
        reasons
    }
}

pub(super) fn blank(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|value| value.trim().is_empty())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DeclarationInput {
    pub(super) payer_kind: String,
    #[serde(default)]
    pub(super) payer_representative_id: Option<Uuid>,
    #[serde(default)]
    pub(super) acts_on_own_account: Option<bool>,
    pub(super) beneficial_owner_name: Option<String>,
    pub(super) beneficial_owner_note: Option<String>,
    pub(super) source_of_funds: Option<String>,
    pub(super) source_of_funds_description: Option<String>,
    pub(super) source_of_funds_document_id: Option<Uuid>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) payer_type: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) organisation_name: Option<Option<String>>,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) date_of_birth: Option<String>,
    pub(super) place_of_birth: Option<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) street: Option<String>,
    pub(super) zip: Option<String>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    #[serde(default)]
    pub(super) citizenships: Vec<String>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) relationship_kind: Option<Option<String>>,
    pub(super) relationship: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) messenger: Option<Option<String>>,
    #[serde(default)]
    pub(super) payer_informed: bool,
    #[serde(default, deserialize_with = "sent")]
    pub(super) self_funds_source: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) self_funds_description: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) invoice_vat_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) invoice_tax_number: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) organisation_legal_form: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) organisation_register_number: Option<Option<String>>,
}

pub(super) fn sent<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

pub(super) fn text(value: &Option<String>, max: usize) -> Result<Option<String>, &'static str> {
    match value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => Ok(None),
        Some(value) if value.chars().count() > max => Err("payer_field_too_long"),
        Some(value) => Ok(Some(value.to_string())),
    }
}

pub(crate) fn is_valid_payer_phone(value: &str) -> bool {
    crate::services::person_fields::is_valid_phone(value)
}

pub(super) fn person_text(
    value: &Option<String>,
    stored: Option<&str>,
    fits: fn(&str) -> bool,
) -> Result<Option<String>, &'static str> {
    let value = value
        .as_deref()
        .map(crate::services::person_fields::one_line)
        .filter(|value| !value.is_empty());
    match value {
        Some(value) if crate::services::person_fields::changed(&value, stored) && !fits(&value) => {
            Err("payer_field_too_long")
        }
        value => Ok(value),
    }
}

pub(super) fn declaration_from_input(
    input: &DeclarationInput,
    previous: Option<&Declaration>,
    today: NaiveDate,
) -> Result<Declaration, &'static str> {
    let payer_kind = input.payer_kind.trim();
    if ![
        PAYER_KIND_SELF,
        PAYER_KIND_THIRD_PARTY,
        PAYER_KIND_REPRESENTATIVE,
    ]
    .contains(&payer_kind)
    {
        return Err("payer_kind_invalid");
    }
    let payer_representative_id = if payer_kind == PAYER_KIND_REPRESENTATIVE {
        Some(
            input
                .payer_representative_id
                .ok_or("payer_representative_missing")?,
        )
    } else {
        None
    };
    let source_of_funds = text(&input.source_of_funds, SHORT_TEXT_MAX)?;
    if source_of_funds
        .as_deref()
        .is_some_and(|value| !SOURCE_OF_FUNDS.contains(&value))
    {
        return Err("source_of_funds_invalid");
    }
    let mut declaration = Declaration {
        payer_kind: payer_kind.to_string(),
        payer_representative_id,
        acts_on_own_account: input
            .acts_on_own_account
            .unwrap_or_else(|| previous.is_none_or(|previous| previous.acts_on_own_account)),
        beneficial_owner_name: text(&input.beneficial_owner_name, LONG_TEXT_MAX)?,
        beneficial_owner_note: text(&input.beneficial_owner_note, LONG_TEXT_MAX)?,
        source_of_funds,
        source_of_funds_description: text(&input.source_of_funds_description, LONG_TEXT_MAX)?,
        source_of_funds_document_id: input.source_of_funds_document_id,
        ..Declaration::default()
    };
    if declaration.acts_on_own_account {
        declaration.beneficial_owner_name = None;
        declaration.beneficial_owner_note = None;
    }
    if declaration.is_third_party() {
        let stored = previous.filter(|previous| previous.is_third_party());
        let payer_type = match &input.payer_type {
            Some(value) => text(value, SHORT_TEXT_MAX).map_err(|_| "payer_type_invalid")?,
            None => stored.and_then(|stored| stored.payer_type.clone()),
        }
        .unwrap_or_else(|| PAYER_TYPE_PERSON.to_string());
        if !PAYER_TYPES.contains(&payer_type.as_str()) {
            return Err("payer_type_invalid");
        }
        let relationship_kind = match &input.relationship_kind {
            Some(value) => {
                text(value, SHORT_TEXT_MAX).map_err(|_| "payer_relationship_kind_invalid")?
            }
            None => stored.and_then(|stored| stored.relationship_kind.clone()),
        };
        if relationship_kind
            .as_deref()
            .is_some_and(|kind| !RELATIONSHIP_KINDS.contains(&kind))
        {
            return Err("payer_relationship_kind_invalid");
        }
        if payer_type == PAYER_TYPE_PERSON {
            let date_of_birth = match text(&input.date_of_birth, SHORT_TEXT_MAX)? {
                None => None,
                Some(value) => Some(
                    NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                        .map_err(|_| "payer_date_of_birth_invalid")?,
                ),
            };
            if date_of_birth.is_some_and(|date| date > today) {
                return Err("payer_date_of_birth_invalid");
            }
            let name_fits = crate::services::person_fields::name_fits;
            declaration.first_name = person_text(
                &input.first_name,
                previous.and_then(|previous| previous.first_name.as_deref()),
                name_fits,
            )?;
            declaration.last_name = person_text(
                &input.last_name,
                previous.and_then(|previous| previous.last_name.as_deref()),
                name_fits,
            )?;
            declaration.date_of_birth = date_of_birth;
            declaration.place_of_birth = text(&input.place_of_birth, SHORT_TEXT_MAX)?;
            declaration.citizenships = normalize_citizenships(&input.citizenships)
                .map_err(|_| "payer_citizenships_invalid")?;
        } else {
            declaration.organisation_name = match &input.organisation_name {
                Some(value) => {
                    text(value, SHORT_TEXT_MAX).map_err(|_| "payer_organisation_name_too_long")?
                }
                None => stored.and_then(|stored| stored.organisation_name.clone()),
            };
        }
        let email = text(&input.email, SHORT_TEXT_MAX)?;
        if let Some(email) = email.as_deref() {
            if !crate::email_address::has_valid_format(email) {
                return Err("payer_email_invalid");
            }
            if crate::email_address::no_mail_domain_of_change(
                stored.and_then(|stored| stored.email.as_deref()),
                email,
            )
            .is_some()
            {
                return Err("payer_email_domain_no_mail");
            }
        }
        declaration.payer_type = Some(payer_type);
        declaration.address_supplement = text(&input.address_supplement, SHORT_TEXT_MAX)?;
        declaration.street = text(&input.street, SHORT_TEXT_MAX)?;
        declaration.zip = text(&input.zip, SHORT_TEXT_MAX)?;
        declaration.city = person_text(
            &input.city,
            previous.and_then(|previous| previous.city.as_deref()),
            crate::services::person_fields::city_fits,
        )?;
        declaration.country = normalize_country_code(input.country.as_deref())
            .map_err(|_| "payer_country_invalid")?;
        declaration.relationship = if relationship_kind
            .as_deref()
            .is_none_or(|kind| kind == RELATIONSHIP_KIND_OTHER)
        {
            text(&input.relationship, SHORT_TEXT_MAX)?
        } else {
            None
        };
        declaration.relationship_kind = relationship_kind;
        declaration.email = email;
        declaration.phone = text(&input.phone, SHORT_TEXT_MAX)?;
        if declaration.phone.as_deref().is_some_and(|phone| {
            previous.and_then(|previous| previous.phone.as_deref()) != Some(phone)
                && !is_valid_payer_phone(phone)
        }) {
            return Err("payer_phone_invalid");
        }
        declaration.messenger = match &input.messenger {
            Some(value) => text(value, MESSENGER_MAX).map_err(|_| "payer_messenger_too_long")?,
            None => stored
                .filter(|stored| stored.same_payer(&declaration))
                .and_then(|stored| stored.messenger.clone()),
        };
    }
    declaration.carry_billing(previous);
    declaration.carry_self_funds(previous);
    declaration.carry_payer_funds_stated(previous);
    if declaration.payer_kind == PAYER_KIND_SELF {
        declaration.apply_staff_self_funds(input)?;
        let kept = previous.filter(|previous| previous.payer_kind == PAYER_KIND_SELF);
        declaration.source_of_funds = kept.and_then(|previous| previous.source_of_funds.clone());
        declaration.source_of_funds_description =
            kept.and_then(|previous| previous.source_of_funds_description.clone());
    }
    declaration.carry_identity_adoption(previous);
    if let Some(value) = &input.invoice_vat_id {
        declaration.invoice_vat_id =
            text(value, INVOICE_VAT_ID_MAX).map_err(|_| "invoice_vat_id_too_long")?;
    }
    if let Some(value) = &input.invoice_tax_number {
        declaration.invoice_tax_number =
            text(value, INVOICE_TAX_NUMBER_MAX).map_err(|_| "invoice_tax_number_too_long")?;
    }
    Ok(declaration)
}

pub(super) async fn fill_paying_parent_birth_date(
    conn: &mut PgConnection,
    lead_id: Uuid,
    representation: &lead_representatives::Representation,
    declaration: &Declaration,
    given: Option<NaiveDate>,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let (Some(given), Some(parent)) = (given, declaration.payer_representative_id) else {
        return Ok(());
    };
    if !declaration.is_representative()
        || representation
            .find(parent)
            .is_none_or(|person| person.date_of_birth.is_some())
    {
        return Ok(());
    }
    let filled = sqlx::query(
        r#"UPDATE leads
           SET trusted_contacts = (
                   SELECT jsonb_agg(
                              CASE WHEN entry->>'id' = $2::text
                                        AND COALESCE(entry->>'birth_date', '') = ''
                                   THEN entry || jsonb_build_object('birth_date', $3::date::text)
                                   ELSE entry END
                              ORDER BY position)
                   FROM jsonb_array_elements(trusted_contacts) WITH ORDINALITY AS t(entry, position)),
               trusted_contact_birth_date = CASE
                   WHEN trusted_contacts->0->>'id' = $2::text
                   THEN COALESCE(trusted_contact_birth_date, $3::date)
                   ELSE trusted_contact_birth_date END,
               updated_at = now()
           WHERE id = $1 AND jsonb_typeof(trusted_contacts) = 'array'"#,
    )
    .bind(lead_id)
    .bind(parent)
    .bind(given)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if filled > 0 {
        audit::write_in_transaction(
            &mut *conn,
            &audit::domain_event(
                "update_lead_trusted_contact",
                Some(actor),
                "lead",
                Some(lead_id),
                json!({ "contact_id": parent, "fields": ["birth_date"], "source": "payer_declaration" }),
            ),
        )
        .await?;
    }
    Ok(())
}

pub(crate) fn fit_to_representation(
    declaration: &mut Declaration,
    representation: &lead_representatives::Representation,
    previous: Option<&Declaration>,
) -> Result<(), &'static str> {
    if !representation.minor {
        return if declaration.is_representative() {
            Err("payer_representative_not_minor")
        } else {
            Ok(())
        };
    }
    if declaration.payer_kind == PAYER_KIND_SELF {
        return Err("payer_self_minor");
    }
    let id = if declaration.is_representative() {
        declaration.payer_representative_id
    } else {
        lead_representatives::payer_same_person(representation, Some(&*declaration))
    };
    let Some(id) = id else {
        return Ok(());
    };
    let current = representation
        .find(id)
        .is_some_and(|person| person.slot.is_some());
    if !current {
        return if declaration.is_representative() {
            Err("payer_representative_invalid")
        } else {
            Ok(())
        };
    }
    let same = previous.filter(|previous| {
        lead_representatives::payer_same_person(representation, Some(previous)) == Some(id)
    });
    declaration.become_representative(id, same);
    Ok(())
}

impl Declaration {
    pub(super) fn become_representative(&mut self, id: Uuid, same: Option<&Declaration>) {
        self.payer_kind = PAYER_KIND_REPRESENTATIVE.to_string();
        self.payer_representative_id = Some(id);
        self.payer_type = None;
        self.organisation_name = None;
        self.first_name = None;
        self.last_name = None;
        self.date_of_birth = None;
        self.place_of_birth = None;
        self.address_supplement = None;
        self.street = None;
        self.zip = None;
        self.city = None;
        self.country = None;
        self.citizenships = Vec::new();
        self.relationship_kind = None;
        self.relationship = None;
        self.email = None;
        self.phone = None;
        self.messenger = None;
        self.payer_informed_at = same.and_then(|previous| previous.payer_informed_at);
        self.payer_informed_by = same.and_then(|previous| previous.payer_informed_by);
        self.payer_informed_via = same.and_then(|previous| previous.payer_informed_via.clone());
        self.contact_consent_at = None;
        self.cost_estimate_consent_at = None;
        self.identity_adopted_at = None;
        self.identity_adopted_key = None;
        self.self_funds_source = None;
        self.self_funds_description = None;
        self.self_funds_entered_by = None;
        self.payer_funds_source_stated = None;
        self.payer_funds_description_stated = None;
        if self.invoice_to.as_deref() == Some(INVOICE_TO_PAYER) {
            self.invoice_to = None;
        }
        if let Some(previous) = same {
            self.payment_method = previous.payment_method.clone();
            self.payment_method_details = previous.payment_method_details.clone();
            self.account_country = previous.account_country.clone();
            self.account_holder = previous.account_holder.clone();
            self.bank_name = previous.bank_name.clone();
            self.via_third_party = previous.via_third_party;
            self.via_third_party_details = previous.via_third_party_details.clone();
        }
        self.clear_dependent_billing();
    }
}
