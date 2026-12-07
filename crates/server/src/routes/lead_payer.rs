//! "Кто платит" — the payer declaration of a lead (owner decision 2026-10-03).
//!
//! Part of the compliance step of the lead wizard (GwG § 10 Abs. 1 Nr. 2 and 3,
//! § 11): whether the patient pays or a third party does, whether the patient
//! acts in their own economic interest or for a beneficial owner, the source
//! of the funds, and for a third-party payer the payer's identity, residence
//! and citizenships. One declaration per lead (`lead_payer_declarations`);
//! every change is audited in the transaction that makes it.
//!
//! A third-party payer
//! - becomes the payer of the lead's orders (`orders.payer_*`, role
//!   `cost_bearer`), so invoices and documents use the existing payer model;
//! - signs a Kostenübernahmeerklärung (template `cost_coverage_declaration`),
//!   legally a Schuldbeitritt: the payer joins the patient's debt from the
//!   named order jointly and severally, the patient stays liable;
//! - feeds the AML country risk with residence and citizenships.
//!
//! The third party is a natural person, or a company, an organisation or an
//! insurer (`payer_type`, owner spec "Patientenformular", 2026-10-05): an
//! organisation is named by `organisation_name`, has no natural-person data,
//! and its address is its seat.
//!
//! Hard gate: GMED countersigns the framework contract or the order of a lead
//! (contract status `signed`, order `signed_agency`, a framework contract
//! marked signed, an electronic signature request with an agency signer) only
//! after the client has signed the order and the declaration is complete — for
//! a third party including the signed Kostenübernahmeerklärung. Client and
//! payer sign first, GMED second.
//!
//! After conversion the declaration belongs to the patient record
//! ([`patient_declaration`]: the one of the most recently converted lead). It
//! is shown on the patient card (`routes/patient_payer_summary.rs`), pre-sets
//! the payer of a new order of the patient ([`preset_order_payer_from_patient`])
//! and is a step of the payer a new invoice inherits
//! (`invoices/payer.rs::inherited_invoice_payer`). See
//! `docs/architecture/lead-payer-declaration_ua.md`.
//!
//! Sections 7 and 8 of the owner's form (phase 2, 2026-10-06): where the
//! invoice goes (`invoice_to` and the other address — the input of the
//! invoice recipient chain, never the Kostenübernehmer of the order) and how
//! the payer will pay (`payment_method` …, the payer's own answer; the row is
//! the payer). Section 7 is the lead's invoice recipient
//! (`lead_invoice_recipients`, the one source since 2026-10-23), derived onto
//! the declaration whenever it is read ([`load_declaration`],
//! [`patient_declaration`]); its columns on this row are history and never
//! written. Section 8 lives on the row: the cabinet patches it with
//! [`save_billing_from_portal`], the payer link with
//! [`store_payment_route`]; every other save keeps it
//! ([`Declaration::carry_billing`]). Staff add the USt-IdNr. and the
//! Steuernummer in the declaration, and enter or correct a third-party
//! payer's route with an endpoint of its own ([`save_staff_payment_route`],
//! owner 2026-10-26): the link's keys and validation, counted for the risk at
//! once; the last writer wins (`payment_route_entered_by`). Cash, crypto,
//! another method or a payment through a third person are compliance flags
//! for staff ([`Declaration::payment_route_flags`]); they block nothing.
//!
//! The extra step of the cabinet ("Zusätzliche Angaben", owner requests
//! 2026-10-07) asks two statements that live on this row, patched with
//! [`save_funds_from_portal`]:
//! - a patient who pays himself states the source of the funds while the
//!   enhanced check is required: one choice of [`STATED_FUNDS_SOURCES`] and a
//!   description (`self_funds_source`, `self_funds_description`), kept by
//!   every other save while the patient pays ([`Declaration::carry_self_funds`]);
//!   the proof is a portal upload (`self_funds_proof`). The lead's statement
//!   counts for the source of funds of the declaration as well as staff's
//!   ([`Declaration::source_of_funds_stated`]);
//! - for a third party outside the first circle ([`outside_first_circle`])
//!   the patient says what he knows of the payer's funds
//!   (`payer_funds_source_stated`, `payer_funds_description_stated`): the
//!   patient's words, never the payer's declaration; they belong to the payer
//!   named ([`Declaration::carry_payer_funds_stated`]).
//!
//! A third-party payer's basic data in the cabinet (owner request 2026-10-07):
//! besides the name and citizenships the e-mail, the phone and the residence
//! (country and city) are required ([`portal_missing_contact`]); a messenger
//! or WhatsApp number (`messenger`) is optional.

use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::invoices::payer::{
    PAYER_ROLE_CONTRACTING_PARTY, PAYER_ROLE_COST_BEARER, PayerRecord, payer_columns,
};
use crate::routes::lead_representatives;
use crate::services::citizenships::{normalize_citizenships, normalize_country_code};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub const PAYER_KIND_SELF: &str = "self";
pub const PAYER_KIND_THIRD_PARTY: &str = "third_party";

/// `lead_payer_declarations.payer_informed_via`: the payer accepted the
/// privacy notice in its own link (owner decision 2026-11-13).
pub(crate) const INFORMED_VIA_LINK: &str = "link";
/// A minor's parent or legal representative pays (owner decision
/// 2026-10-19): the representative who signs the contract is the
/// contracting party (Auftraggeber, "im eigenen Namen zugunsten des
/// Patienten", § 328 BGB), never a third-party payer — no Kostenübernehmer,
/// no Schuldbeitritt, no Kostenübernahmeerklärung. The declaration names the
/// representative by its trusted contact id (`payer_representative_id`); the
/// identity (name, date of birth, address, citizenships) is the
/// representative's row and is never copied onto the declaration.
pub const PAYER_KIND_REPRESENTATIVE: &str = "representative";

/// A third-party payer who is a natural person; the other types are
/// organisations.
pub const PAYER_TYPE_PERSON: &str = "person";
/// Who a third-party payer is (`payer_type`).
pub const PAYER_TYPES: &[&str] = &[PAYER_TYPE_PERSON, "company", "organisation", "insurance"];

/// Relationship of the payer to the patient (`relationship_kind`). `other` is
/// described in the free text `relationship`.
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
const RELATIONSHIP_KIND_OTHER: &str = "other";

/// The first circle of relatives (owner rule 2026-10-07): a spouse, a parent
/// or a child of the patient. Any other person, and any company,
/// organisation or insurer, is outside it.
pub const FIRST_CIRCLE_RELATIONSHIPS: &[&str] = &["spouse", "parent", "child"];

/// Categories of the source of funds (Herkunft der Mittel).
pub const SOURCE_OF_FUNDS: &[&str] = &[
    "employment",
    "business_income",
    "savings",
    "asset_sale",
    "inheritance_gift",
    "other",
];

/// The one choice of the cabinet's extra step for the source of funds
/// (owner request 2026-10-07): Einkommen, Ersparnisse, Verkauf von
/// Vermögenswerten, Erbschaft, Sonstiges — of the self-payer's own funds and
/// of what the patient knows of a third party's funds.
pub const STATED_FUNDS_SOURCES: &[&str] = &[
    "income",
    "savings",
    "asset_sale",
    "inheritance_gift",
    "other",
];

/// The German label of a source of the extra step, for the documents.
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

/// Whether a third-party payer is outside the first circle (owner rule
/// 2026-10-07): a company, an organisation or an insurer, or a person whose
/// relationship is not spouse, parent or child. A person whose relationship
/// is not stated yet is not (the cabinet asks it first); a self-payer never.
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

/// Where the invoice goes (`invoice_to`, section 7): to the patient, to the
/// declared third party (only with one) or to the patient at another address.
pub const INVOICE_TO_SELF: &str = "self";
pub const INVOICE_TO_PAYER: &str = "payer";
pub const INVOICE_TO_OTHER: &str = "other";
pub const INVOICE_TO_VALUES: &[&str] = &[INVOICE_TO_SELF, INVOICE_TO_PAYER, INVOICE_TO_OTHER];

/// How the payer will pay (`payment_method`, section 8).
pub const PAYMENT_METHOD_BANK_TRANSFER: &str = "bank_transfer";
pub const PAYMENT_METHOD_CARD: &str = "card";
pub const PAYMENT_METHOD_CASH: &str = "cash";
/// No longer offered (owner 2026-10-12): an older answer keeps its
/// compliance flag and is asked again before the request is sent.
pub const PAYMENT_METHOD_CRYPTO: &str = "crypto";
/// No longer offered either (owner 2026-11-10: it asked for no explanation
/// and said nothing): an older answer keeps its words and its flag and is
/// asked again before the request is sent, like `crypto`.
pub const PAYMENT_METHOD_OTHER: &str = "other";
pub const PAYMENT_METHODS: &[&str] = &[
    PAYMENT_METHOD_BANK_TRANSFER,
    PAYMENT_METHOD_CARD,
    PAYMENT_METHOD_CASH,
];

/// Template of the cost assumption declaration (Kostenübernahmeerklärung).
pub const COST_ASSUMPTION_TEMPLATE: &str = "cost_coverage_declaration";

/// Binding stored on a generated Kostenübernahmeerklärung: the version of the
/// payer it names. A document of an earlier payer no longer counts.
pub const PAYER_IDENTITY_BINDING_KEY: &str = "_payer_identity_version";

const SHORT_TEXT_MAX: usize = 200;
const LONG_TEXT_MAX: usize = 2000;
/// Limits of the staff fields of section 7 that differ from the short text
/// (the database checks the same).
const INVOICE_VAT_ID_MAX: usize = 20;
const INVOICE_TAX_NUMBER_MAX: usize = 30;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/leads/{lead_id}/payer-declaration",
            get(get_payer_declaration).post(save_payer_declaration),
        )
        .route(
            "/leads/{lead_id}/payer-declaration/payment-route",
            post(save_staff_payment_route),
        )
}

// ----------------------------------------------------------------------------
// Declaration
// ----------------------------------------------------------------------------

/// A stored or submitted declaration, normalized.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Declaration {
    pub payer_kind: String,
    /// The paying representative of a minor (the trusted contact id), only
    /// for [`PAYER_KIND_REPRESENTATIVE`].
    pub payer_representative_id: Option<Uuid>,
    pub acts_on_own_account: bool,
    /// Whether the own-account question was answered at all: by the lead in
    /// the cabinet or by staff. Until then `acts_on_own_account` is only the
    /// column default.
    pub own_account_answered: bool,
    pub beneficial_owner_name: Option<String>,
    pub beneficial_owner_note: Option<String>,
    pub source_of_funds: Option<String>,
    pub source_of_funds_description: Option<String>,
    pub source_of_funds_document_id: Option<Uuid>,
    /// Who the third party is ([`PAYER_TYPES`]); `None` for a self-payer.
    pub payer_type: Option<String>,
    /// Name of the company, organisation or insurer; `None` for a person.
    pub organisation_name: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub date_of_birth: Option<NaiveDate>,
    pub place_of_birth: Option<String>,
    /// Address of the person, or the seat of the organisation.
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub citizenships: Vec<String>,
    /// Relationship to the patient ([`RELATIONSHIP_KINDS`]).
    pub relationship_kind: Option<String>,
    /// The relationship in words: for the kind `other`, and what was entered
    /// before the list existed.
    pub relationship: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// A messenger / WhatsApp number of the third party (owner request
    /// 2026-10-07); optional, cleared with another payer.
    pub messenger: Option<String>,
    /// Staff confirmed that the payer was informed about the processing of
    /// the payer's data (Art. 14 DSGVO: the data come from the patient side).
    pub payer_informed_at: Option<DateTime<Utc>>,
    pub payer_informed_by: Option<Uuid>,
    /// `link` when the payer accepted the privacy notice in its own link
    /// (owner decision 2026-11-13; `payer_informed_by` is then empty). The
    /// link's consent writes it; the declaration's upsert keeps it while
    /// `payer_informed_at` stays and clears it otherwise.
    pub payer_informed_via: Option<String>,
    /// When the lead agreed in the cabinet that GMED contacts the payer about
    /// the costs and tells the payer the lead's name. Only the lead gives or
    /// removes this consent.
    pub contact_consent_at: Option<DateTime<Utc>>,
    /// When the lead agreed that GMED passes the cost estimate — service
    /// types and amounts only, no diagnoses or treatment names — to the payer
    /// named (owner decision 2026-10-06, phase 3b). Like the consent to
    /// contact the payer: only the lead gives or removes it, and it goes with
    /// another payer.
    pub cost_estimate_consent_at: Option<DateTime<Utc>>,
    /// Section 7 (invoice recipient): where the invoice goes
    /// ([`INVOICE_TO_VALUES`]); `None` until the lead answered. Read-only:
    /// derived from the lead's invoice recipient (`lead_invoice_recipients`)
    /// when the declaration is read, never stored (2026-10-23).
    pub invoice_to: Option<String>,
    /// The other address (`invoice_to = other` only).
    pub invoice_name: Option<String>,
    pub invoice_address_supplement: Option<String>,
    pub invoice_street: Option<String>,
    pub invoice_zip: Option<String>,
    pub invoice_city: Option<String>,
    pub invoice_country: Option<String>,
    /// E-mail for invoices (`self` or `other`; cleared for `payer`).
    pub invoice_email: Option<String>,
    /// USt-IdNr. and Steuernummer of the invoice recipient: staff fields,
    /// never touched by the cabinet.
    pub invoice_vat_id: Option<String>,
    pub invoice_tax_number: Option<String>,
    /// Section 8 (payment route): how the payer will pay
    /// ([`PAYMENT_METHODS`]); the details describe the method `other`.
    pub payment_method: Option<String>,
    pub payment_method_details: Option<String>,
    /// Bank transfer or card: the country of the account, its holder and the
    /// bank.
    pub account_country: Option<String>,
    pub account_holder: Option<String>,
    pub bank_name: Option<String>,
    /// Paid through a third person or a payment service provider; the
    /// details say who or which.
    pub via_third_party: Option<bool>,
    pub via_third_party_details: Option<String>,
    /// When the payer's identity was adopted from the payer's own answers
    /// through its link ([`adopt_payer_identity`], QA retest 2026-10-06), and
    /// the [`Declaration::payer_key`] it was adopted for. While the
    /// declaration names that payer, the lead's cabinet sees only the name,
    /// the type, the relationship and the own consent, and does not change
    /// the payer — also after a change of the payer's e-mail reset the
    /// statement. Every save for the same payer keeps both
    /// ([`Declaration::carry_identity_adoption`]); another payer clears them.
    pub identity_adopted_at: Option<DateTime<Utc>>,
    pub identity_adopted_key: Option<Value>,
    /// The self-paying patient's source of funds: one source
    /// ([`STATED_FUNDS_SOURCES`]) and a description — the one record of the
    /// patient's funds (owner decision 2026-10-23, see `lead_funds`). The
    /// lead answers it in the cabinet's extra step, staff complete or correct
    /// it in the AML form; empty for a third party.
    pub self_funds_source: Option<String>,
    pub self_funds_description: Option<String>,
    /// Who wrote the patient's funds last: `lead` (the cabinet) or `staff`
    /// (the AML form); `None` while nothing is stated.
    pub self_funds_entered_by: Option<String>,
    /// What the patient knows of a third party's funds (outside the first
    /// circle): one of [`STATED_FUNDS_SOURCES`] and a description. The
    /// patient's words, not the payer's; empty for a self-payer.
    pub payer_funds_source_stated: Option<String>,
    pub payer_funds_description_stated: Option<String>,
}

const DECLARATION_COLUMNS: &str = "payer_kind, payer_representative_id, acts_on_own_account, \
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

/// Longest messenger / WhatsApp number (the database checks the same).
const MESSENGER_MAX: usize = 60;

/// The 14 keys of sections 7 and 8 the cabinet shows (API keys = column
/// names), in form order; the two tax fields of section 7 are staff's. The
/// first [`SECTION_SEVEN_FIELDS`] are section 7, derived from the invoice
/// recipient and never patched; the cabinet patches the rest (section 8).
const SECTION_SEVEN_FIELDS: usize = 8;
const BILLING_PORTAL_FIELDS: [&str; 15] = [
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

    /// A minor's parent or legal representative pays
    /// ([`PAYER_KIND_REPRESENTATIVE`]): no third party.
    pub(crate) fn is_representative(&self) -> bool {
        self.payer_kind == PAYER_KIND_REPRESENTATIVE
    }

    /// The declaration with the paying representative's identity filled in
    /// from `representation` (read-only: never stored), so readers that show
    /// the payer — the cabinet, staff, the documents — see the person. Any
    /// other kind, or a representative no longer on file, is returned as it
    /// is.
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

    /// A company, an organisation or an insurer pays: no natural person.
    pub(crate) fn is_organisation(&self) -> bool {
        self.is_third_party()
            && self
                .payer_type
                .as_deref()
                .is_some_and(|payer_type| payer_type != PAYER_TYPE_PERSON)
    }

    fn from_row(row: &PgRow) -> Self {
        let payer_kind: String = row.try_get("payer_kind").unwrap_or_default();
        // A third party without a type is a person (rows of older servers).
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
            // Section 7 is derived from `lead_invoice_recipients`
            // ([`crate::routes::lead_invoice_recipient::fill_section_seven`]);
            // its columns on the row are history.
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

    /// [`payer_name`](Self::payer_name) with an organisation's legal form.
    pub(crate) fn payer_full_name(&self, legal_form: Option<&str>) -> Option<String> {
        let name = self.payer_name()?;
        Some(if self.is_organisation() {
            organisation_full_name(name, legal_form)
        } else {
            name
        })
    }

    /// Who pays, as the order payer record (a free-text contact with the
    /// payer's address, role `cost_bearer`) and in the cost assumption
    /// declaration: the name of the organisation, or first and last name.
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

    /// The relationship to the patient in words, for the order payer record:
    /// the free text, otherwise the chosen kind in German like the documents.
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

    /// The third party as the payer record of an order or invoice: a
    /// free-text contact with the payer's e-mail, phone, relationship and
    /// address, role `cost_bearer`. `None` for a self-payer and for a third
    /// party without a name. `notes` are the record's own notes, which the
    /// declaration never writes. `legal_form` ([`payer_legal_form`]) completes
    /// an organisation's name: the record names the invoice's recipient, and
    /// § 14 UStG asks for the full name (QA 2026-11-01).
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
            // The declared payer type answers the organisation box.
            contact_is_organisation: Some(self.is_organisation()),
        })
    }

    /// The minor's paying representative as the payer record of an order: a
    /// free-text contact with the representative's name, e-mail, phone and
    /// address in the role `contracting_party` — the parent who signs is the
    /// Auftraggeber, not a Kostenübernehmer (owner decision 2026-10-19). For
    /// the kind [`PAYER_KIND_REPRESENTATIVE`] and for a stored third party
    /// who is one of the minor's representatives
    /// ([`lead_representatives::payer_same_person`]); `None` otherwise.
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

    /// What the patient card shows of the declaration: who pays, how the
    /// payer is reached and where the invoice goes (section 7 with the tax
    /// fields). None of the GwG answers (own account, beneficial owner,
    /// source of funds), no date or place of birth, no citizenships, and
    /// nothing of the payment route (section 8 is compliance evidence and
    /// stays in the lead wizard).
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

    /// The fields that name the payer: a change makes an earlier
    /// Kostenübernahmeerklärung name the wrong person or organisation.
    /// Compared through [`same_identity`](Self::same_identity), never raw.
    fn identity_key(&self) -> Value {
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

    fn to_json(&self) -> Value {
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
            // Read-only: only the lead gives it (phase 3b).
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
            // Read-only: set by the payer's own link, kept for the same payer.
            "identity_adopted_at": self.identity_adopted_at.map(|at| at.to_rfc3339()),
            // The self-paying patient's funds: the lead's answer, completed
            // or corrected by staff in the AML form (`self_funds_entered_by`).
            "self_funds_source": self.self_funds_source,
            "self_funds_description": self.self_funds_description,
            "self_funds_entered_by": self.self_funds_entered_by,
            // Read-only: what the patient knows of the third party's funds.
            "payer_funds_source_stated": self.payer_funds_source_stated,
            "payer_funds_description_stated": self.payer_funds_description_stated,
        })
    }

    /// The source of funds of the person who pays is stated (one source per
    /// person, owner decision 2026-10-23,
    /// [`super::lead_funds::lead_funds`]): the patient's record when the
    /// patient pays (the lead's answer or staff's in the AML form), else the
    /// payer's sent `statement` — staff's entry only until the payer answers.
    pub(crate) fn source_of_funds_stated(
        &self,
        statement: Option<&super::lead_funds::StatementFunds>,
    ) -> bool {
        super::lead_funds::lead_funds(Some(self), statement)
            .relevant()
            .stated()
    }

    /// What is still missing before GMED may countersign, in check order,
    /// with the source of funds required and no payer statement (the audit
    /// context of a save; the readiness uses [`PayerState`]).
    fn missing(&self) -> Vec<PayerReason> {
        self.missing_with(true, None)
    }

    /// [`Self::missing`]; the source of funds only while `funds_required`:
    /// it is asked when the enhanced check is required (client and owner
    /// 2026-10-19: the question is raised by a trigger, § 15 GwG).
    /// `statement` is the payer's sent statement of its funds.
    pub(crate) fn missing_with(
        &self,
        funds_required: bool,
        statement: Option<&super::lead_funds::StatementFunds>,
    ) -> Vec<PayerReason> {
        let mut reasons = Vec::new();
        if !self.acts_on_own_account && blank(&self.beneficial_owner_name) {
            reasons.push(PayerReason::BeneficialOwnerMissing);
        }
        if funds_required && !self.source_of_funds_stated(statement) {
            reasons.push(PayerReason::SourceOfFundsMissing);
        }
        // An organisation is identified by its name and seat, a person by
        // name, date of birth, address and citizenship.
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

fn blank(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|value| value.trim().is_empty())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeclarationInput {
    payer_kind: String,
    /// The paying representative of a minor (trusted contact id), required
    /// with the kind `representative` and ignored otherwise.
    #[serde(default)]
    payer_representative_id: Option<Uuid>,
    /// The own-economic-interest answer. A key that is left out answers
    /// nothing (QA 2026-10-10): the stored answer stays, and an unanswered
    /// question stays unanswered instead of becoming a "yes".
    #[serde(default)]
    acts_on_own_account: Option<bool>,
    beneficial_owner_name: Option<String>,
    beneficial_owner_note: Option<String>,
    source_of_funds: Option<String>,
    source_of_funds_description: Option<String>,
    source_of_funds_document_id: Option<Uuid>,
    /// Payer type, organisation name and relationship kind (2026-10-05): a
    /// key that is left out keeps the stored value, because the staff form of
    /// older clients does not send it; `null` clears it (a third party
    /// without a type is a person).
    #[serde(default, deserialize_with = "sent")]
    payer_type: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    organisation_name: Option<Option<String>>,
    first_name: Option<String>,
    last_name: Option<String>,
    date_of_birth: Option<String>,
    place_of_birth: Option<String>,
    address_supplement: Option<String>,
    street: Option<String>,
    zip: Option<String>,
    city: Option<String>,
    country: Option<String>,
    #[serde(default)]
    citizenships: Vec<String>,
    #[serde(default, deserialize_with = "sent")]
    relationship_kind: Option<Option<String>>,
    relationship: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    /// Messenger / WhatsApp number (2026-10-07): a key that is left out keeps
    /// the stored value for the same payer (older clients), `null` or `""`
    /// clears it.
    #[serde(default, deserialize_with = "sent")]
    messenger: Option<Option<String>>,
    /// Staff checkbox: the third-party payer was informed about the
    /// processing of their data. The server records who and when.
    #[serde(default)]
    payer_informed: bool,
    /// The self-paying patient's source of funds, completed or corrected by
    /// staff in the AML form (owner decision 2026-10-23): the same record the
    /// lead answers in the cabinet, one of [`STATED_FUNDS_SOURCES`] and the
    /// words. A key that is left out keeps the stored value (the lead may have
    /// answered meanwhile), `null` or `""` clears it; ignored unless the
    /// patient pays.
    #[serde(default, deserialize_with = "sent")]
    self_funds_source: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    self_funds_description: Option<Option<String>>,
    /// USt-IdNr. and Steuernummer of the invoice recipient (phase 2,
    /// 2026-10-06): the only keys of sections 7 and 8 staff write. A key that
    /// is left out keeps the stored value, `null` or `""` clears it.
    #[serde(default, deserialize_with = "sent")]
    invoice_vat_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    invoice_tax_number: Option<Option<String>>,
    /// An organisation payer's legal form and register number
    /// (Handelsregister-Nr.), entered by staff (owner decision 2026-10-22):
    /// stored in the organisation mask the cabinet writes too
    /// ([`crate::risk::cabinet::save_organisation_mask`]). A key that is left
    /// out keeps the stored value; locked once the payer submitted its own
    /// answers through the payer link.
    #[serde(default, deserialize_with = "sent")]
    organisation_legal_form: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    organisation_register_number: Option<Option<String>>,
}

/// A key that is present in the body, also with `null`; an absent key stays
/// `None`.
fn sent<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn text(value: &Option<String>, max: usize) -> Result<Option<String>, &'static str> {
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

/// The payer's phone number: the shared rule of the cabinet, the wizard and
/// the invoice recipient ([`crate::services::person_fields::is_valid_phone`]).
/// The one check for the payer declaration's phone, whoever writes it (staff
/// form, cabinet, payer link).
pub(crate) fn is_valid_payer_phone(value: &str) -> bool {
    crate::services::person_fields::is_valid_phone(value)
}

/// A name or city of the payer on one line; a new or changed value must fit
/// the shared rule (`fits`), a stored one is kept as it is.
fn person_text(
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

/// Validates and normalizes a submitted declaration. An incomplete
/// declaration may be saved; [`Declaration::missing`] says what is missing.
/// Fields that do not apply are cleared (data minimization): no third-party
/// data for a self-payer, no natural-person data for an organisation, no
/// beneficial owner for own account. `previous` supplies the payer type, the
/// organisation name and the relationship kind where the body leaves the key
/// out, and the lead's answers of sections 7 and 8
/// ([`Declaration::carry_billing`]), of which the body may set only the two
/// tax fields, and the record of an identity the payer stated through its own
/// link ([`Declaration::carry_identity_adoption`]). The consent to contact
/// the payer is no input: the callers carry it over.
fn declaration_from_input(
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
        // The cabinet names the person in one text (name, date and place of
        // birth, address), so the name takes a long text.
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
        // A sent key wins; an absent one keeps what is stored for the third
        // party.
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
            // A company, an organisation or an insurer: the name instead of
            // the natural-person data, which are not even validated.
            declaration.organisation_name = match &input.organisation_name {
                Some(value) => {
                    text(value, SHORT_TEXT_MAX).map_err(|_| "payer_organisation_name_too_long")?
                }
                None => stored.and_then(|stored| stored.organisation_name.clone()),
            };
        }
        let email = text(&input.email, SHORT_TEXT_MAX)?;
        if let Some(email) = email.as_deref() {
            // The format always; the domain only when the address is set or
            // changed in this save (QA 2026-10-24): a stored address whose
            // domain the cache rates "no mail" today is not the staff's
            // correction of another field.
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
        // The words describe the kind `other`; with any other kind they go.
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
        // A new or changed number must be a phone number (owner decision
        // 2026-10-22); a stored legacy value is kept as it is, so the other
        // fields of an older row still save.
        if declaration.phone.as_deref().is_some_and(|phone| {
            previous.and_then(|previous| previous.phone.as_deref()) != Some(phone)
                && !is_valid_payer_phone(phone)
        }) {
            return Err("payer_phone_invalid");
        }
        // A sent key wins; an absent one keeps the number of the same payer.
        declaration.messenger = match &input.messenger {
            Some(value) => text(value, MESSENGER_MAX).map_err(|_| "payer_messenger_too_long")?,
            None => stored
                .filter(|stored| stored.same_payer(&declaration))
                .and_then(|stored| stored.messenger.clone()),
        };
    }
    // The lead's answers of sections 7 and 8 survive the save; staff may set
    // the two tax fields of the invoice recipient.
    declaration.carry_billing(previous);
    // So does the self-payer's source of funds, while the patient pays, and
    // what the patient said of the funds of the same third party.
    declaration.carry_self_funds(previous);
    declaration.carry_payer_funds_stated(previous);
    // One source of the patient's funds (owner decision 2026-10-23): staff
    // write the patient's record itself, never a second field of their own.
    if declaration.payer_kind == PAYER_KIND_SELF {
        declaration.apply_staff_self_funds(input)?;
        // Staff's earlier choice of a self-payer is history only (migration
        // 20261023120000 copied it into the patient's record): kept as it is
        // stored, never written again.
        let kept = previous.filter(|previous| previous.payer_kind == PAYER_KIND_SELF);
        declaration.source_of_funds = kept.and_then(|previous| previous.source_of_funds.clone());
        declaration.source_of_funds_description =
            kept.and_then(|previous| previous.source_of_funds_description.clone());
    }
    // So does the record that the payer stated this identity itself.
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

/// A parent named as payer with a date of birth that parent has not given
/// yet: the payer's answer fills it, the contract and the parent's GwG sheet
/// ask for it (QA 2026-11-03, D-B4: the father's date entered on the payer
/// step was dropped, and his cabinet was closed once the request was sent).
/// A date the parent gave stays.
async fn fill_paying_parent_birth_date(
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

/// Who may pay for whom (owner decision 2026-10-19), applied to a validated
/// declaration before it is stored:
/// - a minor does not pay himself (`payer_self_minor`): one of the minor's
///   parents or legal representatives pays (kind `representative`, naming a
///   current representative of the minor — `rep1` or `rep2` —, else
///   `payer_representative_invalid`) or a third party;
/// - a third party who is one of the minor's representatives
///   ([`lead_representatives::payer_same_person`]) is recorded as that
///   representative: a paying parent is never a third-party payer;
/// - an adult has no paying representative (`payer_representative_not_minor`).
///
/// `previous` is the stored declaration: the payment route answered for the
/// same representative stays.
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
    // The stored declaration named the same person: as that representative,
    // or as a third party of before who is that parent.
    let same = previous.filter(|previous| {
        lead_representatives::payer_same_person(representation, Some(previous)) == Some(id)
    });
    declaration.become_representative(id, same);
    Ok(())
}

impl Declaration {
    /// The declaration names the minor's representative `id` as payer: no
    /// identity and nothing of a third party is kept on the row (the
    /// representative's data are read from the representative), "to the
    /// payer" is no answer for the invoice, and what was recorded for the
    /// same person (`same`, the stored declaration) — the payment route, the
    /// parent's acknowledgement of the notice — stays.
    fn become_representative(&mut self, id: Uuid, same: Option<&Declaration>) {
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
        // The parent's own acknowledgement of the notice in the cabinet
        // stays for the same representative.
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

// ----------------------------------------------------------------------------
// Readiness and the agency signature gate
// ----------------------------------------------------------------------------

/// Why GMED may not countersign yet, or what readiness still lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PayerReason {
    DeclarationMissing,
    BeneficialOwnerMissing,
    SourceOfFundsMissing,
    PayerIdentityIncomplete,
    /// The representative named as payer is not (or no longer) one of the
    /// minor's parents or legal representatives on file.
    PayerRepresentativeMissing,
    PayerNotInformed,
    CostAssumptionMissing,
    CostAssumptionOutdated,
    /// The right payer, but the order or its terms moved since (QA 2026-11-01).
    CostAssumptionTermsOutdated,
    CostAssumptionUnsigned,
    ClientOrderSignatureMissing,
    /// A third-party payer at risk level 2 or with a trigger of the payer's
    /// own person who has not identified himself: no sent questionnaire (or
    /// paper Selbstauskunft) with an identity document on file (owner
    /// decision 2026-10-25, QA R-8). Readiness only, never the agency gate;
    /// the CEO's risk release does not lift it.
    PayerNotIdentified,
    /// A third-party payer who is a person sent the questionnaire with the
    /// copy of the identity document, but staff have not entered (completely
    /// and validly) the document's data from it (owner 2026-11-21: the link
    /// asks for the copy only). Readiness only, like
    /// [`Self::PayerNotIdentified`]; an organisation is held by its GwG sheet.
    PayerDocumentDataMissing,
    /// The data staff entered for that document show it has expired: the
    /// document is stored (as the patient's), but it does not identify. No
    /// payer trigger exists for it (T12 is the patient's), so it blocks.
    PayerDocumentExpired,
}

impl PayerReason {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::DeclarationMissing => "payer_declaration_missing",
            Self::BeneficialOwnerMissing => "payer_beneficial_owner_missing",
            Self::SourceOfFundsMissing => "payer_source_of_funds_missing",
            Self::PayerIdentityIncomplete => "payer_identity_incomplete",
            Self::PayerRepresentativeMissing => "payer_representative_missing",
            Self::PayerNotInformed => "payer_not_informed",
            Self::CostAssumptionMissing => "cost_assumption_missing",
            Self::CostAssumptionOutdated => "cost_assumption_outdated",
            Self::CostAssumptionTermsOutdated => "cost_assumption_terms_outdated",
            Self::CostAssumptionUnsigned => "cost_assumption_unsigned",
            Self::ClientOrderSignatureMissing => "client_order_signature_missing",
            Self::PayerNotIdentified => "payer_not_identified",
            Self::PayerDocumentDataMissing => "payer_document_data_missing",
            Self::PayerDocumentExpired => "payer_document_expired",
        }
    }

    /// The readiness reason (the wizard translates these strings).
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::DeclarationMissing => "Payer declaration is missing",
            Self::BeneficialOwnerMissing => "Beneficial owner is not named",
            Self::SourceOfFundsMissing => "Source of funds is missing",
            Self::PayerIdentityIncomplete => "Third-party payer details are incomplete",
            Self::PayerRepresentativeMissing => {
                "Paying parent or legal representative is not named"
            }
            Self::PayerNotInformed => "Payer is not informed about the processing of their data",
            Self::CostAssumptionMissing => "Cost assumption declaration is missing",
            Self::CostAssumptionOutdated => "Cost assumption declaration names another payer",
            Self::CostAssumptionTermsOutdated => "Cost assumption declaration is out of date",
            Self::CostAssumptionUnsigned => "Cost assumption declaration is not signed",
            Self::ClientOrderSignatureMissing => "Customer order signature is missing",
            Self::PayerNotIdentified => "Third-party payer is not identified",
            Self::PayerDocumentDataMissing => "Payer identity document data are not entered",
            Self::PayerDocumentExpired => "Payer identity document has expired",
        }
    }
}

/// The latest Kostenübernahmeerklärung of the lead.
#[derive(Clone, Debug, Default)]
pub(crate) struct CostAssumptionDocument {
    pub document_id: Option<Uuid>,
    pub signed_at: Option<DateTime<Utc>>,
    /// Names the payer of the current declaration, for the current order terms.
    pub current: bool,
    /// Not current only because the terms moved: the payer is still the one named.
    pub terms_only: bool,
}

/// Everything the readiness, the gate and the wizard need about who pays.
#[derive(Clone, Debug, Default)]
pub(crate) struct PayerState {
    pub declaration: Option<Declaration>,
    pub identity_changed_at: Option<DateTime<Utc>>,
    /// Last time another person was named; `identity_changed_at` also moves
    /// with an address.
    pub person_changed_at: Option<DateTime<Utc>>,
    pub patient_id: Option<Uuid>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub cost_assumption: CostAssumptionDocument,
    pub lead_citizenships: Vec<String>,
    pub order_id: Option<Uuid>,
    pub order_number: Option<String>,
    pub order_signed_patient: bool,
    pub order_signed_agency: bool,
    /// One of the minor's legal representatives pays
    /// ([`lead_representatives::payer_same_person`]): named as such (kind
    /// `representative`) or, a third-party row of before, matched by e-mail or
    /// name and date of birth. That parent signs the order as the contracting
    /// party, so no separate cost assumption declaration is asked of them
    /// (staff report and owner decision 2026-10-19).
    pub paying_parent: bool,
    /// A "patient pays himself" stored before the rule of 2026-10-19 for a
    /// lead who is a minor: no answer any more (a parent, a guardian or a
    /// third party pays), so the conversion waits for the paying parent.
    pub minor_self: bool,
    /// No trigger of the enhanced check: the source of funds is not asked
    /// and not required (2026-10-19), stated or not.
    pub funds_optional: bool,
    /// The payer's sent statement of its funds (`lead_payer_statements`):
    /// the payer's source of funds when somebody else pays (2026-10-23).
    pub statement_funds: Option<super::lead_funds::StatementFunds>,
}

/// Payer part of the lead conversion readiness (see `leads.rs`). The default
/// is "no declaration", so a path that forgets to load it blocks.
#[derive(Clone, Debug)]
pub(crate) struct PayerReadiness {
    pub reasons: Vec<PayerReason>,
    /// The lead's citizenships and a third-party payer's residence and
    /// citizenships (`status.aml_countries`, information only: whether the
    /// enhanced check is required decides `lead_enhanced_check`).
    pub aml_countries: Vec<String>,
}

impl Default for PayerReadiness {
    fn default() -> Self {
        Self {
            reasons: vec![PayerReason::DeclarationMissing],
            aml_countries: Vec::new(),
        }
    }
}

impl PayerReadiness {
    /// Nothing missing (tests and fully prepared leads).
    #[cfg(test)]
    pub(crate) fn ready() -> Self {
        Self {
            reasons: Vec::new(),
            aml_countries: Vec::new(),
        }
    }

    pub(crate) fn ready_for_conversion(&self) -> bool {
        self.reasons.is_empty()
    }

    /// Readiness checks of the documents step and the conversion reasons.
    pub(crate) fn extend(&self, checks: &mut Vec<Value>, conversion_reasons: &mut Vec<String>) {
        let declaration_passed = !self.reasons.iter().any(|reason| {
            matches!(
                reason,
                PayerReason::DeclarationMissing
                    | PayerReason::BeneficialOwnerMissing
                    | PayerReason::SourceOfFundsMissing
                    | PayerReason::PayerIdentityIncomplete
                    | PayerReason::PayerRepresentativeMissing
                    | PayerReason::PayerNotInformed
            )
        });
        checks.push(json!({
            "key": "payer_declaration_complete",
            "label": "Payer declaration complete",
            "passed": declaration_passed,
            "blocking_for": "conversion",
            "stage": "documents",
        }));
        checks.push(json!({
            "key": "cost_assumption_signed",
            "label": "Cost assumption declaration signed by the third-party payer",
            "passed": !self.reasons.iter().any(|reason| matches!(
                reason,
                PayerReason::CostAssumptionMissing
                    | PayerReason::CostAssumptionOutdated
                    | PayerReason::CostAssumptionTermsOutdated
                    | PayerReason::CostAssumptionUnsigned
            )),
            "blocking_for": "conversion",
            "stage": "documents",
        }));
        // QA R-8 (owner decision 2026-10-25): passed when nothing is asked
        // (no third party, level 1 without a trigger of the payer's person)
        // or the payer is identified.
        checks.push(json!({
            "key": "payer_identified",
            "label": "Third-party payer identified (questionnaire or paper Selbstauskunft, and identity document) at risk level 2",
            "passed": !self.reasons.contains(&PayerReason::PayerNotIdentified),
            "blocking_for": "conversion",
            "stage": "compliance",
        }));
        // qa-fix-117 (owner «дай валідатор»): a person who pays sends the copy
        // of the ID only; staff enter its data in «Документ плательщика».
        // Passed when nothing was sent or the payer is an organisation.
        checks.push(json!({
            "key": "payer_document_data_entered",
            "label": "Third-party payer's identity document data entered and valid",
            "passed": !self.reasons.iter().any(|reason| matches!(
                reason,
                PayerReason::PayerDocumentDataMissing | PayerReason::PayerDocumentExpired
            )),
            "blocking_for": "conversion",
            "stage": "compliance",
        }));
        conversion_reasons.extend(
            self.reasons
                .iter()
                .map(|reason| reason.message().to_string()),
        );
    }
}

impl PayerState {
    fn is_third_party(&self) -> bool {
        self.declaration
            .as_ref()
            .is_some_and(Declaration::is_third_party)
    }

    /// Whether a cost assumption declaration is asked: a third party who is
    /// not the minor's own paying parent.
    fn cost_assumption_required(&self) -> bool {
        self.is_third_party() && !self.paying_parent
    }

    /// Declaration reasons plus, for a third party, the cost assumption.
    fn declaration_reasons(&self) -> Vec<PayerReason> {
        let Some(declaration) = &self.declaration else {
            return vec![PayerReason::DeclarationMissing];
        };
        let mut reasons =
            declaration.missing_with(!self.funds_optional, self.statement_funds.as_ref());
        // A minor's parent who pays (also a third-party row of before that
        // names one) is the contracting party, informed by the contract: no
        // separate information of a third party is asked (2026-10-19).
        if self.paying_parent {
            reasons.retain(|reason| *reason != PayerReason::PayerNotInformed);
        }
        // The representative named as payer is no longer one of the minor's
        // (removed, or the patient came of age): somebody else must be named.
        if (declaration.is_representative() && !self.paying_parent) || self.minor_self {
            reasons.push(PayerReason::PayerRepresentativeMissing);
        }
        if declaration.is_third_party() && !self.paying_parent {
            match (
                self.cost_assumption.document_id,
                self.cost_assumption.current,
                self.cost_assumption.signed_at,
            ) {
                (None, _, _) => reasons.push(PayerReason::CostAssumptionMissing),
                (Some(_), false, _) if self.cost_assumption.terms_only => {
                    reasons.push(PayerReason::CostAssumptionTermsOutdated);
                }
                (Some(_), false, _) => reasons.push(PayerReason::CostAssumptionOutdated),
                (Some(_), true, None) => reasons.push(PayerReason::CostAssumptionUnsigned),
                (Some(_), true, Some(_)) => {}
            }
        }
        reasons
    }

    /// Why GMED may not countersign the contract or the order now.
    pub(crate) fn agency_gate(&self, client_signed_order: bool) -> Vec<PayerReason> {
        let mut reasons = Vec::new();
        if !client_signed_order {
            reasons.push(PayerReason::ClientOrderSignatureMissing);
        }
        reasons.extend(self.declaration_reasons());
        reasons
    }

    pub(crate) fn readiness(&self) -> PayerReadiness {
        let mut aml_countries: Vec<String> = Vec::new();
        let payer_countries = self
            .declaration
            .as_ref()
            .filter(|declaration| declaration.is_third_party())
            .map(|declaration| {
                declaration
                    .country
                    .iter()
                    .chain(declaration.citizenships.iter())
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for code in self.lead_citizenships.iter().chain(payer_countries.iter()) {
            if !aml_countries.contains(code) {
                aml_countries.push(code.clone());
            }
        }
        PayerReadiness {
            reasons: self.declaration_reasons(),
            aml_countries,
        }
    }

    fn payload(&self) -> Value {
        let declaration_reasons = self.declaration_reasons();
        let gate = self.agency_gate(self.order_signed_patient);
        let codes = |reasons: &[PayerReason]| {
            reasons
                .iter()
                .map(|reason| reason.code())
                .collect::<Vec<_>>()
        };
        json!({
            "declaration": self.declaration.as_ref().map(|declaration| {
                let mut value = declaration.to_json();
                value["patient_id"] = json!(self.patient_id);
                value["created_at"] = json!(self.created_at.map(|at| at.to_rfc3339()));
                value["updated_at"] = json!(self.updated_at.map(|at| at.to_rfc3339()));
                value
            }),
            "status": {
                "complete": declaration_reasons.is_empty(),
                "paying_parent": self.paying_parent,
                "source_of_funds_required": !self.funds_optional,
                "missing": codes(&declaration_reasons),
                "cost_assumption": {
                    "required": self.cost_assumption_required(),
                    "document_id": self.cost_assumption.document_id,
                    "current": self.cost_assumption.current,
                    "signed": self.cost_assumption.current
                        && self.cost_assumption.signed_at.is_some(),
                    "signed_at": self.cost_assumption.signed_at.map(|at| at.to_rfc3339()),
                },
                "order_id": self.order_id,
                "order_number": self.order_number,
                "client_signed_order": self.order_signed_patient,
                "agency_signed_order": self.order_signed_agency,
                "agency_may_sign": gate.is_empty(),
                "agency_blocking": codes(&gate),
                "aml_countries": self.readiness().aml_countries,
            },
        })
    }
}

fn identity_version(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Loads the payer state of a lead in the caller's connection or transaction.
pub(crate) async fn load_payer_state(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<PayerState, sqlx::Error> {
    // One round trip: the leads list evaluates readiness for every row.
    let declaration_columns = DECLARATION_COLUMNS
        .split(',')
        .map(|column| format!("d.{}", column.trim()))
        .collect::<Vec<_>>()
        .join(", ");
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT lead.citizenships AS lead_citizenships, {declaration_columns},
                  latest_order.id AS order_id, latest_order.order_number,
                  latest_order.signed_patient, latest_order.signed_agency,
                  cost.id AS cost_document_id, cost.signed_at AS cost_signed_at,
                  cost.payer_identity_version, cost.terms_current AS cost_terms_current,
                  sent.lead_id AS statement_lead_id,
                  sent.funds_sources AS statement_funds_sources,
                  sent.funds_description AS statement_funds_description
           FROM leads lead
           LEFT JOIN lead_payer_declarations d ON d.lead_id = lead.id
           LEFT JOIN lead_payer_statements sent
               ON sent.lead_id = lead.id AND sent.submitted_at IS NOT NULL
           LEFT JOIN LATERAL (
               SELECT o.id, o.order_number, o.signed_patient, o.signed_agency
               FROM orders o
               WHERE o.source_lead_id = lead.id
               ORDER BY o.created_at DESC, o.id DESC
               LIMIT 1
           ) latest_order ON true
           LEFT JOIN LATERAL (
               SELECT doc.id, doc.signed_at,
                      doc.generated_bindings ->> '_payer_identity_version' AS payer_identity_version,
                      -- The declaration names the order's services and amounts
                      -- (DEV QA 2026-10-30): one made before the order existed,
                      -- for another order or before the last change of the
                      -- order's terms or prepayment is outdated, like an order
                      -- document or an estimate (`document_terms_current`).
                      (
                          latest_order.id IS NOT DISTINCT FROM doc.order_id
                          AND NOT EXISTS (
                              SELECT 1 FROM orders terms
                              WHERE terms.id = doc.order_id
                                AND GREATEST(terms.client_terms_changed_at,
                                             terms.prepayment_terms_changed_at,
                                             terms.contracting_party_changed_at)
                                    > COALESCE(
                                        (SELECT original.created_at FROM documents original
                                         WHERE original.id = doc.replaces_document_id
                                           AND doc.ursprung IN ('paper_signature',
                                                                'electronic_signature')),
                                        doc.created_at)
                          )
                      ) AS terms_current
               FROM documents doc
               WHERE doc.generated_template_id = 'cost_coverage_declaration'
                 AND doc.status <> 'archived'
                 AND doc.file_deleted_at IS NULL
                 AND NOT EXISTS (SELECT 1 FROM documents n WHERE n.replaces_document_id = doc.id)
                 AND (doc.lead_id = lead.id
                      OR doc.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = lead.id))
               ORDER BY doc.created_at DESC, doc.id DESC
               LIMIT 1
           ) cost ON true
           WHERE lead.id = $1"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(PayerState::default());
    };
    let mut state = PayerState {
        lead_citizenships: row.try_get("lead_citizenships").unwrap_or_default(),
        ..PayerState::default()
    };
    if row
        .try_get::<Option<String>, _>("payer_kind")
        .ok()
        .flatten()
        .is_some()
    {
        state.declaration = Some(Declaration::from_row(&row));
        state.identity_changed_at = row.try_get("identity_changed_at").ok().flatten();
        state.person_changed_at = row.try_get("payer_person_changed_at").ok().flatten();
        state.patient_id = row.try_get("patient_id").unwrap_or_default();
        state.created_at = row.try_get("created_at").ok().flatten();
        state.updated_at = row.try_get("updated_at").ok().flatten();
        if row
            .try_get::<Option<Uuid>, _>("statement_lead_id")
            .ok()
            .flatten()
            .is_some()
        {
            state.statement_funds = Some(super::lead_funds::StatementFunds {
                sources: row
                    .try_get::<Option<Vec<String>>, _>("statement_funds_sources")
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
                description: row
                    .try_get("statement_funds_description")
                    .unwrap_or_default(),
            });
        }
        // A parent of the minor who pays is no separate cost bearer: named as
        // such (kind `representative`), or a third-party row of before that
        // names one of the representatives.
        // A minor's "patient pays himself" of before is no answer either.
        if state.declaration.as_ref().is_some_and(|declaration| {
            declaration.is_representative()
                || declaration.payer_kind == PAYER_KIND_SELF
                || (declaration.is_third_party() && !declaration.is_organisation())
        }) && let Some(loaded) = lead_representatives::load(&mut *conn, lead_id).await?
        {
            state.paying_parent = lead_representatives::payer_same_person(
                &loaded.representation,
                state.declaration.as_ref(),
            )
            .is_some();
            state.minor_self = loaded.representation.minor
                && state
                    .declaration
                    .as_ref()
                    .is_some_and(|declaration| declaration.payer_kind == PAYER_KIND_SELF);
        }
        // Without a trigger the source of funds is not asked (2026-10-19) —
        // whether it is stated or not: the payload says what is required.
        state.funds_optional =
            !super::lead_enhanced_check::enhanced_check_triggers(&mut *conn, lead_id)
                .await?
                .required;
    }
    if let Some(order_id) = row.try_get::<Option<Uuid>, _>("order_id").ok().flatten() {
        state.order_id = Some(order_id);
        state.order_number = row.try_get("order_number").unwrap_or_default();
        state.order_signed_patient = row
            .try_get::<Option<bool>, _>("signed_patient")
            .ok()
            .flatten()
            .unwrap_or(false);
        state.order_signed_agency = row
            .try_get::<Option<bool>, _>("signed_agency")
            .ok()
            .flatten()
            .unwrap_or(false);
    }
    if let Some(document_id) = row
        .try_get::<Option<Uuid>, _>("cost_document_id")
        .ok()
        .flatten()
    {
        let names: Option<String> = row.try_get("payer_identity_version").unwrap_or_default();
        let terms_current = row
            .try_get::<Option<bool>, _>("cost_terms_current")
            .ok()
            .flatten()
            .unwrap_or(true);
        let names_payer =
            names.is_some() && names == state.identity_changed_at.map(identity_version);
        state.cost_assumption = CostAssumptionDocument {
            document_id: Some(document_id),
            signed_at: row.try_get("cost_signed_at").unwrap_or_default(),
            current: names_payer && terms_current,
            terms_only: names_payer && !terms_current,
        };
    }
    Ok(state)
}

/// The payer part of the conversion readiness of a lead.
pub(crate) async fn load_payer_readiness(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
) -> Result<PayerReadiness, sqlx::Error> {
    let mut conn = db.acquire().await?;
    let state = load_payer_state(&mut conn, lead_id).await?;
    let mut readiness = state.readiness();
    if payer_identification_missing(&mut conn, lead_id, &state).await? {
        readiness.reasons.push(PayerReason::PayerNotIdentified);
    }
    let problems = payer_person_document_problems(&mut conn, lead_id, &state).await?;
    if problems
        .iter()
        .any(|problem| *problem != "id_document_expired")
    {
        readiness
            .reasons
            .push(PayerReason::PayerDocumentDataMissing);
    }
    if problems.contains(&"id_document_expired") {
        readiness.reasons.push(PayerReason::PayerDocumentExpired);
    }
    Ok(readiness)
}

/// Why the identity document of a third-party payer who is a person does not
/// identify (qa-fix-117), as [`crate::services::identity_document::problems`]
/// keys, read from the data staff entered from the copy of a sent (or
/// adopted) questionnaire. Empty without such a statement, for an
/// organisation (its GwG sheet asks the representative's document or the
/// register extract) and for a minor's paying parent (a representative,
/// checked as such).
pub(crate) async fn payer_person_document_problems(
    conn: &mut PgConnection,
    lead_id: Uuid,
    state: &PayerState,
) -> Result<Vec<&'static str>, sqlx::Error> {
    let person = state
        .declaration
        .as_ref()
        .is_some_and(|declaration| declaration.is_third_party() && !declaration.is_organisation());
    if !person || state.paying_parent {
        return Ok(Vec::new());
    }
    let Some(row) = sqlx::query(
        r#"SELECT date_of_birth, id_document_type, id_document_number,
                  id_issuing_authority, id_issuing_country, id_issued_on, id_valid_until
           FROM lead_payer_statements
           WHERE lead_id = $1
             AND (submitted_at IS NOT NULL OR adopted_at IS NOT NULL)"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Vec::new());
    };
    let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let (kind, number, authority, country) = (
        text("id_document_type"),
        text("id_document_number"),
        text("id_issuing_authority"),
        text("id_issuing_country"),
    );
    let document = crate::services::identity_document::Document {
        kind: kind.as_deref(),
        number: number.as_deref(),
        authority: authority.as_deref(),
        country: country.as_deref(),
        issued_on: row.try_get("id_issued_on")?,
        valid_until: row.try_get("id_valid_until")?,
        unreadable: false,
    };
    Ok(crate::services::identity_document::problems(
        &document,
        row.try_get("date_of_birth")?,
        crate::app_time::today(),
    ))
}

/// [`payer_person_document_problems`] as keys `payer_<problem>` (the keys of
/// the organisation's sheet), for confirming the person payer's GwG sheet.
pub(crate) async fn payer_person_document_missing(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let state = load_payer_state(conn, lead_id).await?;
    Ok(payer_person_document_problems(conn, lead_id, &state)
        .await?
        .into_iter()
        .map(|problem| format!("payer_{problem}"))
        .collect())
}

/// Triggers about the payer's own person (QA R-8): a listed country, a PEP,
/// sanctions links, a confirmed hit. T4, T5, T7, T8 and T9 only say that and
/// how a third party pays; they alone ask no identification below level 2.
const PAYER_PERSON_TRIGGERS: [&str; 4] = ["T6", "T14", "T15", "T16"];

/// Whether the lead's risk asks the third-party payer to identify himself
/// (owner decision 2026-10-25, «Блокувати при рівні 2»): level 2 or more,
/// or a trigger of the payer's own person ([`PAYER_PERSON_TRIGGERS`]). The
/// stored assessment decides; a lead not started yet is read from the
/// preview; a grandfathered lead asks nothing (like `readiness_held`).
async fn payer_identification_required(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let payer_person = |key: &str, subject: &str| {
        subject == crate::risk::SUBJECT_PAYER && PAYER_PERSON_TRIGGERS.contains(&key)
    };
    match crate::risk::store::load(conn, lead_id).await? {
        Some(assessment) if assessment.started() => Ok(assessment.level() >= 2
            || assessment
                .triggers
                .iter()
                .any(|trigger| payer_person(&trigger.key, &trigger.subject))),
        Some(assessment) if assessment.status == crate::risk::store::STATUS_GRANDFATHERED => {
            Ok(false)
        }
        _ => Ok(crate::risk::store::preview(conn, lead_id)
            .await?
            .is_some_and(|(fired, score, _)| {
                score.level >= 2
                    || fired
                        .iter()
                        .any(|trigger| payer_person(trigger.key, trigger.subject))
            })),
    }
}

/// Whether the third-party payer is identified: the payer's questionnaire
/// was sent (or adopted and reopened for a correction) — or staff filed the
/// signed paper Selbstauskunft — and the payer's identity document is on
/// file (the payer's own upload on the link or a staff scan with the type
/// "Ausweis (Zahler/in)"). A previous payer's copies are archived and do not
/// count.
async fn payer_identified(conn: &mut PgConnection, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(load_payer_identification(conn, lead_id).await?.identified())
}

/// What identifies a third-party payer ([`payer_identified`]), part by part,
/// for the wizard's payer section (re-check V-A7: the staff paper path).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PayerIdentification {
    /// The questionnaire was sent (or adopted) through the link or cabinet.
    pub statement_sent: bool,
    /// A signed Selbstauskunft is on file (QES or the scan of the paper copy).
    pub self_disclosure_signed: bool,
    /// A current identity document of the payer is on file.
    pub identity_document: bool,
    /// Staff entered the sent answers from the paper Selbstauskunft (owner
    /// 2026-10-30): the wizard shows the paper path, not the link.
    pub statement_by_staff: bool,
}

impl PayerIdentification {
    pub(crate) fn identified(self) -> bool {
        (self.statement_sent || self.self_disclosure_signed) && self.identity_document
    }
}

pub(crate) async fn load_payer_identification(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<PayerIdentification, sqlx::Error> {
    let (statement_sent, self_disclosure_signed, identity_document, statement_by_staff): (
        bool,
        bool,
        bool,
        bool,
    ) = sqlx::query_as(
            r#"SELECT
                  EXISTS (
                      SELECT 1 FROM lead_payer_statements s
                      WHERE s.lead_id = $1
                        AND (s.submitted_at IS NOT NULL OR s.adopted_at IS NOT NULL)
                  ),
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE (d.lead_id = $1
                             OR d.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = $1))
                        AND (d.art = 'payer_self_disclosure'
                             OR d.generated_template_id = 'payer_self_disclosure')
                        AND d.signed_at IS NOT NULL
                        AND d.status <> 'archived'
                        AND d.file_deleted_at IS NULL
                  ),
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = $1
                        AND d.art = 'payer_identity'
                        AND d.status <> 'archived'
                        AND d.file_deleted_at IS NULL
                  ),
                  EXISTS (
                      SELECT 1 FROM lead_payer_statements s
                      WHERE s.lead_id = $1 AND s.source = 'staff'
                        AND (s.submitted_at IS NOT NULL OR s.adopted_at IS NOT NULL)
                  )"#,
        )
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await?;
    Ok(PayerIdentification {
        statement_sent,
        self_disclosure_signed,
        identity_document,
        statement_by_staff,
    })
}

/// `status.identification` of `GET /leads/{id}/payer-declaration`: whether
/// the third-party payer must identify himself and how far he is, so staff
/// see the paper path beside the link (re-check V-A7). `null` without a
/// third-party payer of his own (nobody else pays, or a minor's parent).
async fn identification_status(
    conn: &mut PgConnection,
    lead_id: Uuid,
    state: &PayerState,
) -> Result<Value, sqlx::Error> {
    if !state.is_third_party() || state.paying_parent {
        return Ok(Value::Null);
    }
    let required = payer_identification_required(conn, lead_id).await?;
    let parts = load_payer_identification(conn, lead_id).await?;
    let papers_predate_payer = match state.person_changed_at {
        Some(changed_at) => payer_papers_predate(conn, lead_id, changed_at).await?,
        None => false,
    };
    Ok(json!({
        "required": required,
        "identified": parts.identified(),
        "statement_sent": parts.statement_sent,
        "self_disclosure_signed": parts.self_disclosure_signed,
        "identity_document": parts.identity_document,
        "statement_by_staff": parts.statement_by_staff,
        // Papers older than this concern the payer named before (QA
        // 2026-11-01, W2 N2): they stay on file, the wizard says whose they
        // are. The same person at a new address keeps her papers.
        "payer_since": state.person_changed_at.or(state.created_at).map(|at| at.to_rfc3339()),
        "papers_predate_payer": papers_predate_payer,
    }))
}

/// Whether a paper [`load_payer_identification`] counts has no version from
/// after `changed_at`, the last change of the person who pays: the gate keeps
/// counting it, staff are told to check it or to ask the new payer for their
/// own (owner decision 2026-11-01).
async fn payer_papers_predate(
    conn: &mut PgConnection,
    lead_id: Uuid,
    changed_at: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(bool_or(newest < $2), false)
           FROM (
               SELECT d.art = 'payer_identity' AS identity,
                      max(COALESCE(d.signed_at, d.created_at)) AS newest
               FROM documents d
               WHERE d.status <> 'archived'
                 AND d.file_deleted_at IS NULL
                 AND ((d.art = 'payer_identity' AND d.lead_id = $1)
                      OR ((d.art = 'payer_self_disclosure'
                           OR d.generated_template_id = 'payer_self_disclosure')
                          AND d.signed_at IS NOT NULL
                          AND (d.lead_id = $1
                               OR d.order_id IN (SELECT o.id FROM orders o
                                                 WHERE o.source_lead_id = $1))))
               GROUP BY 1
           ) papers"#,
    )
    .bind(lead_id)
    .bind(changed_at)
    .fetch_one(conn)
    .await
}

/// Dates the change when `next` names another person than `previous`
/// ([`Declaration::same_payer`]: a new address is the same person).
async fn record_payer_person_change(
    conn: &mut PgConnection,
    lead_id: Uuid,
    previous: Option<&Declaration>,
    next: &Declaration,
) -> Result<(), sqlx::Error> {
    if previous.is_none_or(|previous| previous.same_payer(next)) {
        return Ok(());
    }
    sqlx::query(
        "UPDATE lead_payer_declarations SET payer_person_changed_at = clock_timestamp()
         WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// [`PayerReason::PayerNotIdentified`]: a third party who is not the minor's
/// paying parent (the parent contracts and is identified as representative),
/// the risk asks it ([`payer_identification_required`]) and the payer is not
/// identified ([`payer_identified`]).
pub(crate) async fn payer_identification_missing(
    conn: &mut PgConnection,
    lead_id: Uuid,
    state: &PayerState,
) -> Result<bool, sqlx::Error> {
    if !state.is_third_party() || state.paying_parent {
        return Ok(false);
    }
    Ok(payer_identification_required(conn, lead_id).await?
        && !payer_identified(conn, lead_id).await?)
}

/// 409 with the reasons why GMED may not countersign yet.
pub(crate) fn gate_response(reasons: &[PayerReason]) -> Response {
    let message = reasons
        .iter()
        .map(|reason| reason.message())
        .collect::<Vec<_>>()
        .join("; ");
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "payer_gate_blocked",
            "message": format!(
                "GMED signs only after the client and the payer: {message}"
            ),
            "reasons": reasons.iter().map(|reason| reason.code()).collect::<Vec<_>>(),
        })),
    )
        .into_response()
}

fn database_error(error: sqlx::Error, context: &'static str) -> Response {
    tracing::error!(%error, context, "lead payer declaration");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error": "Internal Server Error", "message": "Failed to check the payer declaration"})),
    )
        .into_response()
}

/// The unconverted lead an order was created for, if any.
pub(crate) async fn open_lead_of_order(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT l.id FROM orders o
           JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1 AND l.converted_patient_id IS NULL"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *conn)
    .await
}

/// Gate for `signed_agency` on a lead's order. `signed_patient` is the
/// patient flag sent with the same request, if any. An order that is already
/// confirmed, or that belongs to no open lead, passes.
pub(crate) async fn check_order_agency_signature(
    db: &gmed_db::DbPool,
    order_id: Uuid,
    signed_patient: Option<bool>,
) -> Result<(), Response> {
    let mut conn = db
        .acquire()
        .await
        .map_err(|error| database_error(error, "acquire order gate"))?;
    let current: Option<(bool, bool)> =
        sqlx::query_as("SELECT signed_patient, signed_agency FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|error| database_error(error, "load order signatures"))?;
    let Some((current_patient, current_agency)) = current else {
        return Ok(());
    };
    if current_agency {
        return Ok(());
    }
    let Some(lead_id) = open_lead_of_order(&mut conn, order_id)
        .await
        .map_err(|error| database_error(error, "load order lead"))?
    else {
        return Ok(());
    };
    let state = load_payer_state(&mut conn, lead_id)
        .await
        .map_err(|error| database_error(error, "load order payer state"))?;
    let reasons = state.agency_gate(signed_patient.unwrap_or(current_patient));
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(gate_response(&reasons))
    }
}

/// Gate for marking a lead's framework contract signed (contract status or
/// the signed contract document). The client must have signed the lead's
/// order under it (the latest order of the lead when none names the contract).
pub(crate) async fn check_contract_agency_signature(
    conn: &mut PgConnection,
    contract_id: Option<Uuid>,
    lead_id: Option<Uuid>,
) -> Result<(), Response> {
    let lead_id = match (lead_id, contract_id) {
        (Some(lead_id), _) => Some(lead_id),
        (None, Some(contract_id)) => {
            sqlx::query_scalar("SELECT lead_id FROM framework_contracts WHERE id = $1")
                .bind(contract_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(|error| database_error(error, "load contract lead"))?
                .flatten()
        }
        (None, None) => None,
    };
    let patient_id: Option<Uuid> = if let Some(contract_id) = contract_id {
        sqlx::query_scalar("SELECT patient_id FROM framework_contracts WHERE id=$1")
            .bind(contract_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|error| database_error(error, "load contracting representative patient"))?
            .flatten()
    } else {
        None
    };
    let missing = super::lead_representatives::contract_subject_details_missing(
        conn, lead_id, patient_id, None,
    )
    .await
    .map_err(|error| database_error(error, "validate contracting representatives"))?;
    if !missing.is_empty() {
        return Err(super::lead_representatives::contract_details_incomplete(
            &missing,
        ));
    }
    let Some(lead_id) = lead_id else {
        return Ok(());
    };
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM leads WHERE id = $1 AND converted_patient_id IS NULL)",
    )
    .bind(lead_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| database_error(error, "load contract lead state"))?;
    if !open {
        return Ok(());
    }
    let client_signed: bool = sqlx::query_scalar(
        r#"SELECT COALESCE((
               SELECT o.signed_patient FROM orders o
               WHERE o.source_lead_id = $1
               ORDER BY (o.contract_id IS NOT DISTINCT FROM $2) DESC, o.created_at DESC, o.id DESC
               LIMIT 1
           ), false)"#,
    )
    .bind(lead_id)
    .bind(contract_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| database_error(error, "load contract order signature"))?;
    let state = load_payer_state(conn, lead_id)
        .await
        .map_err(|error| database_error(error, "load contract payer state"))?;
    let reasons = state.agency_gate(client_signed);
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(gate_response(&reasons))
    }
}

/// One document of an electronic signature request.
pub(crate) struct SigningDocument {
    pub template: Option<String>,
    pub art: String,
    pub lead_id: Option<Uuid>,
    pub order_id: Option<Uuid>,
}

/// Gate for an electronic signature request in which GMED signs a lead's
/// framework contract or order. The client signs first in the same request
/// (provider sequence), so only the declaration is checked. The payer's cost
/// assumption declaration never travels in one package with these documents
/// (`SignerPolicy::combine`, QA 2026-10-31): it is signed before.
pub(crate) async fn check_signature_request(
    db: &gmed_db::DbPool,
    documents: &[SigningDocument],
    signer_roles: &[&str],
) -> Result<(), Response> {
    if !signer_roles.contains(&"agency") {
        return Ok(());
    }
    let countersigned: Vec<&SigningDocument> = documents
        .iter()
        .filter(|document| {
            matches!(
                document.template.as_deref(),
                Some("framework_contract" | "single_order")
            ) || matches!(document.art.as_str(), "framework_contract" | "single_order")
        })
        .collect();
    if countersigned.is_empty() {
        return Ok(());
    }
    let lead_ids: Vec<Uuid> = countersigned.iter().filter_map(|d| d.lead_id).collect();
    let order_ids: Vec<Uuid> = countersigned.iter().filter_map(|d| d.order_id).collect();
    let mut conn = db
        .acquire()
        .await
        .map_err(|error| database_error(error, "acquire signature gate"))?;
    let leads: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT l.id FROM leads l
           WHERE l.converted_patient_id IS NULL
             AND (l.id = ANY($1)
                  OR l.id IN (SELECT o.source_lead_id FROM orders o WHERE o.id = ANY($2)))"#,
    )
    .bind(&lead_ids)
    .bind(&order_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| database_error(error, "load signature leads"))?;
    for lead_id in leads {
        let state = load_payer_state(&mut conn, lead_id)
            .await
            .map_err(|error| database_error(error, "load signature payer state"))?;
        let reasons = state.agency_gate(true);
        if !reasons.is_empty() {
            return Err(gate_response(&reasons));
        }
    }
    Ok(())
}

// ----------------------------------------------------------------------------
// Kostenübernahmeerklärung
// ----------------------------------------------------------------------------

/// The third-party payer a Kostenübernahmeerklärung of a lead names.
pub(crate) struct CostAssumptionPayer {
    /// First and last name, or the name of the organisation.
    pub name: String,
    /// A person's date of birth; an organisation has none.
    pub date_of_birth: Option<NaiveDate>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Stored on the document under [`PAYER_IDENTITY_BINDING_KEY`].
    pub identity_version: String,
}

/// 422 `payer_is_representative`: the minor's parent or legal representative
/// pays and signs as the contracting party; no document of a third-party
/// payer (Kostenübernahmeerklärung, the payer's copy of the estimate, the
/// payer's self-disclosure) is made for that parent.
pub(crate) fn payer_is_representative() -> Response {
    error(
        StatusCode::UNPROCESSABLE_ENTITY,
        "payer_is_representative",
        "A parent or legal representative of the minor pays as the contracting party; \
         no cost assumption declaration is made",
    )
}

/// Whether the minor's parent or legal representative pays for the lead (or
/// the open lead of `order_id`): named as such, or a third-party row of before
/// that names one of the representatives. `false` when no open lead is
/// involved.
pub(crate) async fn representative_pays(
    conn: &mut PgConnection,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let lead_id = match (lead_id, order_id) {
        (Some(lead_id), _) => Some(lead_id),
        (None, Some(order_id)) => open_lead_of_order(conn, order_id).await?,
        (None, None) => None,
    };
    let Some(lead_id) = lead_id else {
        return Ok(false);
    };
    let state = load_payer_state(conn, lead_id).await?;
    Ok(state.paying_parent
        || state
            .declaration
            .as_ref()
            .is_some_and(Declaration::is_representative))
}

/// For a document of a lead (or of a lead's order): `Ok(None)` when no lead
/// is involved, `Err` with a 422 when the lead has no third-party payer or
/// the minor's parent pays ([`payer_is_representative`]).
pub(crate) async fn cost_assumption_payer(
    db: &gmed_db::DbPool,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Option<CostAssumptionPayer>, Response> {
    let mut conn = db
        .acquire()
        .await
        .map_err(|error| database_error(error, "acquire cost assumption payer"))?;
    let lead_id = match (lead_id, order_id) {
        (Some(lead_id), _) => Some(lead_id),
        (None, Some(order_id)) => open_lead_of_order(&mut conn, order_id)
            .await
            .map_err(|error| database_error(error, "load cost assumption lead"))?,
        (None, None) => None,
    };
    let Some(lead_id) = lead_id else {
        return Ok(None);
    };
    let state = load_payer_state(&mut conn, lead_id)
        .await
        .map_err(|error| database_error(error, "load cost assumption payer"))?;
    // A minor's paying parent is the contracting party, never a
    // Kostenübernehmer (owner decision 2026-10-19).
    if state.paying_parent
        || state
            .declaration
            .as_ref()
            .is_some_and(Declaration::is_representative)
    {
        return Err(payer_is_representative());
    }
    let third_party = state
        .declaration
        .as_ref()
        .filter(|declaration| declaration.is_third_party());
    let (Some(declaration), Some(changed_at)) = (third_party, state.identity_changed_at) else {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "payer_declaration_not_third_party",
                "message": "The payer declaration names no third-party payer",
            })),
        )
            .into_response());
    };
    // The payer's papers name the organisation in full, as its invoice does
    // (QA 2026-11-01, Y1 bug 2).
    let legal_form = payer_legal_form(&mut conn, lead_id)
        .await
        .map_err(|error| database_error(error, "load the payer's legal form"))?;
    Ok(Some(CostAssumptionPayer {
        name: declaration
            .payer_full_name(legal_form.as_deref())
            .unwrap_or_default(),
        date_of_birth: declaration.date_of_birth,
        address_supplement: declaration.address_supplement.clone(),
        street: declaration.street.clone(),
        zip: declaration.zip.clone(),
        city: declaration.city.clone(),
        country: declaration.country.clone(),
        email: declaration.email.clone(),
        phone: declaration.phone.clone(),
        identity_version: identity_version(changed_at),
    }))
}

// ----------------------------------------------------------------------------
// Conversion, prospect and purge
// ----------------------------------------------------------------------------

/// Copies the lead's citizenships to the patient (prospect creation and
/// conversion). An existing patient keeps its citizenships and gains the
/// lead's; `nationality` keeps the first citizenship for older readers. On
/// conversion the declaration is linked to the patient and summarized in
/// `legal_status.payer_declaration`.
pub(crate) async fn carry_over_to_patient(
    tx: &mut PgConnection,
    lead_id: Uuid,
    patient_id: Uuid,
    converted: bool,
) -> Result<(), sqlx::Error> {
    // The patient record made from this lead (prospect or new patient) takes
    // the lead's list; an existing patient keeps its own and gains the lead's.
    sqlx::query(
        r#"UPDATE patients p
           SET citizenships = target.citizenships,
               nationality = COALESCE(target.citizenships[1], p.nationality),
               updated_at = now()
           FROM (
               SELECT CASE
                          WHEN patient.source_lead_id = lead.id THEN lead.citizenships
                          ELSE ARRAY(
                              SELECT code FROM (
                                  SELECT code, min(position) AS position FROM (
                                      SELECT c.code, c.ord AS position
                                      FROM unnest(patient.citizenships) WITH ORDINALITY AS c(code, ord)
                                      UNION ALL
                                      SELECT c.code, 100 + c.ord
                                      FROM unnest(lead.citizenships) WITH ORDINALITY AS c(code, ord)
                                  ) codes GROUP BY code
                              ) ordered ORDER BY position
                          )
                      END AS citizenships
               FROM patients patient, leads lead
               WHERE patient.id = $2 AND lead.id = $1
                 AND cardinality(lead.citizenships) > 0
           ) target
           WHERE p.id = $2
             AND p.citizenships IS DISTINCT FROM target.citizenships"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .execute(&mut *tx)
    .await?;
    if !converted {
        return Ok(());
    }
    // A paying representative's name is the representative's row, never
    // copied onto the declaration (owner decision 2026-10-19). Where the
    // invoice goes is the lead's invoice recipient (section 7 as derived
    // when the declaration is read), never the history in its columns.
    let declaration = load_declaration(&mut *tx, lead_id).await?;
    let invoice_to = declaration
        .as_ref()
        .and_then(|declaration| declaration.invoice_to.clone());
    let representative_name = match declaration {
        Some(declaration) if declaration.is_representative() => {
            let representation = lead_representatives::load(&mut *tx, lead_id)
                .await?
                .unwrap_or_default()
                .representation;
            declaration
                .with_representative(&representation)
                .payer_name()
        }
        _ => None,
    };
    sqlx::query(
        r#"WITH linked AS (
               UPDATE lead_payer_declarations
               SET patient_id = $2, updated_at = now()
               WHERE lead_id = $1
               RETURNING payer_kind, acts_on_own_account, source_of_funds,
                         COALESCE(
                             NULLIF(btrim(organisation_name), ''),
                             NULLIF(btrim(concat_ws(' ', first_name, last_name)), '')
                         ) AS payer_name
           )
           UPDATE patients p
           SET legal_status = jsonb_set(
                   COALESCE(p.legal_status, '{}'::jsonb),
                   '{payer_declaration}',
                   jsonb_build_object(
                       'lead_id', $1,
                       'payer_kind', linked.payer_kind,
                       'acts_on_own_account', linked.acts_on_own_account,
                       'source_of_funds', linked.source_of_funds,
                       'payer_name', COALESCE(linked.payer_name, $3),
                       'invoice_to', $4::text,
                       'cost_assumption_document_id', (
                           SELECT d.id FROM documents d
                           WHERE d.generated_template_id = 'cost_coverage_declaration'
                             AND d.signed_at IS NOT NULL
                             AND d.file_deleted_at IS NULL
                             AND (d.lead_id = $1
                                  OR d.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = $1))
                           ORDER BY d.signed_at DESC LIMIT 1)
                   ),
                   true),
               updated_at = now()
           FROM linked
           WHERE p.id = $2"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .bind(representative_name)
    .bind(invoice_to)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Sets the lead's citizenships — the one source — and removes the legacy
/// `wizard_state.registration_country`, so an emptied list never brings an
/// old value back as a fallback. Returns the previous value.
pub(crate) async fn set_lead_citizenships(
    tx: &mut PgConnection,
    lead_id: Uuid,
    citizenships: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    let previous: Vec<String> =
        sqlx::query_scalar("SELECT citizenships FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .fetch_optional(&mut *tx)
            .await?
            .unwrap_or_default();
    sqlx::query(
        r#"UPDATE leads
           SET citizenships = $2,
               wizard_state = COALESCE(wizard_state, '{}'::jsonb) - 'registration_country',
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(citizenships)
    .execute(&mut *tx)
    .await?;
    Ok(previous)
}

// ----------------------------------------------------------------------------
// Handlers
// ----------------------------------------------------------------------------

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"error": code, "message": message}))).into_response()
}

/// Read access: roles that work the lead (leads.edit) and the CEO Assistant
/// (read-only). The concierge sees only the service grid of leads. The same
/// roles read the lead's own GwG statements from the cabinet.
pub(crate) fn may_view(auth: &AuthUser) -> bool {
    auth.can(Capability::LeadsEdit) || auth.role == Role::CeoAssistant
}

async fn get_payer_declaration(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !may_view(&auth) {
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Insufficient permissions",
        );
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => return database_error(error, "acquire payer declaration"),
    };
    match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM leads WHERE id = $1)")
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await
    {
        Ok(true) => {}
        Ok(false) => return error(StatusCode::NOT_FOUND, "not_found", "Lead not found"),
        Err(error) => return database_error(error, "load payer declaration lead"),
    }
    let mut payer = match load_payer_state(&mut conn, lead_id).await {
        Ok(payer) => payer,
        Err(error) => return database_error(error, "load payer declaration"),
    };
    // Before a payer is named the same rule says whether the source of funds
    // is asked (QA 2026-11-10, C-F3): the form asked for it while staff were
    // still choosing who pays, although the enhanced check required nothing.
    // Only here: the readiness of the leads list needs no answer without a
    // declaration (`load_payer_state` stays one round trip for it).
    if payer.declaration.is_none() {
        match super::lead_enhanced_check::enhanced_check_triggers(&mut conn, lead_id).await {
            Ok(check) => payer.funds_optional = !check.required,
            Err(error) => {
                return database_error(error, "load payer declaration enhanced check");
            }
        }
    }
    // Section 7 as the lead's invoice recipient says it (the readiness of the
    // leads list does not need it, so `load_payer_state` leaves it out).
    if let Some(declaration) = payer.declaration.as_mut()
        && let Err(error) = crate::routes::lead_invoice_recipient::fill_section_seven(
            &mut conn,
            lead_id,
            declaration,
        )
        .await
    {
        return database_error(error, "load invoice recipient");
    }
    let representation = match lead_representatives::load(&mut conn, lead_id).await {
        Ok(loaded) => loaded.unwrap_or_default().representation,
        Err(error) => return database_error(error, "load payer declaration representatives"),
    };
    let package = match crate::routes::lead_payer_package::status_summary(&mut conn, lead_id).await
    {
        Ok(package) => package,
        Err(error) => return database_error(error, "load payer signature package"),
    };
    let mut payload = payer.payload();
    // The effective source of funds per person with its author and proofs
    // (one source per person, owner decision 2026-10-23): the AML form shows
    // and edits it from here.
    payload["funds"] = match super::lead_funds::load_lead_funds(&mut conn, lead_id).await {
        Ok(funds) => funds
            .as_ref()
            .map(super::lead_funds::LeadFunds::to_json)
            .unwrap_or(Value::Null),
        Err(error) => return database_error(error, "load payer declaration funds"),
    };
    let required = json!(contact_consent_required(
        payer.declaration.as_ref(),
        &representation
    ));
    // The consent to pass the cost estimate on is asked of the same people
    // as the consent to contact the payer (phase 3b).
    payload["status"]["contact_consent_required"] = required.clone();
    payload["status"]["cost_estimate_consent_required"] = required.clone();
    payload["status"]["payer_package"] = package;
    payload["status"]["identification"] =
        match identification_status(&mut conn, lead_id, &payer).await {
            Ok(value) => value,
            Err(error) => return database_error(error, "load payer identification"),
        };
    // Who may be named as paying representative, and who is (owner decision
    // 2026-10-19): the minor's current parents or legal representatives with
    // their data as the representative block holds them.
    payload["status"]["minor"] = json!(representation.minor);
    payload["status"]["representatives"] = json!(
        representation
            .representatives
            .iter()
            .filter(|person| representation.minor && person.slot.is_some())
            .map(|person| representative_json(person, &representation))
            .collect::<Vec<_>>()
    );
    payload["status"]["payer_representative"] = payer
        .declaration
        .as_ref()
        .and_then(|declaration| {
            lead_representatives::payer_same_person(&representation, Some(declaration))
        })
        .and_then(|id| representation.find(id))
        .map(|person| representative_json(person, &representation))
        .unwrap_or(Value::Null);
    if payload["declaration"].is_object() {
        payload["declaration"]["contact_consent_required"] = required.clone();
        payload["declaration"]["cost_estimate_consent_required"] = required;
        // How the client gave the two payer consents staff recorded (owner
        // 2026-10-30): the wizard shows «Записал сотрудник · …».
        match consent_recorded_ways(&mut conn, lead_id).await {
            Ok(ways) => {
                for (key, value) in ways {
                    payload["declaration"][key] = value;
                }
            }
            Err(error) => return database_error(error, "load payer consent ways"),
        }
        // An organisation's legal form and register number (the organisation
        // mask; staff enter them since 2026-10-22), locked once the payer
        // submitted its own answers through the payer link.
        let (organisation, _) = match crate::risk::cabinet::payer_extras(&mut conn, lead_id).await {
            Ok(extras) => extras,
            Err(error) => return database_error(error, "load payer organisation details"),
        };
        let locked = match payer_statement_submitted(&mut conn, lead_id).await {
            Ok(locked) => locked,
            Err(error) => return database_error(error, "load payer statement"),
        };
        for key in ["organisation_legal_form", "organisation_register_number"] {
            payload["declaration"][key] = organisation[key].clone();
        }
        payload["declaration"]["organisation_details_locked"] = json!(locked);
        // Who gave the payment route of section 8: the payer (its link),
        // staff (the wizard) or the lead (the cabinet); null without one.
        let entered_by = match payment_route_entered_by(&mut conn, lead_id).await {
            Ok(entered_by) => entered_by,
            Err(error) => return database_error(error, "load payment route source"),
        };
        payload["declaration"]["payment_route_source"] = json!(
            payer
                .declaration
                .as_ref()
                .and_then(|declaration| payment_route_source(declaration, entered_by.as_deref()))
        );
    }
    Json(payload).into_response()
}

/// A representative of the minor as the payer section shows it: the full
/// name, the date of birth, the structured address and the citizenships,
/// read-only (they are edited in the representative block).
fn representative_json(
    person: &lead_representatives::Representative,
    representation: &lead_representatives::Representation,
) -> Value {
    json!({
        "id": person.id,
        "slot": person.slot,
        "relation": person.relation,
        "guardian": person.is_guardian_of_minor(representation.answers.custody()),
        "name": person.name(),
        "first_name": person.first_name,
        "last_name": person.last_name,
        "date_of_birth": person.date_of_birth.map(|date| date.format("%Y-%m-%d").to_string()),
        "address_supplement": person.extras.address_supplement,
        "street": person.extras.street,
        "zip": person.extras.zip,
        "city": person.extras.city,
        "country": person.extras.country,
        "citizenships": person.extras.citizenships,
        "email": person.email,
        "phone": person.phone,
    })
}

/// Whether the lead's consent that GMED passes the contact on to the payer
/// is needed (`contact_consent_required` of the staff JSON, QA 2026-10-06):
/// not when a representative of the minor pays
/// ([`lead_representatives::payer_same_person`]) — that parent is the
/// contracting party; otherwise it is.
pub(crate) fn contact_consent_required(
    declaration: Option<&Declaration>,
    representation: &lead_representatives::Representation,
) -> bool {
    // Any paying parent of the minor, with or without a login of the own, is
    // the contracting party (owner decision 2026-10-19): nobody else to
    // contact or to pass the cost estimate on to.
    lead_representatives::payer_same_person(representation, declaration).is_none()
}

async fn save_payer_declaration(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<DeclarationInput>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return database_error(error, "begin payer declaration"),
    };
    let lead = match sqlx::query(
        r#"SELECT converted_patient_id, qualification_status, prospect_patient_id
           FROM leads WHERE id = $1 FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found", "Lead not found"),
        Err(error) => return database_error(error, "lock payer declaration lead"),
    };
    if lead
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .unwrap_or_default()
        .is_some()
    {
        return error(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted; its payer declaration belongs to the patient record",
        );
    }
    if lead
        .try_get::<String, _>("qualification_status")
        .unwrap_or_default()
        == "deleted"
    {
        return error(StatusCode::CONFLICT, "lead_deleted", "The lead is deleted");
    }
    // The stored declaration first: it supplies what the body leaves out.
    let previous = match load_payer_state(&mut tx, lead_id).await {
        Ok(payer) => payer.declaration,
        Err(error) => return database_error(error, "load previous payer declaration"),
    };
    let mut declaration =
        match declaration_from_input(&body, previous.as_ref(), crate::app_time::today()) {
            Ok(declaration) => declaration,
            Err(code) => {
                // Field-level: the staff form marks the field the code names
                // (`phone` for `payer_phone_invalid`).
                let field = portal_field_of(code)
                    .strip_prefix("payer_")
                    .unwrap_or("payer");
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({
                        "error": code,
                        "field": field,
                        "message": "Invalid payer declaration",
                    })),
                )
                    .into_response();
            }
        };
    // A minor does not pay himself; a paying parent is the representative,
    // never a third party (owner decision 2026-10-19).
    let representation = match lead_representatives::load(&mut tx, lead_id).await {
        Ok(loaded) => loaded.unwrap_or_default().representation,
        Err(error) => return database_error(error, "load payer representatives"),
    };
    let given_birth_date = declaration.date_of_birth;
    if let Err(code) = fit_to_representation(&mut declaration, &representation, previous.as_ref()) {
        let message = match code {
            "payer_self_minor" => {
                "A minor does not pay: a parent or legal representative, or a third party pays"
            }
            "payer_representative_not_minor" => {
                "Only a minor's parent or legal representative can be named as paying representative"
            }
            _ => "Choose a current parent or legal representative of the minor",
        };
        return error(StatusCode::UNPROCESSABLE_ENTITY, code, message);
    }
    if let Err(error) = fill_paying_parent_birth_date(
        &mut tx,
        lead_id,
        &representation,
        &declaration,
        given_birth_date,
        auth.user_id,
    )
    .await
    {
        return database_error(error, "fill the paying parent's birth date");
    }
    // The staff form states the own-account answer once someone chose it; a
    // left-out key keeps what is stored (an unanswered question included).
    declaration.own_account_answered = body.acts_on_own_account.is_some()
        || previous
            .as_ref()
            .is_some_and(|previous| previous.own_account_answered);
    // Only the lead gives or removes the consent to contact the payer and the
    // consent to pass the cost estimate on to the payer: staff keep both as
    // long as the same third party pays.
    declaration.keep_patient_consents(previous.as_ref());
    // The payer's own link informs the payer (Art. 14 notice in the
    // invitation, phase 3a), a paying parent by acknowledging the notice in
    // the cabinet: a staff form that does not tick the checkbox — an older
    // client above all — keeps that record for the same payer.
    if declaration.is_third_party()
        && declaration.payer_informed_at.is_none()
        && let Some(previous) = previous.as_ref().filter(|previous| {
            previous.is_third_party()
                && previous.payer_informed_at.is_some()
                && previous.same_payer(&declaration)
        })
    {
        match crate::routes::lead_payer_link::link_sent_for(
            &mut tx,
            lead_id,
            &declaration.payer_key(),
        )
        .await
        {
            Ok(true) => {
                declaration.payer_informed_at = previous.payer_informed_at;
                declaration.payer_informed_by = previous.payer_informed_by;
                declaration.payer_informed_via = previous.payer_informed_via.clone();
            }
            Ok(false) => {}
            Err(error) => return database_error(error, "load payer link e-mails"),
        }
    }
    if let Some(document_id) = declaration.source_of_funds_document_id {
        let prospect: Option<Uuid> = lead.try_get("prospect_patient_id").unwrap_or_default();
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM documents
                   WHERE id = $1 AND file_deleted_at IS NULL AND status <> 'archived'
                     AND (lead_id = $2 OR ($3::uuid IS NOT NULL AND patient_id = $3)))"#,
        )
        .bind(document_id)
        .bind(lead_id)
        .bind(prospect)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(true) => {}
            Ok(false) => {
                return error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "source_of_funds_document_invalid",
                    "The evidence document does not belong to this lead",
                );
            }
            Err(error) => return database_error(error, "validate source of funds document"),
        }
    }
    if body.payer_informed && declaration.is_third_party() {
        // The first confirmation keeps its time and author — or that the
        // payer acknowledged the notice in its own link, which has no author.
        let earlier = previous
            .as_ref()
            .filter(|previous| previous.same_payer(&declaration))
            .filter(|previous| {
                previous.payer_informed_by.is_some()
                    || previous.payer_informed_via.as_deref() == Some(INFORMED_VIA_LINK)
            })
            .and_then(|previous| {
                previous.payer_informed_at.map(|at| {
                    (
                        at,
                        previous.payer_informed_by,
                        previous.payer_informed_via.clone(),
                    )
                })
            });
        let (at, by, via) = match earlier {
            Some(earlier) => earlier,
            None => match crate::routes::lead_portal_intake::portal_update_time(&mut tx).await {
                Ok(at) => (at, Some(auth.user_id), None),
                Err(error) => return database_error(error, "read payer confirmation time"),
            },
        };
        declaration.payer_informed_at = Some(at);
        declaration.payer_informed_by = by;
        declaration.payer_informed_via = via;
    }
    let identity_changed = previous
        .as_ref()
        .is_none_or(|previous| !previous.same_identity(&declaration));
    let contracting_before =
        match super::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return database_error(error, "load contracting parents"),
        };
    if previous.as_ref() == Some(&declaration) {
        // Only the organisation's legal form or register number may have
        // changed: they live beside the declaration.
        let mask = match save_staff_organisation_mask(&mut tx, lead_id, &body).await {
            Ok(Ok(changed)) => changed,
            Ok(Err(response)) => return response,
            Err(error) => return database_error(error, "save payer organisation details"),
        };
        if mask.is_empty() {
            drop(tx);
            return get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await;
        }
        let mut event = audit::domain_event(
            "update_lead_payer_declaration",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            Value::Null,
        );
        event.context = json!({
            "changed_fields": mask,
            "lead_id": lead_id,
            "payer_kind": declaration.payer_kind,
            "identity_changed": false,
        });
        if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
            return database_error(error, "audit payer organisation details");
        }
        if let Err(error) = tx.commit().await {
            return database_error(error, "commit payer organisation details");
        }
        crate::realtime::publish_lead_event(
            &state,
            Some(auth.user_id),
            "lead.updated",
            lead_id,
            json!({ "payer_declaration_updated": true }),
        )
        .await;
        return get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await;
    }
    if let Err(error) = store_declaration(
        &mut tx,
        lead_id,
        &declaration,
        Some(auth.user_id),
        identity_changed,
    )
    .await
    {
        return database_error(error, "save payer declaration");
    }
    if let Err(error) =
        record_payer_person_change(&mut tx, lead_id, previous.as_ref(), &declaration).await
    {
        return database_error(error, "record payer person change");
    }
    // Another payer or another e-mail address: the payer's link stops
    // working, and another payer's answers go — with a link payer's
    // payment route when only the address changed.
    if let Err(error) = crate::routes::lead_payer_link::payer_changed_in_tx(
        &mut tx,
        lead_id,
        previous.as_ref(),
        &mut declaration,
        Some(auth.user_id),
    )
    .await
    {
        return database_error(error, "reset payer link");
    }
    // After the reset: another payer's mask is gone, the new one is staff's.
    let mask_changed = match save_staff_organisation_mask(&mut tx, lead_id, &body).await {
        Ok(Ok(changed)) => changed,
        Ok(Err(response)) => return response,
        Err(error) => return database_error(error, "save payer organisation details"),
    };
    let mut changed_fields = changed_json_fields(
        &previous
            .as_ref()
            .map(Declaration::to_json)
            .unwrap_or(Value::Null),
        &declaration.to_json(),
    );
    changed_fields.extend(mask_changed.iter().map(|key| key.to_string()));
    let mut event = audit::domain_event(
        "update_lead_payer_declaration",
        Some(auth.user_id),
        "lead",
        Some(lead_id),
        Value::Null,
    );
    event.context = json!({
        "changed_fields": changed_fields,
        "lead_id": lead_id,
        "payer_kind": declaration.payer_kind,
        "identity_changed": identity_changed,
        // Who wrote the patient's funds (`staff` after a correction in the
        // AML form, owner decision 2026-10-23).
        "self_funds_entered_by": declaration.self_funds_entered_by,
        "missing": declaration.missing().iter().map(|reason| reason.code()).collect::<Vec<_>>(),
    });
    if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
        return database_error(error, "audit payer declaration");
    }
    if let Err(error) = sync_order_payers(&mut tx, lead_id, &declaration, Some(auth.user_id)).await
    {
        return database_error(error, "sync order payer");
    }
    if let Err(error) = crate::routes::lead_invoice_recipient::follow_staff_payer(
        &mut tx,
        lead_id,
        &declaration,
        auth.user_id,
    )
    .await
    {
        return database_error(error, "follow payer with invoice recipient");
    }
    if let Err(error) = outdate_framework_for_contracting_parents(
        &mut tx,
        lead_id,
        &contracting_before,
        Some(auth.user_id),
    )
    .await
    {
        return database_error(error, "outdate framework contract");
    }
    if let Err(error) = tx.commit().await {
        return database_error(error, "commit payer declaration");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.updated",
        lead_id,
        json!({ "payer_declaration_updated": true }),
    )
    .await;
    get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await
}

/// `POST /leads/{id}/payer-declaration/payment-route` (leads.edit, owner
/// 2026-10-26): staff enter or correct a third-party payer's payment route
/// (section 8) with the keys, the validation and the dependent clearing of
/// the payer link ([`PortalBillingPatch`], [`apply_payment_route_patch`]); a
/// left-out key keeps its value, `null` or `""` clears it. The route is
/// staff's from then on: it counts for the risk at once, also while the
/// payer's own statement is a draft (the link's route marker goes), until the
/// payer answers section 8 again through its link — the last writer wins.
/// Audited with the changed field names only; answers the payer declaration
/// as `GET` does.
async fn save_staff_payment_route(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let patch = match PortalBillingPatch::parse(&body) {
        Ok(patch) => patch,
        Err(error) => return staff_route_error(error),
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return database_error(error, "begin staff payment route"),
    };
    let lead = match sqlx::query(
        "SELECT converted_patient_id, qualification_status FROM leads WHERE id = $1 FOR UPDATE",
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found", "Lead not found"),
        Err(error) => return database_error(error, "lock staff payment route lead"),
    };
    if lead
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .unwrap_or_default()
        .is_some()
    {
        return error(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted; its payer declaration belongs to the patient record",
        );
    }
    if lead
        .try_get::<String, _>("qualification_status")
        .unwrap_or_default()
        == "deleted"
    {
        return error(StatusCode::CONFLICT, "lead_deleted", "The lead is deleted");
    }
    let current = match load_declaration(&mut tx, lead_id).await {
        Ok(current) => current,
        Err(error) => return database_error(error, "load staff payment route declaration"),
    };
    // Only a third party's route is staff's to enter: the patient or the
    // paying parent answer it in the cabinet, until the form is sent and the
    // cabinet takes no answer (moved to self-pay then, nobody could enter it:
    // QA 2026-11-01, Z2 BUG-2).
    let form_sent: bool =
        match sqlx::query_scalar("SELECT portal_submitted_at IS NOT NULL FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(sent) => sent,
            Err(error) => return database_error(error, "load staff payment route form"),
        };
    let Some(current) = current.filter(|current| form_sent || current.is_third_party()) else {
        return error(
            StatusCode::CONFLICT,
            "payer_not_third_party",
            "Staff enter the payment route of a third-party payer or of a sent form only",
        );
    };
    let (next, changed) = match apply_payment_route_patch(&current, &patch) {
        Ok(applied) => applied,
        Err(error) => return staff_route_error(error),
    };
    if changed.is_empty() {
        drop(tx);
        return get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await;
    }
    if let Err(error) = store_declaration(&mut tx, lead_id, &next, Some(auth.user_id), false).await
    {
        return database_error(error, "save staff payment route");
    }
    if let Err(error) = set_payment_route_entered_by(&mut tx, lead_id, ROUTE_ENTERED_BY_STAFF).await
    {
        return database_error(error, "mark staff payment route");
    }
    // The route is no longer the one the payer's link wrote: its triggers
    // (T8, T9) count at once, the payer's statement sent or not.
    if let Err(error) = sqlx::query(
        "UPDATE lead_payer_statements SET payment_route_marker = NULL WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(&mut *tx)
    .await
    {
        return database_error(error, "clear payer link route marker");
    }
    let event = audit::domain_event(
        "lead_payer_payment_route_updated_by_staff",
        Some(auth.user_id),
        "lead",
        Some(lead_id),
        json!({ "fields": changed, "lead_id": lead_id }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
        return database_error(error, "audit staff payment route");
    }
    if let Err(error) = crate::risk::store::reassess(
        &mut tx,
        lead_id,
        crate::risk::store::Cause::Staff,
        Some(auth.user_id),
    )
    .await
    {
        return database_error(error, "reassess risk after staff payment route");
    }
    if let Err(error) = tx.commit().await {
        return database_error(error, "commit staff payment route");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.updated",
        lead_id,
        json!({ "payer_declaration_updated": true }),
    )
    .await;
    get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await
}

/// A refused staff route: 422 `invalid_field` naming the field, as the
/// payer link answers.
fn staff_route_error(failure: PortalBillingError) -> Response {
    match failure {
        PortalBillingError::Invalid { field, message } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": "invalid_field", "field": field, "message": message })),
        )
            .into_response(),
        PortalBillingError::Database(failure) => database_error(failure, "staff payment route"),
        PortalBillingError::RouteByPayer | PortalBillingError::NotDeclared => error(
            StatusCode::CONFLICT,
            "payer_not_third_party",
            "Staff enter the payment route of a third-party payer only",
        ),
    }
}

/// Whether the payer sent its own answers through the payer link: the
/// organisation's legal form and register number are then the payer's, and
/// staff no longer write them (owner decision 2026-10-22).
async fn payer_statement_submitted(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM lead_payer_statements
                       WHERE lead_id = $1 AND submitted_at IS NOT NULL)",
    )
    .bind(lead_id)
    .fetch_one(conn)
    .await
}

/// The organisation's legal form and register number a staff body sends,
/// stored in the organisation mask (the same columns and length limits as
/// the cabinet's: 100 and 60 characters). Left-out keys keep the stored
/// values; a person or a self-payer has no mask; nothing is written once the
/// payer submitted its own answers. `Ok(Err(_))` is a field-level 422.
async fn save_staff_organisation_mask(
    conn: &mut PgConnection,
    lead_id: Uuid,
    body: &DeclarationInput,
) -> Result<Result<Vec<&'static str>, Response>, sqlx::Error> {
    let mut mask = serde_json::Map::new();
    for (key, value) in [
        ("organisation_legal_form", &body.organisation_legal_form),
        (
            "organisation_register_number",
            &body.organisation_register_number,
        ),
    ] {
        if let Some(value) = value {
            mask.insert(
                key.to_string(),
                value.clone().map(Value::String).unwrap_or(Value::Null),
            );
        }
    }
    if mask.is_empty() || payer_statement_submitted(&mut *conn, lead_id).await? {
        return Ok(Ok(Vec::new()));
    }
    Ok(
        crate::risk::cabinet::save_organisation_mask(conn, lead_id, &mask)
            .await?
            .map_err(|error| error.into_response()),
    )
}

/// The payer organisation's legal form: what the payer stated on its link,
/// else staff's entry in the organisation mask.
pub(crate) async fn payer_legal_form(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(NULLIF(btrim(s.legal_form), ''),
                           NULLIF(btrim(d.organisation_legal_form), ''))
           FROM lead_payer_declarations d
           LEFT JOIN lead_payer_statements s ON s.lead_id = d.lead_id
           WHERE d.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(conn)
    .await
    .map(Option::flatten)
}

/// The organisation's name with its legal form, unless staff typed it into
/// the name too.
pub(crate) fn organisation_full_name(name: String, legal_form: Option<&str>) -> String {
    let Some(legal_form) = legal_form.map(str::trim).filter(|form| !form.is_empty()) else {
        return name;
    };
    let names_it = name
        .to_lowercase()
        .split_whitespace()
        .any(|word| word == legal_form.to_lowercase());
    if names_it || name.to_lowercase().ends_with(&legal_form.to_lowercase()) {
        name
    } else {
        format!("{name} {legal_form}")
    }
}

/// Writes the declaration of a lead. `identity_changed` dates the payer
/// named in a cost assumption document (see `identity_changed_at`). `actor`
/// is `None` for the payer's own link (no login).
async fn store_declaration(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
    actor: Option<Uuid>,
    identity_changed: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, payer_kind, acts_on_own_account, beneficial_owner_name,
               beneficial_owner_note, source_of_funds, source_of_funds_description,
               source_of_funds_document_id, first_name, last_name, date_of_birth,
               place_of_birth, address_supplement, street, zip, city, country, citizenships, relationship,
               email, phone, payer_informed_at, payer_informed_by,
               identity_changed_at, created_by, updated_by, own_account_answered,
               payer_type, organisation_name, relationship_kind, contact_consent_at,
               invoice_vat_id, invoice_tax_number,
               payment_method, payment_method_details, account_country, account_holder,
               bank_name, via_third_party, via_third_party_details, identity_adopted_at,
               identity_adopted_key, cost_estimate_consent_at, self_funds_source,
               self_funds_description, payer_funds_source_stated,
               payer_funds_description_stated, messenger, payer_representative_id,
               self_funds_entered_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $49, $13, $14, $15,
                   $16, $17, $18, $19, $20, $23, $24, clock_timestamp(), $21, $21, $25,
                   $26, $27, $28, $29, $30, $31, $32, $33, $34, $35, $36, $37, $38, $39,
                   $40, $41, $42, $43, $44, $45, $46, $47, $48)
           ON CONFLICT (lead_id) DO UPDATE SET
               payer_kind = EXCLUDED.payer_kind,
               payer_representative_id = EXCLUDED.payer_representative_id,
               payer_type = EXCLUDED.payer_type,
               organisation_name = EXCLUDED.organisation_name,
               relationship_kind = EXCLUDED.relationship_kind,
               contact_consent_at = EXCLUDED.contact_consent_at,
               cost_estimate_consent_at = EXCLUDED.cost_estimate_consent_at,
               -- How a consent was given goes with the consent (QA 2026-11-01, Z2).
               contact_consent_recorded_how = CASE WHEN EXCLUDED.contact_consent_at IS NULL
                   THEN NULL ELSE lead_payer_declarations.contact_consent_recorded_how END,
               contact_consent_recorded_note = CASE WHEN EXCLUDED.contact_consent_at IS NULL
                   THEN NULL ELSE lead_payer_declarations.contact_consent_recorded_note END,
               cost_estimate_consent_recorded_how = CASE WHEN EXCLUDED.cost_estimate_consent_at IS NULL
                   THEN NULL ELSE lead_payer_declarations.cost_estimate_consent_recorded_how END,
               cost_estimate_consent_recorded_note = CASE WHEN EXCLUDED.cost_estimate_consent_at IS NULL
                   THEN NULL ELSE lead_payer_declarations.cost_estimate_consent_recorded_note END,
               acts_on_own_account = EXCLUDED.acts_on_own_account,
               own_account_answered = EXCLUDED.own_account_answered,
               beneficial_owner_name = EXCLUDED.beneficial_owner_name,
               beneficial_owner_note = EXCLUDED.beneficial_owner_note,
               source_of_funds = EXCLUDED.source_of_funds,
               source_of_funds_description = EXCLUDED.source_of_funds_description,
               source_of_funds_document_id = EXCLUDED.source_of_funds_document_id,
               first_name = EXCLUDED.first_name,
               last_name = EXCLUDED.last_name,
               date_of_birth = EXCLUDED.date_of_birth,
               place_of_birth = EXCLUDED.place_of_birth,
               address_supplement = EXCLUDED.address_supplement,
               street = EXCLUDED.street,
               zip = EXCLUDED.zip,
               city = EXCLUDED.city,
               country = EXCLUDED.country,
               citizenships = EXCLUDED.citizenships,
               relationship = EXCLUDED.relationship,
               email = EXCLUDED.email,
               phone = EXCLUDED.phone,
               payer_informed_at = EXCLUDED.payer_informed_at,
               payer_informed_by = EXCLUDED.payer_informed_by,
               -- Where the record came from goes with it (owner decision
               -- 2026-11-13: the payer's own link).
               payer_informed_via = CASE
                   WHEN EXCLUDED.payer_informed_at
                        IS NOT DISTINCT FROM lead_payer_declarations.payer_informed_at
                   THEN lead_payer_declarations.payer_informed_via ELSE NULL END,
               invoice_vat_id = EXCLUDED.invoice_vat_id,
               invoice_tax_number = EXCLUDED.invoice_tax_number,
               payment_method = EXCLUDED.payment_method,
               payment_method_details = EXCLUDED.payment_method_details,
               account_country = EXCLUDED.account_country,
               account_holder = EXCLUDED.account_holder,
               bank_name = EXCLUDED.bank_name,
               via_third_party = EXCLUDED.via_third_party,
               via_third_party_kind = CASE WHEN EXCLUDED.via_third_party IS TRUE
                   THEN lead_payer_declarations.via_third_party_kind ELSE NULL END,
               via_third_party_details = EXCLUDED.via_third_party_details,
               -- Who gave the route stays while the route stays; a write
               -- that changes it names its author afterwards (the payer
               -- link, staff's route endpoint) or leaves none (the cabinet).
               payment_route_entered_by = CASE
                   WHEN ROW(EXCLUDED.payment_method, EXCLUDED.payment_method_details,
                            EXCLUDED.account_country, EXCLUDED.account_holder,
                            EXCLUDED.bank_name, EXCLUDED.via_third_party,
                            EXCLUDED.via_third_party_details)
                        IS NOT DISTINCT FROM
                        ROW(lead_payer_declarations.payment_method,
                            lead_payer_declarations.payment_method_details,
                            lead_payer_declarations.account_country,
                            lead_payer_declarations.account_holder,
                            lead_payer_declarations.bank_name,
                            lead_payer_declarations.via_third_party,
                            lead_payer_declarations.via_third_party_details)
                   THEN lead_payer_declarations.payment_route_entered_by ELSE NULL END,
               identity_adopted_at = EXCLUDED.identity_adopted_at,
               identity_adopted_key = EXCLUDED.identity_adopted_key,
               self_funds_source = EXCLUDED.self_funds_source,
               self_funds_description = EXCLUDED.self_funds_description,
               self_funds_entered_by = EXCLUDED.self_funds_entered_by,
               payer_funds_source_stated = EXCLUDED.payer_funds_source_stated,
               payer_funds_description_stated = EXCLUDED.payer_funds_description_stated,
               messenger = EXCLUDED.messenger,
               identity_changed_at = CASE WHEN $22 THEN clock_timestamp()
                                          ELSE lead_payer_declarations.identity_changed_at END,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()"#,
    )
    .bind(lead_id)
    .bind(&declaration.payer_kind)
    .bind(declaration.acts_on_own_account)
    .bind(&declaration.beneficial_owner_name)
    .bind(&declaration.beneficial_owner_note)
    .bind(&declaration.source_of_funds)
    .bind(&declaration.source_of_funds_description)
    .bind(declaration.source_of_funds_document_id)
    .bind(&declaration.first_name)
    .bind(&declaration.last_name)
    .bind(declaration.date_of_birth)
    .bind(&declaration.place_of_birth)
    .bind(&declaration.street)
    .bind(&declaration.zip)
    .bind(&declaration.city)
    .bind(&declaration.country)
    .bind(&declaration.citizenships)
    .bind(&declaration.relationship)
    .bind(&declaration.email)
    .bind(&declaration.phone)
    .bind(actor)
    .bind(identity_changed)
    .bind(declaration.payer_informed_at)
    .bind(declaration.payer_informed_by)
    .bind(declaration.own_account_answered)
    .bind(&declaration.payer_type)
    .bind(&declaration.organisation_name)
    .bind(&declaration.relationship_kind)
    .bind(declaration.contact_consent_at)
    .bind(&declaration.invoice_vat_id)
    .bind(&declaration.invoice_tax_number)
    .bind(&declaration.payment_method)
    .bind(&declaration.payment_method_details)
    .bind(&declaration.account_country)
    .bind(&declaration.account_holder)
    .bind(&declaration.bank_name)
    .bind(declaration.via_third_party)
    .bind(&declaration.via_third_party_details)
    .bind(declaration.identity_adopted_at)
    .bind(&declaration.identity_adopted_key)
    .bind(declaration.cost_estimate_consent_at)
    .bind(&declaration.self_funds_source)
    .bind(&declaration.self_funds_description)
    .bind(&declaration.payer_funds_source_stated)
    .bind(&declaration.payer_funds_description_stated)
    .bind(&declaration.messenger)
    .bind(declaration.payer_representative_id)
    .bind(&declaration.self_funds_entered_by)
    .bind(&declaration.address_supplement)
    .execute(conn)
    .await
    .map(|_| ())
}

// ----------------------------------------------------------------------------
// Lead cabinet: the patient states who pays
// ----------------------------------------------------------------------------

/// What the patient (or a parent of a minor) states in the lead cabinet: who
/// pays and, for a third party, who that is (owner request 2026-10-05), and
/// whether the patient acts in the own economic interest (owner spec
/// "Patientenformular", 2026-10-05). The rest of the GwG part of the
/// declaration — source of funds, staff's further details on the beneficial
/// owner, the Art. 14 confirmation — stays with staff and is kept as it is.
/// The data land in the same declaration, so the sanctions screening and the
/// country policy see the payer the moment the cabinet saves it.
///
/// The body is the whole "who pays" answer: a payer field that is left out is
/// cleared. Only the own-interest answer, the contact consent and the
/// messenger number (of the same payer) are kept when their keys are left
/// out.
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortalPayerInput {
    pub(crate) payer_kind: String,
    /// With the kind `representative`: which parent or guardian of the minor
    /// pays (the trusted contact id of the representative).
    pub(crate) payer_representative_id: Option<Uuid>,
    /// Who the third party is; left out means a person (older clients).
    payer_type: Option<String>,
    /// Name of the company, organisation or insurer.
    organisation_name: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
    date_of_birth: Option<String>,
    address_supplement: Option<String>,
    street: Option<String>,
    zip: Option<String>,
    city: Option<String>,
    country: Option<String>,
    #[serde(default)]
    citizenships: Vec<String>,
    relationship_kind: Option<String>,
    /// Only for the kind `other`.
    relationship: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    /// Messenger / WhatsApp number (2026-10-07). Left out (an older
    /// cabinet): the stored number of the same payer stays; `null` or `""`
    /// clears it.
    #[serde(default, deserialize_with = "sent")]
    messenger: Option<Option<String>>,
    /// The checkbox "GMED may contact the payer about the costs and tell
    /// them my name": `true` records the consent with the current time unless
    /// one is recorded for this payer, `false` removes it. Left out: the
    /// stored consent stays.
    contact_consent: Option<bool>,
    /// Staff record that consent for the client (owner 2026-10-30): how the
    /// client gave it (`STAFF_CONSENT_CHANNELS`), required from staff when
    /// the consent is newly recorded, and an optional note.
    #[serde(default)]
    contact_consent_recorded_how: Option<String>,
    #[serde(default)]
    contact_consent_recorded_note: Option<String>,
    /// "Do you act in your own economic interest?" Left out: the stored
    /// answer stays.
    acts_on_own_account: Option<bool>,
    /// For the answer "no": the person in whose interest the patient acts
    /// (name, date and place of birth, address) in one text.
    beneficial_owner: Option<String>,
}

pub(crate) enum PortalPayerError {
    /// A value the cabinet has to correct: error code and the field it names.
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

/// The cabinet field a validation code of [`declaration_from_input`] names.
fn portal_field_of(code: &str) -> &'static str {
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

fn changed_json_fields(before: &Value, after: &Value) -> Vec<String> {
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

/// Whether `later` still names the payer an `earlier`
/// [`Declaration::payer_key`] named. A cosmetic correction of the name — a
/// trailing space, a doubled space, another case, "Anna-Maria" for "Anna
/// Maria" — is the same payer: it keeps the payer's statement, files,
/// consents and link. So is a date of birth added where `earlier` had none
/// (QA 2026-10-25, F-G2): the cabinet does not require it, staff complete it
/// in the wizard, and that completes the same person. Another normalised
/// name, type or organisation, or an already-set date of birth changed or
/// removed, is another payer.
///
/// The order matters: `earlier` is the stored key (the previous
/// declaration, a link's or a statement's snapshot), `later` the current
/// one. Only comparisons normalise; the stored keys (`identity_adopted_key`,
/// `lead_payer_links.payer_key`) keep the raw values and match through this
/// function.
pub(crate) fn same_payer_key(earlier: &Value, later: &Value) -> bool {
    same_key_completed(earlier, later, PAYER_KEY_COMPLETABLE, PAYER_KEY_TYPE)
}

/// Where [`Declaration::payer_key`] holds the payer type.
const PAYER_KEY_TYPE: usize = 0;

/// Where [`Declaration::identity_key`] holds the payer type.
const IDENTITY_KEY_TYPE: usize = 1;

/// The parts of [`Declaration::payer_key`] a later key may fill in where the
/// earlier one was empty: the date of birth.
const PAYER_KEY_COMPLETABLE: &[usize] = &[4];

/// The parts of [`Declaration::identity_key`] a later key may fill in where
/// the earlier one was empty: the date of birth and the address.
const IDENTITY_KEY_COMPLETABLE: &[usize] = &[5, 6, 7, 8, 9];

/// Compares two keys part by part, the texts normalised
/// ([`normalized_payer_name`], an empty text as no value). A part listed in
/// `completable` that `earlier` left empty matches whatever `later` holds:
/// adding a value completes the same payer; only changing or removing one
/// names another.
fn same_key_completed(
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

/// A part of a key for [`same_key_completed`]: a text normalised like a name,
/// an empty one as `null`.
fn normalized_key_part(part: &Value) -> Value {
    match part {
        Value::String(text) => match normalized_payer_name(text) {
            normalized if normalized.is_empty() => Value::Null,
            normalized => Value::String(normalized),
        },
        other => other.clone(),
    }
}

/// The first part of a key: which kind of organisation a payer is says nothing
/// about who it is. "Страховая" for the organisation named before stays that
/// payer (QA 2026-10-31, C S1-2: the change cleared the patient's consents and
/// the payer's answers). A person stays a person; the raw value stays stored.
fn normalized_payer_type(part: &Value) -> Value {
    match part.as_str() {
        Some(PAYER_TYPE_PERSON) | None => part.clone(),
        Some(_) => json!("organisation"),
    }
}

/// A name for [`same_payer_key`]: trimmed, inner whitespace collapsed,
/// hyphens read as spaces, case-folded.
fn normalized_payer_name(text: &str) -> String {
    text.split(|character: char| character.is_whitespace() || character == '-')
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

impl Declaration {
    fn keep_patient_consents(&mut self, previous: Option<&Self>) {
        let same = previous.filter(|previous| {
            self.is_third_party() && previous.is_third_party() && previous.same_payer(self)
        });
        self.contact_consent_at = same.and_then(|previous| previous.contact_consent_at);
        self.cost_estimate_consent_at = same.and_then(|previous| previous.cost_estimate_consent_at);
    }

    /// The person or organisation named as payer: a different one has not
    /// been informed yet, has another place of birth, and the lead has not
    /// agreed that GMED contacts it. The payer's link keeps a snapshot of it
    /// (`lead_payer_links.payer_key`): another payer makes the link invalid.
    pub(crate) fn payer_key(&self) -> Value {
        json!([
            self.payer_type,
            self.organisation_name,
            self.first_name,
            self.last_name,
            self.date_of_birth,
        ])
    }

    /// Whether `other`, the later declaration, still names the payer `self`
    /// named ([`same_payer_key`]; a date of birth added completes the same
    /// payer).
    pub(crate) fn same_payer(&self, other: &Self) -> bool {
        same_payer_key(&self.payer_key(), &other.payer_key())
    }

    /// Whether `other`, the later declaration, names the same payer at the
    /// same address as `self` ([`identity_key`](Self::identity_key)), the
    /// texts normalised like [`same_payer_key`]: a cosmetic correction by
    /// staff — "Olga" to "OLGA ", a doubled space in the street — dates no
    /// new identity (`identity_changed_at`) and keeps the record that the
    /// payer was informed (QA 2026-10-24, C-5); a date of birth or an address
    /// part added where `self` had none completes the same identity (QA
    /// 2026-10-25, F-G2). Another name, type, kind or representative, or a
    /// date of birth or address part changed or removed, is another identity.
    pub(crate) fn same_identity(&self, other: &Self) -> bool {
        same_key_completed(
            &self.identity_key(),
            &other.identity_key(),
            IDENTITY_KEY_COMPLETABLE,
            IDENTITY_KEY_TYPE,
        )
    }

    /// The part of the declaration the lead cabinet shows and edits.
    fn portal_json(&self) -> Value {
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
            // Like the other times of the request object.
            "contact_consent_at": self.contact_consent_at,
            // `null` until somebody answered the question.
            "acts_on_own_account": self.own_account_answered.then_some(self.acts_on_own_account),
            "beneficial_owner": self
                .beneficial_owner_name
                .as_ref()
                .filter(|_| self.own_account_answered && !self.acts_on_own_account),
        });
        // Only with a number: the "entered by the patient" marker of a row
        // without one stays what it was before the key existed.
        if let Some(messenger) = &self.messenger {
            value["messenger"] = json!(messenger);
        }
        // Only for a paying representative, for the same reason.
        if let Some(id) = self.payer_representative_id {
            value["payer_representative_id"] = json!(id);
        }
        value
    }
}

/// The declaration of a lead without the order and document state, with
/// section 7 derived from the lead's invoice recipient
/// ([`crate::routes::lead_invoice_recipient::fill_section_seven`]).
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

/// The declaration that counts for a patient after conversion, and the lead
/// it was made for.
#[derive(Clone, Debug)]
pub(crate) struct PatientDeclaration {
    pub lead_id: Uuid,
    pub declaration: Declaration,
    /// When the lead was converted (its last status change; nothing writes
    /// the status of a converted lead afterwards).
    pub converted_at: DateTime<Utc>,
    /// When the payer named now was declared (`identity_changed_at`).
    pub declared_at: Option<DateTime<Utc>>,
}

/// The declaration of a patient: the one of the most recently converted lead
/// of the patient (a repeat intake converts a lead of its own and overwrites
/// the summary in `patients.legal_status.payer_declaration` the same way).
/// `None` for a patient created without a lead. An open, unconverted lead of
/// the patient never counts here.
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

/// The payer's identity, address and contact keys of [`portal_payload`] the
/// lead no longer sees once the payer answered through its own link.
const PAYER_ANSWERED_HIDDEN_KEYS: [&str; 10] = [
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

/// The cabinet's view of the declaration; `null` until the question is
/// answered. `answered_by_payer` (QA 2026-10-06): the payer stated its own
/// identity through its link
/// ([`crate::routes::lead_payer_link::answered_by_payer`]) — the lead sees
/// the payer's type, name, relationship and the own consent only, every
/// other identity, address and contact key is `null`.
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
    // The lead's own consent to pass the cost estimate on to the payer (phase
    // 3b): shown also while the payer's identity is the payer's own answer.
    // Kept out of `portal_json`, the "entered by the patient" marker of the
    // "who pays" answer, because it is saved through its own endpoint.
    value["cost_estimate_consent_at"] = json!(declaration.cost_estimate_consent_at);
    value
}

/// What the cabinet still needs before the request can be sent: the answer
/// who pays and, for a third party, the least the sanctions screening and
/// the country policy work with — the name and the citizenships of a person,
/// the name and the seat country of an organisation —, the relationship to
/// the patient and the consent that GMED contacts the payer. The rest of the
/// identity is completed with staff.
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
        // The payer receives the cost estimate only with the lead's consent
        // (phase 3b, owner decision 2026-10-06).
        if declaration.cost_estimate_consent_at.is_none() {
            missing.push("payer_cost_estimate_consent");
        }
    }
    missing
}

/// The contact of a third party the cabinet needs before sending, after the
/// keys of [`portal_missing`]: the e-mail its own link goes to and, of a
/// person, the country of residence (the country policy). Phone, city,
/// street and ZIP stay optional: the payer states them on its own link
/// (owner 2026-10-24, before: phone and city were required of the lead,
/// 2026-10-07). The caller leaves them out where the payer's data are known
/// otherwise: a paying parent with a cabinet login, or a payer who answered
/// through its own link.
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

/// The own-interest part of what the cabinet needs before sending: the answer
/// and, for a "no", the person in whose interest the patient acts. Kept apart
/// from [`portal_missing`] because the form asks it after the identity
/// document.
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

/// Stable text of what the cabinet entered, for the "entered by the patient"
/// marker of the lead.
pub(crate) fn portal_marker_value(declaration: &Declaration) -> String {
    declaration.portal_json().to_string()
}

/// Merges the cabinet's answer into the stored declaration. Staff fields are
/// kept; the place of birth, the Art. 14 confirmation and the consent to
/// contact the payer belong to the payer named before and go when the cabinet
/// names somebody else (another person, organisation or payer type).
///
/// Consent to contact the payer: `true` records it at `now` unless one is
/// recorded for this payer, `false` removes it, no key keeps it.
///
/// Own economic interest: without the answer in the body the stored answer
/// and the named person stay. With it, the named person is what the cabinet
/// sent (a "no" without a text clears it; a "yes" has nobody to name), and
/// staff's further details go when another person is named.
fn declaration_from_portal(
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
        // The cabinet states the whole payer: nothing is taken over.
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
        // Left out by an older cabinet: kept for the same payer.
        messenger: input.messenger.clone(),
        payer_informed: false,
        // The lead's own funds are the extra step's (`save_funds_from_portal`).
        self_funds_source: None,
        self_funds_description: None,
        // The tax fields of the invoice recipient are staff's: kept as stored.
        invoice_vat_id: None,
        invoice_tax_number: None,
        // The cabinet writes its organisation mask itself.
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
    // What is recorded for the payer named before, if it is still the one.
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
        // The consent to pass the cost estimate on has an endpoint of its
        // own; the "who pays" answer keeps it for the same payer and drops it
        // with another one, like the consent to contact the payer.
        declaration.cost_estimate_consent_at =
            same_payer.and_then(|previous| previous.cost_estimate_consent_at);
    }
    Ok(declaration)
}

/// How staff recorded the contact and the cost-estimate consent for the
/// client (`recorded_how` and note each); null for the client's own.
async fn consent_recorded_ways(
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

/// How the client gave the contact consent staff record and the note: 422
/// `consent_recorded_how_required` without a known way, `invalid_field` for a
/// note over 500 characters (the rule of `staff_consent_record`).
fn staff_contact_consent_record(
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

/// Saves the cabinet's answer in the caller's transaction, with its audit
/// event and the payer of the lead's orders. Returns the declaration when
/// something changed.
impl PortalPayerInput {
    /// The input answers the own economic interest question.
    pub(crate) fn answers_own_account(&self) -> bool {
        self.acts_on_own_account.is_some()
    }
}

/// Only the lead's own economic interest (follow-up block L) on a payer that
/// already answered through its own link: the payer's statement stays as it
/// is. `None` when the input carries no such answer or no payer is stored
/// (QA 2026-11-04 B S1: block L asked for it, the cabinet could not save it).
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
    // Consent and request submission use the same database clock. Comparing
    // an application-host timestamp with the database clock can incorrectly
    // reject a request that was submitted just after giving consent.
    let now = crate::routes::lead_portal_intake::portal_update_time(conn).await?;
    let mut declaration =
        declaration_from_portal(previous.as_ref(), input, today, now).map_err(|code| {
            PortalPayerError::Invalid {
                code,
                field: portal_field_of(code),
            }
        })?;
    // "Ich zahle (als Elternteil)" / "Der andere Elternteil zahlt": the
    // representative, never a third party (owner decision 2026-10-19).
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
    // Staff record the client's consent that GMED contacts the payer with how
    // the client gave it, like the client's other consents (owner 2026-10-30).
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
    // Another payer or another e-mail address: the payer's link stops
    // working, and another payer's answers go — with a link payer's
    // payment route when only the address changed.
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

/// The payer's own answers become the payer of the declaration when the payer
/// submits them (phase 3a, D8): `declaration` is the stored one with the
/// payer's identity written over it (the caller clones and changes it). It is
/// stored without the reset rules of the other save paths — no
/// [`Declaration::carry_billing`], no reset of the payer's link —, dated as a
/// new payer identity when the identity key changed, audited with field names and
/// synced onto the lead's orders. `actor` is `None` for the payer's link.
///
/// Through the payer's link (`link_id`) the adoption is recorded with the
/// payer key it was made for (`identity_adopted_at`, `identity_adopted_key`):
/// the lead's cabinet keeps the payer's identity hidden while the declaration
/// names that payer. A paying parent's answers in the cabinet record nothing
/// (the parent is a login of that cabinet); a record of the same payer stays.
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

/// Section 8 as the payer states it through its own link (phase 3a): the
/// cabinet's validation and dependent clearing ([`apply_billing_patch`]),
/// returning the declaration to store and the changed keys. Only the keys of
/// section 8 reach this point.
pub(crate) fn apply_payment_route_patch(
    current: &Declaration,
    patch: &PortalBillingPatch,
) -> Result<(Declaration, Vec<&'static str>), PortalBillingError> {
    let next = apply_billing_patch(current, patch)?;
    let changed = changed_billing_fields(current, &next);
    Ok((next, changed))
}

/// Stores section 8 the payer changed: the identity stays as it is, no reset
/// rule applies, nobody's login wrote it. The route is the payer's from now
/// on (`payment_route_entered_by = payer`): the payer's later answer replaces
/// what staff entered (last writer wins).
pub(crate) async fn store_payment_route(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
) -> Result<(), sqlx::Error> {
    store_declaration(conn, lead_id, declaration, None, false).await?;
    set_payment_route_entered_by(conn, lead_id, ROUTE_ENTERED_BY_PAYER).await
}

/// Stores section 8 staff entered from the payer's signed paper
/// Selbstauskunft (owner 2026-10-30): staff's route, counted at once like the
/// staff route endpoint's (the link's route marker is cleared).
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

/// `payment_route_entered_by` of the payer's link.
const ROUTE_ENTERED_BY_PAYER: &str = "payer";
/// `payment_route_entered_by` of staff's route endpoint.
const ROUTE_ENTERED_BY_STAFF: &str = "staff";

/// Records who gave the stored route (an empty route has no author).
async fn set_payment_route_entered_by(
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

async fn payment_route_entered_by(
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

/// Who gave the declaration's payment route (`payment_route_source` of the
/// staff payload): `payer` (its link), `staff` (the route endpoint) or `lead`
/// (the cabinet); `None` without a route. A route of before the column has
/// no author recorded: a third party's came from its link (nobody else wrote
/// it), any other from the cabinet.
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

/// The declaration is the source of the payer of the lead's orders while the
/// lead is open: a third party becomes the order payer (role `cost_bearer`);
/// a minor's paying parent or legal representative — named as such, or a
/// third-party row of before that names one — becomes the order payer in the
/// role `contracting_party` (owner decision 2026-10-19: the Auftraggeber, no
/// Kostenübernehmer); a self-payer clears a cost bearer and keeps any other
/// payer (for example the parents as contracting party). Each change is
/// audited like the order payer dialog (`set_order_payer`).
async fn sync_order_payers(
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
        // An order written before the organisation box (2026-10-12) is not
        // rewritten for the box alone.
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

/// Writes the payer of an order (the row is already locked by the caller)
/// and audits the change like the order payer dialog (`set_order_payer`,
/// old and new payer, `context` says where the payer came from) in the same
/// transaction. `actor` is `None` when the payer's own link changed the
/// payer (phase 3a).
async fn write_order_payer(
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
    // The signed order document names the previous payer: signed again on a
    // new version, like a change of the terms (QA 2026-11-01, Z2 BUG-1).
    if changed_fields
        .iter()
        .any(|field| field != "payer_contact_relationship")
    {
        reset_order_signature_for_payer(tx, order_id, actor).await?;
    }
    Ok(())
}

async fn reset_order_signature_for_payer(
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

/// The parents who contract changed (`before`, from
/// [`super::documents::contracting_parents_of_lead`]) while the lead is open:
/// its Rahmenvertrag names others than the order now does, so it is signed
/// again on a new version, like an order document after a change of the payer
/// (QA 2026-11-01, W2 N1). The earlier versions stay as the record. A contract
/// the lead inherited from the patient has no `lead_id` of this lead and other
/// orders may run under it: it stays as it is.
pub(crate) async fn outdate_framework_for_contracting_parents(
    tx: &mut PgConnection,
    lead_id: Uuid,
    before: &[Uuid],
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let now = super::documents::contracting_parents_of_lead(&mut *tx, lead_id).await?;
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
    // The order documents print the Auftraggeber too (QA 2026-11-01, V2),
    // also under an inherited contract: `payer_terms_changed_at` outdates the
    // order document, `contracting_party_changed_at` the Kostenvoranschlag and
    // the Kostenübernahmeerklärung, and the order is signed again.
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

/// Sets the payer of a newly created lead order from the declaration.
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

/// A new order of a converted patient starts with the third party the
/// patient's declaration names as payer (role `cost_bearer`), like a lead's
/// order does. Nothing is written — `Ok(false)` — when the order already has
/// a payer, when a relation of the patient is the default payer (a later,
/// patient-level decision by staff that wins over the declaration), or when
/// the declaration names no third party. The change is audited with
/// `source = patient_payer_declaration`.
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

/// [`preset_order_payer_from_patient`] in a transaction of its own, for an
/// order created outside one.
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

// ----------------------------------------------------------------------------
// Lead cabinet: invoice recipient (section 7) and payment route (section 8)
// ----------------------------------------------------------------------------

/// Who answers section 8 for the one who looks at the cabinet (owner spec,
/// phase 2): the patient — whoever fills the cabinet — while nobody else pays
/// or nobody has said who pays yet; the paying parent of a minor when the
/// caller's login is that parent; otherwise the third party itself, whom the
/// cabinet does not ask (the payer answers through a link of its own in a
/// later phase, or to staff).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaymentRouteBy {
    Patient,
    Guardian,
    Payer,
}

impl PaymentRouteBy {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Patient => "patient",
            Self::Guardian => "guardian",
            Self::Payer => "payer",
        }
    }

    /// The cabinet asks the caller for the payment route.
    pub(crate) fn asks(self) -> bool {
        !matches!(self, Self::Payer)
    }
}

/// Why a billing save from the cabinet was refused.
#[derive(Debug)]
pub(crate) enum PortalBillingError {
    /// A value the cabinet has to correct (422 `invalid_field`): the key it
    /// names (an unknown key as sent) and why.
    Invalid {
        field: String,
        message: &'static str,
    },
    /// The caller is not the one who answers section 8 (409
    /// `payment_route_by_payer`); nothing is saved.
    RouteByPayer,
    /// Nobody has said who pays yet: sections 7 and 8 live on the payer
    /// declaration, so the cabinet answers "who pays" first (409
    /// `payer_not_declared`).
    NotDeclared,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for PortalBillingError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// Partial update of section 8 from the cabinet (only the changed keys).
/// `null` or an empty string clears a text or a choice; `via_third_party` is
/// `true`, `false` or `null`. Unknown keys — the two tax fields of staff and
/// the keys of section 7 above all — are rejected: where the invoice goes is
/// answered as the invoice recipient of step 3 (`lead_invoice_recipients`,
/// the one source since 2026-10-23), and section 7 is derived from it.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortalBillingPatch {
    #[serde(default, deserialize_with = "sent")]
    payment_method: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    payment_method_details: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    account_country: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    account_holder: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    bank_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    via_third_party: Option<Option<bool>>,
    #[serde(default, deserialize_with = "sent")]
    via_third_party_details: Option<Option<String>>,
}

impl PortalBillingPatch {
    /// Reads the body of the endpoint: only the 7 keys of section 8, each a
    /// text or `null` (`via_third_party` a boolean or `null`). The first
    /// unknown key or value of the wrong type names its field, as the
    /// cabinet shows errors per field.
    pub(crate) fn parse(body: &Value) -> Result<Self, PortalBillingError> {
        let invalid = |field: &str, message: &'static str| PortalBillingError::Invalid {
            field: field.to_string(),
            message,
        };
        let Some(object) = body.as_object() else {
            return Err(invalid("body", "A JSON object is expected"));
        };
        for (key, value) in object {
            let key = key.as_str();
            if !BILLING_PORTAL_FIELDS[SECTION_SEVEN_FIELDS..].contains(&key) {
                return Err(invalid(key, "Unknown field"));
            }
            let expected = match (key, value) {
                (_, Value::Null) => true,
                ("via_third_party", Value::Bool(_)) => true,
                ("via_third_party", _) => false,
                (_, Value::String(_)) => true,
                _ => false,
            };
            if !expected {
                return Err(invalid(
                    key,
                    if key == "via_third_party" {
                        "true, false or null is expected"
                    } else {
                        "A text is expected"
                    },
                ));
            }
        }
        serde_json::from_value(body.clone())
            .map_err(|_| invalid("body", "The body could not be read"))
    }

    /// A key of section 8 is in the body.
    pub(crate) fn touches_payment_route(&self) -> bool {
        self.payment_method.is_some()
            || self.payment_method_details.is_some()
            || self.account_country.is_some()
            || self.account_holder.is_some()
            || self.bank_name.is_some()
            || self.via_third_party.is_some()
            || self.via_third_party_details.is_some()
    }
}

/// A single-line value of the cabinet: inner whitespace collapsed, ends
/// trimmed, no control characters, at most `max` characters; empty is
/// `None`.
fn billing_text(value: Option<&str>, max: usize) -> Result<Option<String>, &'static str> {
    let value = value
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if value.chars().count() > max {
        return Err("Too long");
    }
    if value.chars().any(char::is_control) {
        return Err("Invalid characters");
    }
    Ok((!value.is_empty()).then_some(value))
}

/// A description that may run over several lines: only the ends are
/// trimmed.
fn billing_long_text(value: Option<&str>, max: usize) -> Result<Option<String>, &'static str> {
    let value = value
        .unwrap_or_default()
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let value = value.trim();
    if value.chars().count() > max {
        return Err("Too long");
    }
    if value
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err("Invalid characters");
    }
    Ok((!value.is_empty()).then(|| value.to_string()))
}

/// One of `values`, or `None` for an empty value.
fn billing_choice(value: Option<&str>, values: &[&str]) -> Result<Option<String>, &'static str> {
    let value = value.map(str::trim).unwrap_or_default();
    if value.is_empty() {
        return Ok(None);
    }
    if values.contains(&value) {
        Ok(Some(value.to_string()))
    } else {
        Err("Not one of the allowed values")
    }
}

impl Declaration {
    /// The answers of sections 7 and 8 survive every save that does not
    /// touch them (the whole row is written each time; section 7 is only the
    /// derived view of the invoice recipient, carried so that a save shows no
    /// change of it and never stored): copied from `previous`, then the two
    /// rules of the spec. "To the payer" needs a
    /// third party and goes when the patient pays himself; section 8 belongs
    /// to the payer named when it was answered and goes when who pays
    /// changes or (third party) another person or organisation is named —
    /// the same rule as for the consent to contact the payer.
    pub(crate) fn carry_billing(&mut self, previous: Option<&Declaration>) {
        let Some(previous) = previous else {
            return;
        };
        self.invoice_to = previous.invoice_to.clone();
        self.invoice_name = previous.invoice_name.clone();
        self.invoice_address_supplement = previous.invoice_address_supplement.clone();
        self.invoice_street = previous.invoice_street.clone();
        self.invoice_zip = previous.invoice_zip.clone();
        self.invoice_city = previous.invoice_city.clone();
        self.invoice_country = previous.invoice_country.clone();
        self.invoice_email = previous.invoice_email.clone();
        self.invoice_vat_id = previous.invoice_vat_id.clone();
        self.invoice_tax_number = previous.invoice_tax_number.clone();
        self.payment_method = previous.payment_method.clone();
        self.payment_method_details = previous.payment_method_details.clone();
        self.account_country = previous.account_country.clone();
        self.account_holder = previous.account_holder.clone();
        self.bank_name = previous.bank_name.clone();
        self.via_third_party = previous.via_third_party;
        self.via_third_party_details = previous.via_third_party_details.clone();
        if !self.is_third_party() && self.invoice_to.as_deref() == Some(INVOICE_TO_PAYER) {
            self.invoice_to = None;
        }
        let same_payer = previous.payer_kind == self.payer_kind
            && previous.payer_representative_id == self.payer_representative_id
            && (!self.is_third_party() || previous.same_payer(self));
        if !same_payer {
            self.clear_payment_route();
        }
        self.clear_dependent_billing();
    }

    /// The self-payer's source of funds from the cabinet survives every save
    /// that does not touch it while the patient pays (the whole row is
    /// written each time); with a third party it goes (data minimization: the
    /// payer states its own source of funds).
    pub(crate) fn carry_self_funds(&mut self, previous: Option<&Declaration>) {
        let kept = previous.filter(|previous| {
            self.payer_kind == PAYER_KIND_SELF && previous.payer_kind == PAYER_KIND_SELF
        });
        self.self_funds_source = kept.and_then(|previous| previous.self_funds_source.clone());
        self.self_funds_description =
            kept.and_then(|previous| previous.self_funds_description.clone());
        self.self_funds_entered_by =
            kept.and_then(|previous| previous.self_funds_entered_by.clone());
    }

    /// Staff's correction of the self-paying patient's funds in the AML form
    /// (owner decision 2026-10-23): the sent keys replace the lead's record;
    /// a change marks it as entered by staff, an emptied record has no author.
    fn apply_staff_self_funds(&mut self, input: &DeclarationInput) -> Result<(), &'static str> {
        let before = (
            self.self_funds_source.clone(),
            self.self_funds_description.clone(),
        );
        if let Some(value) = &input.self_funds_source {
            let source = text(value, SHORT_TEXT_MAX).map_err(|_| "self_funds_source_invalid")?;
            if source
                .as_deref()
                .is_some_and(|source| !STATED_FUNDS_SOURCES.contains(&source))
            {
                return Err("self_funds_source_invalid");
            }
            self.self_funds_source = source;
        }
        if let Some(value) = &input.self_funds_description {
            self.self_funds_description = text(value, LONG_TEXT_MAX)?;
        }
        if self.self_funds_source.is_none() && self.self_funds_description.is_none() {
            self.self_funds_entered_by = None;
        } else if (
            self.self_funds_source.clone(),
            self.self_funds_description.clone(),
        ) != before
        {
            self.self_funds_entered_by = Some(super::lead_funds::ENTERED_BY_STAFF.to_string());
        }
        Ok(())
    }

    /// What the patient said of a third party's funds survives every save
    /// that names the same payer; with another payer, or a self-payer, it
    /// goes like the payer's other data.
    pub(crate) fn carry_payer_funds_stated(&mut self, previous: Option<&Declaration>) {
        let kept = previous.filter(|previous| {
            self.is_third_party() && previous.is_third_party() && previous.same_payer(self)
        });
        self.payer_funds_source_stated =
            kept.and_then(|previous| previous.payer_funds_source_stated.clone());
        self.payer_funds_description_stated =
            kept.and_then(|previous| previous.payer_funds_description_stated.clone());
    }

    /// The record that the payer stated its identity through its own link
    /// (`identity_adopted_at`, `identity_adopted_key`) survives every save
    /// that names the same payer — the whole row is written each time, a
    /// change of the e-mail address included — and goes when who pays
    /// changes or another person or organisation is named (another
    /// [`Declaration::payer_key`]).
    pub(crate) fn carry_identity_adoption(&mut self, previous: Option<&Declaration>) {
        let same_payer = previous
            .filter(|previous| previous.payer_kind == self.payer_kind && previous.same_payer(self));
        self.identity_adopted_at = same_payer.and_then(|previous| previous.identity_adopted_at);
        self.identity_adopted_key =
            same_payer.and_then(|previous| previous.identity_adopted_key.clone());
    }

    /// Whether the declaration names the payer whose identity was adopted
    /// from the payer's own answers through its link: the lead's cabinet then
    /// shows only the payer's name, type, relationship and the own consent and
    /// does not change the payer
    /// ([`crate::routes::lead_payer_link::answered_by_payer`]).
    pub(crate) fn identity_adopted_for_current_payer(&self) -> bool {
        self.is_third_party()
            && self.identity_adopted_at.is_some()
            && self
                .identity_adopted_key
                .as_ref()
                .is_some_and(|key| same_payer_key(key, &self.payer_key()))
    }

    /// Clears section 8 and returns the keys that held an answer: the payer's
    /// link went to another address, and what the payer at the old one
    /// answered goes ([`crate::routes::lead_payer_link::payer_changed_in_tx`]).
    pub(crate) fn take_payment_route(&mut self) -> Vec<&'static str> {
        let before = self.clone();
        self.clear_payment_route();
        changed_billing_fields(&before, self)
    }

    /// Any answer of section 8 is stored.
    pub(crate) fn has_payment_route(&self) -> bool {
        self.payment_method.is_some()
            || self.payment_method_details.is_some()
            || self.account_country.is_some()
            || self.account_holder.is_some()
            || self.bank_name.is_some()
            || self.via_third_party.is_some()
            || self.via_third_party_details.is_some()
    }

    /// Section 8 as nobody answered it.
    fn clear_payment_route(&mut self) {
        self.payment_method = None;
        self.payment_method_details = None;
        self.account_country = None;
        self.account_holder = None;
        self.bank_name = None;
        self.via_third_party = None;
        self.via_third_party_details = None;
    }

    /// The fields that depend on an answer go with any other answer (data
    /// minimization): the other address only with `other`, the e-mail not
    /// for the payer, the details only for the method `other`, the account
    /// only for a bank transfer or a card, the details of a payment through
    /// a third party only with "yes".
    fn clear_dependent_billing(&mut self) {
        if self.invoice_to.as_deref() != Some(INVOICE_TO_OTHER) {
            self.invoice_name = None;
            self.invoice_address_supplement = None;
            self.invoice_street = None;
            self.invoice_zip = None;
            self.invoice_city = None;
            self.invoice_country = None;
        }
        if self.invoice_to.as_deref() == Some(INVOICE_TO_PAYER) {
            self.invoice_email = None;
        }
        if self.payment_method.as_deref() != Some(PAYMENT_METHOD_OTHER) {
            self.payment_method_details = None;
        }
        if !matches!(
            self.payment_method.as_deref(),
            Some(PAYMENT_METHOD_BANK_TRANSFER | PAYMENT_METHOD_CARD)
        ) {
            self.account_country = None;
            self.account_holder = None;
            self.bank_name = None;
        }
        if self.via_third_party != Some(true) {
            self.via_third_party_details = None;
        }
    }

    /// What staff look at more closely (GwG): cash, crypto, another method,
    /// a payment through a third person or a payment service provider. Shown
    /// in the wizard and printed on the identification sheet; nothing is
    /// blocked by it.
    pub(crate) fn payment_route_flags(&self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        match self.payment_method.as_deref() {
            Some(PAYMENT_METHOD_CASH) => flags.push("cash_payment"),
            Some(PAYMENT_METHOD_CRYPTO) => flags.push("crypto_payment"),
            Some(PAYMENT_METHOD_OTHER) => flags.push("other_method"),
            _ => {}
        }
        if self.via_third_party == Some(true) {
            flags.push("third_party_payment");
        }
        flags
    }

    /// Sections 7 and 8 as the cabinet shows them (`billing` of the request
    /// object): the answers, whether a third party is declared (only then
    /// "to the payer" is offered), who answers section 8 for the caller and
    /// the name to pre-fill the account holder with. Section 8 is the payer's
    /// own answer: a caller who is not asked for it (`payer`) sees none of it
    /// (phase 3a — the third party answers through its own link).
    pub(crate) fn billing_portal_json(
        &self,
        payment_route_by: PaymentRouteBy,
        account_holder_suggestion: Option<&str>,
    ) -> Value {
        let shown = payment_route_by.asks();
        let route = |value: Value| if shown { value } else { Value::Null };
        json!({
            "invoice_to": self.invoice_to,
            "invoice_name": self.invoice_name,
            "invoice_address_supplement": self.invoice_address_supplement,
            "invoice_street": self.invoice_street,
            "invoice_zip": self.invoice_zip,
            "invoice_city": self.invoice_city,
            "invoice_country": self.invoice_country,
            "invoice_email": self.invoice_email,
            "payer_declared": self.is_third_party(),
            "payment_route_by": payment_route_by.as_str(),
            "payment_method": route(json!(self.payment_method)),
            "payment_method_details": route(json!(self.payment_method_details)),
            "account_country": route(json!(self.account_country)),
            "account_holder": route(json!(self.account_holder)),
            "bank_name": route(json!(self.bank_name)),
            "via_third_party": route(json!(self.via_third_party)),
            "via_third_party_details": route(json!(self.via_third_party_details)),
            "account_holder_suggestion": account_holder_suggestion,
        })
    }

    /// Sections 7 and 8 for staff (`billing` of `GET /leads/{id}/portal-intake`):
    /// the cabinet's keys with the tax fields and the compliance flags, and
    /// who answers section 8 as seen from the lead's side (`patient` while
    /// the cabinet asks somebody, `payer` when the third party answers
    /// itself).
    pub(crate) fn billing_staff_json(&self, payment_route_by: PaymentRouteBy) -> Value {
        json!({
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
            "payment_route_by": payment_route_by.as_str(),
            "payment_method": self.payment_method,
            "payment_method_details": self.payment_method_details,
            "account_country": self.account_country,
            "account_holder": self.account_holder,
            "bank_name": self.bank_name,
            "via_third_party": self.via_third_party,
            "via_third_party_details": self.via_third_party_details,
            "compliance_flags": self.payment_route_flags(),
        })
    }

    /// Stable text of what the cabinet entered in sections 7 and 8, for the
    /// "entered by the patient" marker of the lead (the tax fields are
    /// staff's and not part of it).
    pub(crate) fn billing_marker_value(&self) -> String {
        let answers = self.to_json();
        BILLING_PORTAL_FIELDS
            .iter()
            .map(|field| answers[*field].to_string())
            .collect::<Vec<_>>()
            .join("|")
    }

    /// Stable text of section 8 alone (the payment route), for the marker of
    /// the payer link's unsent route
    /// ([`crate::routes::lead_payer_link::payment_route_marker`]): staff's
    /// changes of section 7 leave the payer's route the payer's.
    pub(crate) fn payment_route_marker_value(&self) -> String {
        let answers = self.to_json();
        BILLING_PORTAL_FIELDS[SECTION_SEVEN_FIELDS..]
            .iter()
            .map(|field| answers[*field].to_string())
            .collect::<Vec<_>>()
            .join("|")
    }
}

/// `billing` of the request object; the sections as nobody answered them
/// while there is no declaration.
pub(crate) fn portal_billing_payload(
    declaration: Option<&Declaration>,
    payment_route_by: PaymentRouteBy,
    account_holder_suggestion: Option<&str>,
) -> Value {
    declaration
        .cloned()
        .unwrap_or_default()
        .billing_portal_json(payment_route_by, account_holder_suggestion)
}

/// Applies the cabinet's patch to the stored declaration; the result is what
/// gets stored. A wrong choice, country or e-mail, a text over its limit and
/// "to the payer" without a third party are refused with the key they name;
/// the fields that depend on another answer are cleared.
pub(crate) fn apply_billing_patch(
    current: &Declaration,
    patch: &PortalBillingPatch,
) -> Result<Declaration, PortalBillingError> {
    let invalid = |field: &str, message: &'static str| PortalBillingError::Invalid {
        field: field.to_string(),
        message,
    };
    let short = |value: &Option<String>, field: &str, max: usize| {
        billing_text(value.as_deref(), max).map_err(|message| invalid(field, message))
    };
    let country = |value: &Option<String>, field: &str| {
        normalize_country_code(value.as_deref())
            .map_err(|_| invalid(field, "Use an ISO 3166-1 alpha-2 country code"))
    };
    let mut next = current.clone();
    if let Some(value) = &patch.payment_method {
        next.payment_method = billing_choice(value.as_deref(), PAYMENT_METHODS)
            .map_err(|message| invalid("payment_method", message))?;
    }
    if let Some(value) = &patch.payment_method_details {
        next.payment_method_details = short(value, "payment_method_details", SHORT_TEXT_MAX)?;
    }
    if let Some(value) = &patch.account_country {
        next.account_country = country(value, "account_country")?;
    }
    if let Some(value) = &patch.account_holder {
        next.account_holder = short(value, "account_holder", SHORT_TEXT_MAX)?;
    }
    if let Some(value) = &patch.bank_name {
        next.bank_name = short(value, "bank_name", SHORT_TEXT_MAX)?;
    }
    if let Some(value) = patch.via_third_party {
        next.via_third_party = value;
    }
    if let Some(value) = &patch.via_third_party_details {
        next.via_third_party_details = billing_long_text(value.as_deref(), LONG_TEXT_MAX)
            .map_err(|message| invalid("via_third_party_details", message))?;
    }
    next.clear_dependent_billing();
    Ok(next)
}

/// The keys of sections 7 and 8 whose stored value differs between two
/// declarations (the two tax fields included: a save by staff names them in
/// its audit event as well).
fn changed_billing_fields(before: &Declaration, after: &Declaration) -> Vec<&'static str> {
    let (before, after) = (before.to_json(), after.to_json());
    BILLING_PORTAL_FIELDS
        .iter()
        .copied()
        .chain(["invoice_vat_id", "invoice_tax_number"])
        .filter(|field| before[*field] != after[*field])
        .collect()
}

/// Saves the cabinet's patch of sections 7 and 8 in the caller's transaction
/// (the row is locked by `lock_my_lead`), with the audit event that names
/// the changed fields. Returns the declaration when something changed. The
/// order payer is not touched: section 7 changes where the invoice goes,
/// never who the Kostenübernehmer of the order is.
pub(crate) async fn save_billing_from_portal(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
    access_kind: &str,
    patch: &PortalBillingPatch,
    payment_route_by: PaymentRouteBy,
) -> Result<Option<Declaration>, PortalBillingError> {
    let Some(previous) = load_declaration(conn, lead_id).await? else {
        return Err(PortalBillingError::NotDeclared);
    };
    if !payment_route_by.asks() && patch.touches_payment_route() {
        return Err(PortalBillingError::RouteByPayer);
    }
    let next = apply_billing_patch(&previous, patch)?;
    let changed = changed_billing_fields(&previous, &next);
    if changed.is_empty() {
        return Ok(None);
    }
    store_declaration(conn, lead_id, &next, Some(actor), false).await?;
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            "lead_portal_update_billing",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({ "fields": changed, "access_kind": access_kind }),
        ),
    )
    .await?;
    Ok(Some(next))
}

/// What the cabinet still needs of section 8 before the request can be sent,
/// in form order, only while the caller is asked for it: the method, its
/// details for `other`, the account for a bank transfer or a card (the bank
/// only for a transfer), whether a third party is involved and, if so, who.
/// Where the invoice goes is the invoice recipient's
/// (`lead_invoice_recipient::missing`).
pub(crate) fn portal_missing_billing(
    declaration: Option<&Declaration>,
    payment_route_by: PaymentRouteBy,
) -> Vec<&'static str> {
    let empty = Declaration::default();
    let declaration = declaration.unwrap_or(&empty);
    let mut missing = Vec::new();
    if !payment_route_by.asks() {
        return missing;
    }
    match declaration.payment_method.as_deref() {
        None | Some(PAYMENT_METHOD_CRYPTO | PAYMENT_METHOD_OTHER) => {
            missing.push("payment_method");
        }
        Some(method @ (PAYMENT_METHOD_BANK_TRANSFER | PAYMENT_METHOD_CARD)) => {
            if declaration.account_country.is_none() {
                missing.push("account_country");
            }
            if blank(&declaration.account_holder) {
                missing.push("account_holder");
            }
            if method == PAYMENT_METHOD_BANK_TRANSFER && blank(&declaration.bank_name) {
                missing.push("bank_name");
            }
        }
        Some(_) => {}
    }
    match declaration.via_third_party {
        None => missing.push("via_third_party"),
        Some(true) if blank(&declaration.via_third_party_details) => {
            missing.push("via_third_party_details");
        }
        Some(_) => {}
    }
    missing
}

// ----------------------------------------------------------------------------
// Lead cabinet: the funds questions of the extra step
// ----------------------------------------------------------------------------

/// Why a save of the funds questions of the cabinet's extra step was
/// refused.
#[derive(Debug)]
pub(crate) enum PortalFundsError {
    /// A value the cabinet has to correct (422 `invalid_field`).
    Invalid {
        field: &'static str,
        message: &'static str,
    },
    /// Nobody has said who pays yet (409 `payer_not_declared`).
    NotDeclared,
    /// The own source of funds while a third party pays (409
    /// `payer_not_self`).
    NotSelf,
    /// What the patient knows of the payer's funds while nobody else pays
    /// (409 `payer_not_third_party`).
    NotThirdParty,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for PortalFundsError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// The funds keys of `POST /me/lead-requests/{id}/enhanced-details`, only
/// the changed ones (`Some(None)` clears): the self-payer's own source and
/// description, and what the patient knows of a third party's funds.
#[derive(Clone, Debug, Default)]
pub(crate) struct PortalFundsPatch {
    pub funds_source: Option<Option<String>>,
    pub funds_description: Option<Option<String>>,
    pub payer_funds_source: Option<Option<String>>,
    pub payer_funds_description: Option<Option<String>>,
}

impl PortalFundsPatch {
    pub(crate) fn is_empty(&self) -> bool {
        self.funds_source.is_none()
            && self.funds_description.is_none()
            && self.payer_funds_source.is_none()
            && self.payer_funds_description.is_none()
    }

    fn touches_own_funds(&self) -> bool {
        self.funds_source.is_some() || self.funds_description.is_some()
    }

    fn touches_payer_funds(&self) -> bool {
        self.payer_funds_source.is_some() || self.payer_funds_description.is_some()
    }
}

/// One choice of [`STATED_FUNDS_SOURCES`]; `""` clears it.
fn stated_source(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<String>, PortalFundsError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) if STATED_FUNDS_SOURCES.contains(&value) => Ok(Some(value.to_string())),
        Some(_) => Err(PortalFundsError::Invalid {
            field,
            message: "Not one of the sources of funds",
        }),
    }
}

/// Applies the cabinet's patch: the choices from [`STATED_FUNDS_SOURCES`],
/// the descriptions trimmed at their ends and at most 2000 characters. The
/// own funds belong to a self-payer, the statement about the payer's funds
/// to a third party.
pub(crate) fn apply_funds_patch(
    current: &Declaration,
    patch: &PortalFundsPatch,
) -> Result<Declaration, PortalFundsError> {
    if patch.touches_own_funds() && current.payer_kind != PAYER_KIND_SELF {
        return Err(PortalFundsError::NotSelf);
    }
    if patch.touches_payer_funds() && !current.is_third_party() {
        return Err(PortalFundsError::NotThirdParty);
    }
    let long_text = |value: &Option<String>, field: &'static str| {
        billing_long_text(value.as_deref(), LONG_TEXT_MAX)
            .map_err(|message| PortalFundsError::Invalid { field, message })
    };
    let mut next = current.clone();
    if let Some(value) = &patch.funds_source {
        next.self_funds_source = stated_source(value.as_deref(), "funds_source")?;
    }
    if let Some(value) = &patch.funds_description {
        next.self_funds_description = long_text(value, "funds_description")?;
    }
    if let Some(value) = &patch.payer_funds_source {
        next.payer_funds_source_stated = stated_source(value.as_deref(), "payer_funds_source")?;
    }
    if let Some(value) = &patch.payer_funds_description {
        next.payer_funds_description_stated = long_text(value, "payer_funds_description")?;
    }
    // The patient's one record: the lead's change makes it the lead's answer
    // again; staff's correction stays marked while the lead leaves it.
    if next.self_funds_source.is_none() && next.self_funds_description.is_none() {
        next.self_funds_entered_by = None;
    } else if next.self_funds_source != current.self_funds_source
        || next.self_funds_description != current.self_funds_description
    {
        next.self_funds_entered_by = Some(super::lead_funds::ENTERED_BY_LEAD.to_string());
    }
    Ok(next)
}

/// The funds keys whose value differs, as the endpoint names them.
pub(crate) fn changed_funds_fields(before: &Declaration, after: &Declaration) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if before.self_funds_source != after.self_funds_source {
        changed.push("funds_source");
    }
    if before.self_funds_description != after.self_funds_description {
        changed.push("funds_description");
    }
    if before.payer_funds_source_stated != after.payer_funds_source_stated {
        changed.push("payer_funds_source");
    }
    if before.payer_funds_description_stated != after.payer_funds_description_stated {
        changed.push("payer_funds_description");
    }
    changed
}

impl Declaration {
    /// Stable text of the funds answers of the extra step, for the "entered
    /// by the patient" marker of the lead.
    #[cfg(test)]
    pub(crate) fn funds_marker_value(&self) -> String {
        json!([
            self.self_funds_source,
            self.self_funds_description,
            self.payer_funds_source_stated,
            self.payer_funds_description_stated,
        ])
        .to_string()
    }
}

/// Saves the funds answers of the cabinet's extra step in the caller's
/// transaction (the lead is locked by `lock_my_lead`). Returns the stored
/// declaration and the changed keys when something changed; the caller
/// writes the audit event (field names, never values) and the marker.
pub(crate) async fn save_funds_from_portal(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
    patch: &PortalFundsPatch,
) -> Result<Option<(Declaration, Vec<&'static str>)>, PortalFundsError> {
    let Some(previous) = load_declaration(conn, lead_id).await? else {
        return Err(PortalFundsError::NotDeclared);
    };
    let next = apply_funds_patch(&previous, patch)?;
    let changed = changed_funds_fields(&previous, &next);
    if changed.is_empty() {
        return Ok(None);
    }
    store_declaration(conn, lead_id, &next, Some(actor), false).await?;
    Ok(Some((next, changed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kind: &str) -> DeclarationInput {
        DeclarationInput {
            payer_kind: kind.to_string(),
            payer_representative_id: None,
            acts_on_own_account: Some(true),
            beneficial_owner_name: None,
            beneficial_owner_note: None,
            source_of_funds: Some("employment".into()),
            source_of_funds_description: None,
            source_of_funds_document_id: None,
            // Like the staff form of an older client: the keys are left out.
            payer_type: None,
            organisation_name: None,
            first_name: Some(" Erika ".into()),
            last_name: Some("Muster".into()),
            date_of_birth: Some("1970-05-01".into()),
            place_of_birth: None,
            address_supplement: None,
            street: Some("Hauptstr. 1".into()),
            zip: Some("10115".into()),
            city: Some("Berlin".into()),
            country: Some("de".into()),
            citizenships: vec!["de".into(), "AT".into()],
            relationship_kind: None,
            relationship: Some("Tochter".into()),
            email: Some("erika@example.org".into()),
            phone: None,
            messenger: None,
            payer_informed: true,
            // A self-payer states the own funds (the one record, 2026-10-23).
            self_funds_source: (kind == PAYER_KIND_SELF).then(|| Some("income".into())),
            self_funds_description: None,
            invoice_vat_id: None,
            invoice_tax_number: None,
            organisation_legal_form: None,
            organisation_register_number: None,
        }
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 3).unwrap()
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-10-03T09:20:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    /// A first save: nothing stored.
    fn from_input(input: &DeclarationInput) -> Result<Declaration, &'static str> {
        declaration_from_input(input, None, today())
    }

    fn from_portal(
        previous: Option<&Declaration>,
        input: &PortalPayerInput,
    ) -> Result<Declaration, &'static str> {
        declaration_from_portal(previous, input, today(), now())
    }

    #[test]
    fn staff_cannot_transfer_patient_consents_to_a_new_payer() {
        let mut previous = from_input(&input("third_party")).unwrap();
        previous.contact_consent_at = Some(now());
        previous.cost_estimate_consent_at = Some(now());
        let mut next = previous.clone();
        next.street = Some("New address 1".into());
        next.keep_patient_consents(Some(&previous));
        assert_eq!(next.contact_consent_at, Some(now()));
        next.last_name = Some("Another".into());
        next.keep_patient_consents(Some(&previous));
        assert_eq!(next.contact_consent_at, None);
        assert_eq!(next.cost_estimate_consent_at, None);
        assert!(
            changed_json_fields(&previous.to_json(), &next.to_json()).contains(&"last_name".into())
        );
    }

    #[test]
    fn self_payer_needs_only_the_source_of_funds() {
        let declaration = from_input(&input("self")).unwrap();
        assert!(declaration.first_name.is_none(), "third-party data dropped");
        assert!(declaration.citizenships.is_empty());
        assert_eq!(declaration.self_funds_entered_by.as_deref(), Some("staff"));
        assert!(declaration.missing().is_empty());
        // Staff's own choice is no longer a second record of the patient's funds.
        let mut unstated = input("self");
        unstated.self_funds_source = None;
        let declaration = from_input(&unstated).unwrap();
        assert_eq!(declaration.source_of_funds, None);
        assert_eq!(declaration.missing(), [PayerReason::SourceOfFundsMissing]);
    }

    #[test]
    fn other_source_of_funds_needs_a_description() {
        let mut value = input("self");
        value.self_funds_source = Some(Some("other".into()));
        let declaration = from_input(&value).unwrap();
        assert_eq!(declaration.missing(), [PayerReason::SourceOfFundsMissing]);
        value.self_funds_description = Some(Some("Stipendium".into()));
        assert!(from_input(&value).unwrap().missing().is_empty());
        // The same for staff's entry of a third party's funds.
        let mut third = input("third_party");
        third.source_of_funds = Some("other".into());
        let declaration = from_input(&third).unwrap();
        assert!(
            declaration
                .missing()
                .contains(&PayerReason::SourceOfFundsMissing)
        );
        third.source_of_funds_description = Some("Stipendium".into());
        assert!(
            !from_input(&third)
                .unwrap()
                .missing()
                .contains(&PayerReason::SourceOfFundsMissing)
        );
    }

    #[test]
    fn third_party_payer_is_normalized_and_needs_identity() {
        let declaration = from_input(&input("third_party")).unwrap();
        assert_eq!(declaration.first_name.as_deref(), Some("Erika"));
        assert_eq!(declaration.country.as_deref(), Some("DE"));
        assert_eq!(declaration.citizenships, ["DE", "AT"]);
        assert_eq!(declaration.missing(), [PayerReason::PayerNotInformed]);
        assert!(informed(declaration).missing().is_empty());
        let mut incomplete = input("third_party");
        incomplete.citizenships.clear();
        let declaration = informed(from_input(&incomplete).unwrap());
        assert_eq!(
            declaration.missing(),
            [PayerReason::PayerIdentityIncomplete]
        );
    }

    fn informed(mut declaration: Declaration) -> Declaration {
        declaration.payer_informed_at = Some(Utc::now());
        declaration.payer_informed_by = Some(Uuid::nil());
        declaration
    }

    #[test]
    fn a_left_out_own_account_answer_keeps_the_stored_one() {
        let mut no = input("self");
        no.acts_on_own_account = Some(false);
        no.beneficial_owner_name = Some("Viktor Zahler".into());
        let stored = from_input(&no).unwrap();
        let mut silent = input("self");
        silent.acts_on_own_account = None;
        silent.beneficial_owner_name = Some("Viktor Zahler".into());
        let kept = declaration_from_input(&silent, Some(&stored), today()).unwrap();
        assert!(!kept.acts_on_own_account);
        assert_eq!(kept.beneficial_owner_name.as_deref(), Some("Viktor Zahler"));
        // Nothing stored: only the column default, never an answer.
        let fresh = from_input(&silent).unwrap();
        assert!(fresh.acts_on_own_account);
        assert!(!fresh.own_account_answered);
    }

    #[test]
    fn beneficial_owner_is_required_when_not_on_own_account() {
        let mut value = input("self");
        value.acts_on_own_account = Some(false);
        let declaration = from_input(&value).unwrap();
        assert_eq!(declaration.missing(), [PayerReason::BeneficialOwnerMissing]);
        value.acts_on_own_account = Some(true);
        value.beneficial_owner_name = Some("Someone".into());
        let declaration = from_input(&value).unwrap();
        assert!(declaration.beneficial_owner_name.is_none());
    }

    #[test]
    fn invalid_values_are_rejected() {
        let mut value = input("someone");
        assert_eq!(from_input(&value), Err("payer_kind_invalid"));
        value = input("third_party");
        value.source_of_funds = Some("lottery".into());
        assert_eq!(from_input(&value), Err("source_of_funds_invalid"));
        value = input("third_party");
        value.country = Some("Germany".into());
        assert_eq!(from_input(&value), Err("payer_country_invalid"));
        value = input("third_party");
        value.date_of_birth = Some("2030-01-01".into());
        assert_eq!(from_input(&value), Err("payer_date_of_birth_invalid"));
        value = input("third_party");
        value.email = Some("no-at-sign".into());
        assert_eq!(from_input(&value), Err("payer_email_invalid"));
        // A stored address is kept as it is, however its domain is rated
        // today (QA 2026-10-24): the domain is judged on a change only.
        let stored = from_input(&input("third_party")).unwrap();
        value = input("third_party");
        value.email = Some(" ERIKA@example.org ".into());
        let kept = declaration_from_input(&value, Some(&stored), today()).unwrap();
        assert_eq!(kept.email.as_deref(), Some("ERIKA@example.org"));
        assert_eq!(portal_field_of("payer_email_domain_no_mail"), "payer_email");
        value = input("third_party");
        value.phone = Some("+49 12".into());
        assert_eq!(from_input(&value), Err("payer_phone_invalid"));
        assert_eq!(portal_field_of("payer_phone_invalid"), "payer_phone");
        value.phone = Some("+49 (30) 123-456".into());
        assert!(from_input(&value).is_ok());
    }

    /// Owner decision 2026-10-22: only a new or changed number is checked; a
    /// stored legacy value still lets the other fields save.
    #[test]
    fn a_legacy_payer_phone_is_kept_and_a_changed_one_is_checked() {
        let mut value = input("third_party");
        value.phone = Some("12".into());
        let mut stored = from_input(&input("third_party")).unwrap();
        stored.phone = Some("12".into());
        value.city = Some("Wien".into());
        let kept = declaration_from_input(&value, Some(&stored), today()).unwrap();
        assert_eq!(kept.phone.as_deref(), Some("12"));
        assert_eq!(kept.city.as_deref(), Some("Wien"));
        value.phone = Some("123".into());
        assert_eq!(
            declaration_from_input(&value, Some(&stored), today()),
            Err("payer_phone_invalid")
        );
        assert!(is_valid_payer_phone(" +43 1 5555 "));
        assert!(!is_valid_payer_phone("abc"));
        // The shared rule: letters around six digits are no phone number.
        assert!(!is_valid_payer_phone("tel. 0301234567"));
    }

    /// Owner 2026-10-24: the payer's names and city follow the shared rule
    /// (one line, names 100, city 120) when new or changed.
    #[test]
    fn the_payers_names_and_city_follow_the_shared_rule() {
        let mut value = input("third_party");
        value.first_name = Some("  Anna   Maria ".into());
        let saved = from_input(&value).unwrap();
        assert_eq!(saved.first_name.as_deref(), Some("Anna Maria"));
        value.last_name = Some("x".repeat(101));
        assert_eq!(from_input(&value), Err("payer_field_too_long"));
        value = input("third_party");
        value.city = Some("y".repeat(121));
        assert_eq!(from_input(&value), Err("payer_field_too_long"));
        // A longer name stored before still lets the other fields save.
        let mut stored = from_input(&input("third_party")).unwrap();
        stored.last_name = Some("x".repeat(150));
        value = input("third_party");
        value.last_name = Some("x".repeat(150));
        value.city = Some("Wien".into());
        assert!(declaration_from_input(&value, Some(&stored), today()).is_ok());
    }

    /// A cosmetic correction of the payer's name is the same payer: the
    /// statement, files and link stay. Another name or date of birth is
    /// another payer.
    #[test]
    fn a_cosmetic_correction_of_the_name_is_the_same_payer() {
        let stored = from_input(&input("third_party")).unwrap();
        let mut corrected = stored.clone();
        corrected.first_name = Some("erika ".into());
        corrected.last_name = Some(" MUSTER".into());
        assert!(stored.same_payer(&corrected));
        corrected.first_name = Some("Anna-Maria".into());
        let mut spaced = corrected.clone();
        spaced.first_name = Some("Anna  Maria".into());
        assert!(corrected.same_payer(&spaced));
        assert!(same_payer_key(&corrected.payer_key(), &spaced.payer_key()));
        // The raw key of a link sent before still matches the corrected name.
        let raw_link_key = json!([
            PAYER_TYPE_PERSON,
            Value::Null,
            " Erika ",
            "Muster",
            "1970-05-01"
        ]);
        assert!(same_payer_key(&raw_link_key, &stored.payer_key()));
        let mut another = stored.clone();
        another.last_name = Some("Mustermann".into());
        assert!(!stored.same_payer(&another));
        let mut born = stored.clone();
        born.date_of_birth = NaiveDate::from_ymd_opt(1971, 5, 1);
        assert!(!stored.same_payer(&born));
        let mut organisation = stored.clone();
        organisation.payer_type = Some("company".into());
        assert!(!stored.same_payer(&organisation));
    }

    fn third_party_state(document: CostAssumptionDocument) -> PayerState {
        PayerState {
            declaration: Some(informed(from_input(&input("third_party")).unwrap())),
            cost_assumption: document,
            lead_citizenships: vec!["UA".into()],
            ..PayerState::default()
        }
    }

    #[test]
    fn a_paying_parent_of_the_minor_signs_no_separate_cost_assumption() {
        let parent = PayerState {
            paying_parent: true,
            ..third_party_state(CostAssumptionDocument::default())
        };
        assert_eq!(
            parent.agency_gate(false),
            [PayerReason::ClientOrderSignatureMissing]
        );
        assert!(parent.agency_gate(true).is_empty());
        assert!(!parent.cost_assumption_required());
        assert!(third_party_state(CostAssumptionDocument::default()).cost_assumption_required());

        // The paying parent is the contracting party: no third party's
        // information is asked, even of a third-party row of before.
        let mut uninformed = parent.clone();
        if let Some(declaration) = uninformed.declaration.as_mut() {
            declaration.payer_informed_at = None;
        }
        assert!(uninformed.readiness().reasons.is_empty());

        // A representative named as payer who is no longer on file: the
        // parent must be named again, not "third-party details incomplete".
        let gone = PayerState {
            declaration: Some(Declaration {
                payer_kind: PAYER_KIND_REPRESENTATIVE.to_string(),
                payer_representative_id: Some(Uuid::nil()),
                // Staff's entry of the parent's funds.
                source_of_funds: Some("employment".into()),
                ..from_input(&input("self")).unwrap()
            }),
            ..PayerState::default()
        };
        assert_eq!(
            gone.readiness().reasons,
            [PayerReason::PayerRepresentativeMissing]
        );

        // A minor's "patient pays himself" of before: the paying parent (or a
        // third party) must be named before the conversion.
        let minor_self = PayerState {
            declaration: Some(from_input(&input("self")).unwrap()),
            minor_self: true,
            ..PayerState::default()
        };
        assert!(
            minor_self
                .readiness()
                .reasons
                .contains(&PayerReason::PayerRepresentativeMissing)
        );
        let adult_self = PayerState {
            minor_self: false,
            ..minor_self.clone()
        };
        assert!(
            !adult_self
                .readiness()
                .reasons
                .contains(&PayerReason::PayerRepresentativeMissing)
        );
    }

    #[test]
    fn third_party_gate_waits_for_the_client_and_the_signed_cost_assumption() {
        let missing = third_party_state(CostAssumptionDocument::default());
        assert_eq!(
            missing.agency_gate(false),
            [
                PayerReason::ClientOrderSignatureMissing,
                PayerReason::CostAssumptionMissing
            ]
        );
        let outdated = third_party_state(CostAssumptionDocument {
            document_id: Some(Uuid::nil()),
            signed_at: Some(Utc::now()),
            current: false,
            terms_only: false,
        });
        assert_eq!(
            outdated.agency_gate(true),
            [PayerReason::CostAssumptionOutdated]
        );
        // The payer is the same, only the order moved: no word of another payer (QA 2026-11-01).
        let stale_terms = third_party_state(CostAssumptionDocument {
            document_id: Some(Uuid::nil()),
            signed_at: None,
            current: false,
            terms_only: true,
        });
        assert_eq!(
            stale_terms.agency_gate(true),
            [PayerReason::CostAssumptionTermsOutdated]
        );
        let unsigned = third_party_state(CostAssumptionDocument {
            document_id: Some(Uuid::nil()),
            signed_at: None,
            current: true,
            terms_only: false,
        });
        assert_eq!(
            unsigned.agency_gate(true),
            [PayerReason::CostAssumptionUnsigned]
        );
        let signed = third_party_state(CostAssumptionDocument {
            document_id: Some(Uuid::nil()),
            signed_at: Some(Utc::now()),
            current: true,
            terms_only: false,
        });
        assert!(signed.agency_gate(true).is_empty());
        let readiness = signed.readiness();
        assert!(readiness.ready_for_conversion());
        assert_eq!(readiness.aml_countries, ["UA", "DE", "AT"]);
    }

    #[test]
    fn missing_declaration_blocks_and_is_the_default() {
        let state = PayerState::default();
        assert_eq!(state.agency_gate(true), [PayerReason::DeclarationMissing]);
        assert!(!PayerReadiness::default().ready_for_conversion());
        let mut checks = Vec::new();
        let mut reasons = Vec::new();
        PayerReadiness::default().extend(&mut checks, &mut reasons);
        assert_eq!(reasons, ["Payer declaration is missing"]);
        assert_eq!(checks[0]["passed"], false);
        assert_eq!(checks[1]["passed"], true);
    }

    fn portal(kind: &str) -> PortalPayerInput {
        PortalPayerInput {
            payer_kind: kind.to_string(),
            ..PortalPayerInput::default()
        }
    }

    #[test]
    fn the_cabinet_answers_the_own_account_question() {
        // Who pays alone does not answer it.
        let unanswered = from_portal(None, &portal("self")).unwrap();
        assert!(!unanswered.own_account_answered);
        assert_eq!(
            portal_missing_own_account(Some(&unanswered)),
            ["payer_own_account"]
        );
        assert_eq!(portal_missing_own_account(None), ["payer_own_account"]);
        assert!(unanswered.portal_json()["acts_on_own_account"].is_null());

        // "No" needs the person in whose interest the patient acts.
        let mut answer = portal("self");
        answer.acts_on_own_account = Some(false);
        answer.beneficial_owner = Some("  ".into());
        let no = from_portal(Some(&unanswered), &answer).unwrap();
        assert!(no.own_account_answered);
        assert!(!no.acts_on_own_account);
        assert_eq!(
            portal_missing_own_account(Some(&no)),
            ["payer_beneficial_owner"]
        );
        answer.beneficial_owner = Some(" Viktor Zahler, 06.05.1970, Wien ".into());
        let named = from_portal(Some(&no), &answer).unwrap();
        assert_eq!(
            named.beneficial_owner_name.as_deref(),
            Some("Viktor Zahler, 06.05.1970, Wien")
        );
        assert!(portal_missing_own_account(Some(&named)).is_empty());
        assert_eq!(named.portal_json()["acts_on_own_account"], false);
        assert_eq!(
            named.portal_json()["beneficial_owner"],
            "Viktor Zahler, 06.05.1970, Wien"
        );

        // A save that leaves the block out keeps the answer and the person,
        // and staff's further details with them.
        let mut with_note = named.clone();
        with_note.beneficial_owner_note = Some("Onkel".into());
        let kept = from_portal(Some(&with_note), &portal("self")).unwrap();
        assert_eq!(kept, with_note);

        // "Yes" has nobody to name.
        let mut yes = portal("self");
        yes.acts_on_own_account = Some(true);
        yes.beneficial_owner = Some("Viktor Zahler".into());
        let own = from_portal(Some(&with_note), &yes).unwrap();
        assert!(own.acts_on_own_account && own.own_account_answered);
        assert_eq!(own.beneficial_owner_name, None);
        assert_eq!(own.beneficial_owner_note, None);
        assert!(portal_missing_own_account(Some(&own)).is_empty());
        assert_eq!(own.portal_json()["acts_on_own_account"], true);
        assert!(own.portal_json()["beneficial_owner"].is_null());

        // Another person named: the details of the previous one go.
        answer.beneficial_owner = Some("Erika Anders".into());
        let other = from_portal(Some(&with_note), &answer).unwrap();
        assert_eq!(other.beneficial_owner_name.as_deref(), Some("Erika Anders"));
        assert_eq!(other.beneficial_owner_note, None);

        answer.beneficial_owner = Some("x".repeat(LONG_TEXT_MAX + 1));
        let error = from_portal(None, &answer).unwrap_err();
        assert_eq!(portal_field_of(error), "payer_beneficial_owner");
    }

    #[test]
    fn identity_key_changes_only_with_the_payer() {
        let declaration = from_input(&input("third_party")).unwrap();
        let mut other = declaration.clone();
        other.email = Some("new@example.org".into());
        other.source_of_funds = Some("savings".into());
        assert_eq!(declaration.identity_key(), other.identity_key());
        other.last_name = Some("Anders".into());
        assert_ne!(declaration.identity_key(), other.identity_key());

        // The type and the name of an organisation name the payer as well.
        let company = from_input(&organisation("company", "Beispiel GmbH")).unwrap();
        let renamed = from_input(&organisation("company", "Beispiel Holding GmbH")).unwrap();
        let insurer = from_input(&organisation("insurance", "Beispiel GmbH")).unwrap();
        assert_ne!(company.identity_key(), renamed.identity_key());
        assert_ne!(company.identity_key(), insurer.identity_key());
        assert_ne!(company.identity_key(), declaration.identity_key());
    }

    /// QA 2026-10-31, C S1-2: "Страховая" for the organisation named before
    /// is that payer, its consents and answers stay; another name is not.
    #[test]
    fn the_kind_of_organisation_names_no_other_payer() {
        let company = from_input(&organisation("organisation", "Beispiel AG")).unwrap();
        let insurer = from_input(&organisation("insurance", "Beispiel AG")).unwrap();
        let renamed = from_input(&organisation("insurance", "Anders AG")).unwrap();
        assert!(company.same_payer(&insurer));
        assert!(company.same_identity(&insurer));
        assert!(same_payer_key(&company.payer_key(), &insurer.payer_key()));
        assert!(!company.same_payer(&renamed));
        let person = from_input(&input("third_party")).unwrap();
        assert!(!person.same_payer(&company));
    }

    /// QA 2026-10-24, C-5: staff writing "OLGA " for "Olga" correct the
    /// spelling of the same payer; the identity is dated anew only for
    /// another payer or address.
    #[test]
    fn a_cosmetic_correction_keeps_the_identity() {
        let stored = from_input(&input("third_party")).unwrap();
        let mut corrected = stored.clone();
        corrected.first_name = stored
            .first_name
            .as_deref()
            .map(|name| format!("{} ", name.to_uppercase()));
        corrected.street = stored
            .street
            .as_deref()
            .map(|street| street.replace(' ', "  "));
        assert_ne!(stored.identity_key(), corrected.identity_key());
        assert!(stored.same_identity(&corrected));
        let mut moved = stored.clone();
        moved.city = Some("Graz".into());
        assert!(!stored.same_identity(&moved));
        let mut other = stored.clone();
        other.last_name = Some("Anders".into());
        assert!(!stored.same_identity(&other));
        let company = from_input(&organisation("company", "Beispiel GmbH")).unwrap();
        let spaced = from_input(&organisation("company", " beispiel  gmbh")).unwrap();
        assert!(company.same_identity(&spaced));
        assert!(!company.same_identity(&stored));
    }

    /// QA 2026-10-25, F-G2: a value added where the earlier declaration had
    /// none completes the same payer; a value changed or removed names
    /// another. The order matters.
    #[test]
    fn a_value_added_where_none_was_completes_the_same_payer() {
        let full = from_input(&input("third_party")).unwrap();
        let mut sparse = full.clone();
        sparse.date_of_birth = None;
        sparse.street = None;
        sparse.zip = None;
        sparse.city = Some("  ".into());
        assert!(sparse.same_payer(&full));
        assert!(sparse.same_identity(&full));
        // Removing the date of birth or the address is no completion.
        assert!(!full.same_payer(&sparse));
        assert!(!full.same_identity(&sparse));
        // A link's raw snapshot without the date still names the payer.
        let snapshot = json!([
            PAYER_TYPE_PERSON,
            Value::Null,
            "Erika",
            "Muster",
            Value::Null
        ]);
        assert!(same_payer_key(&snapshot, &full.payer_key()));
        assert!(!same_payer_key(&full.payer_key(), &snapshot));
        // Names, type and kind are never completed.
        let mut unnamed = full.clone();
        unnamed.first_name = None;
        assert!(!unnamed.same_payer(&full));
        let mut untyped = full.clone();
        untyped.payer_type = None;
        assert!(!untyped.same_payer(&full));
        // Consents survive a completion, not a change.
        let at = Utc::now();
        let mut previous = sparse.clone();
        previous.contact_consent_at = Some(at);
        previous.cost_estimate_consent_at = Some(at);
        let mut next = full.clone();
        next.keep_patient_consents(Some(&previous));
        assert_eq!(
            (next.contact_consent_at, next.cost_estimate_consent_at),
            (Some(at), Some(at))
        );
        let mut previous = full.clone();
        previous.contact_consent_at = Some(at);
        let mut moved = full.clone();
        moved.date_of_birth = NaiveDate::from_ymd_opt(1971, 5, 1);
        moved.keep_patient_consents(Some(&previous));
        assert_eq!(moved.contact_consent_at, None);
    }

    fn organisation(payer_type: &str, name: &str) -> DeclarationInput {
        DeclarationInput {
            payer_type: Some(Some(payer_type.into())),
            organisation_name: Some(Some(name.into())),
            ..input("third_party")
        }
    }

    #[test]
    fn an_organisation_payer_has_a_name_and_a_seat_and_no_person_data() {
        // The natural-person fields of the body are dropped, not even checked.
        let mut value = organisation("company", " Beispiel GmbH ");
        value.date_of_birth = Some("not a date".into());
        value.place_of_birth = Some("Wien".into());
        value.citizenships = vec!["XX".into()];
        let declaration = from_input(&value).unwrap();
        assert!(declaration.is_organisation());
        assert_eq!(declaration.payer_type.as_deref(), Some("company"));
        assert_eq!(
            declaration.organisation_name.as_deref(),
            Some("Beispiel GmbH")
        );
        assert_eq!(declaration.first_name, None);
        assert_eq!(declaration.last_name, None);
        assert_eq!(declaration.date_of_birth, None);
        assert_eq!(declaration.place_of_birth, None);
        assert!(declaration.citizenships.is_empty());
        // The address stays: it is the seat, and its country counts for AML.
        assert_eq!(declaration.street.as_deref(), Some("Hauptstr. 1"));
        assert_eq!(declaration.country.as_deref(), Some("DE"));
        assert_eq!(declaration.email.as_deref(), Some("erika@example.org"));
        assert_eq!(declaration.payer_name().as_deref(), Some("Beispiel GmbH"));
        assert_eq!(declaration.to_json()["organisation_name"], "Beispiel GmbH");
        assert_eq!(declaration.missing(), [PayerReason::PayerNotInformed]);
        assert!(informed(declaration).missing().is_empty());

        // Staff completeness: the name and the whole seat.
        let mut no_seat = organisation("insurance", "Beispiel Versicherung AG");
        no_seat.city = None;
        assert_eq!(
            informed(from_input(&no_seat).unwrap()).missing(),
            [PayerReason::PayerIdentityIncomplete]
        );
        let unnamed = informed(from_input(&organisation("organisation", " ")).unwrap());
        assert_eq!(unnamed.payer_name(), None);
        assert_eq!(unnamed.missing(), [PayerReason::PayerIdentityIncomplete]);

        // A person again: the organisation name goes.
        let person = from_input(&organisation("person", "Beispiel GmbH")).unwrap();
        assert!(!person.is_organisation());
        assert_eq!(person.organisation_name, None);
        assert_eq!(person.payer_name().as_deref(), Some("Erika Muster"));

        // A self-payer has nothing of a third party.
        let mut own = organisation("company", "Beispiel GmbH");
        own.payer_kind = PAYER_KIND_SELF.into();
        own.relationship_kind = Some(Some("employer".into()));
        let own = from_input(&own).unwrap();
        assert_eq!(own.payer_type, None);
        assert_eq!(own.organisation_name, None);
        assert_eq!(own.relationship_kind, None);
        assert_eq!(own.street, None);

        assert_eq!(
            from_input(&organisation("club", "Beispiel e. V.")),
            Err("payer_type_invalid")
        );
        assert_eq!(
            from_input(&organisation("company", &"x".repeat(SHORT_TEXT_MAX + 1))),
            Err("payer_organisation_name_too_long")
        );
    }

    #[test]
    fn a_staff_save_keeps_what_its_body_leaves_out() {
        let mut first = organisation("company", "Beispiel GmbH");
        first.relationship_kind = Some(Some("employer".into()));
        let stored = from_input(&first).unwrap();

        // The staff form of an older client: none of the new keys.
        let kept = declaration_from_input(&input("third_party"), Some(&stored), today()).unwrap();
        assert_eq!(kept.payer_type.as_deref(), Some("company"));
        assert_eq!(kept.organisation_name.as_deref(), Some("Beispiel GmbH"));
        assert_eq!(kept.relationship_kind.as_deref(), Some("employer"));
        assert_eq!(kept.first_name, None, "still an organisation");
        assert_eq!(kept, stored);

        // `null` clears: a third party without a type is a person.
        let mut cleared = input("third_party");
        cleared.payer_type = Some(None);
        cleared.relationship_kind = Some(None);
        let person = declaration_from_input(&cleared, Some(&stored), today()).unwrap();
        assert_eq!(person.payer_type.as_deref(), Some(PAYER_TYPE_PERSON));
        assert_eq!(person.organisation_name, None);
        assert_eq!(person.relationship_kind, None);
        assert_eq!(person.first_name.as_deref(), Some("Erika"));

        // What a self-payer's row holds is nothing to take over.
        let own = from_input(&input("self")).unwrap();
        let named = declaration_from_input(&input("third_party"), Some(&own), today()).unwrap();
        assert_eq!(named.payer_type.as_deref(), Some(PAYER_TYPE_PERSON));

        // In the body: a key left out is not a key with `null`.
        let body: DeclarationInput =
            serde_json::from_value(json!({ "payer_kind": "third_party" })).unwrap();
        assert!(body.payer_type.is_none());
        assert!(body.organisation_name.is_none());
        assert!(body.relationship_kind.is_none());
        let body: DeclarationInput = serde_json::from_value(json!({
            "payer_kind": "third_party",
            "payer_type": null,
            "organisation_name": "Beispiel GmbH",
            "relationship_kind": "friend"
        }))
        .unwrap();
        assert_eq!(body.payer_type, Some(None));
        assert_eq!(body.organisation_name, Some(Some("Beispiel GmbH".into())));
        assert_eq!(body.relationship_kind, Some(Some("friend".into())));
        // The consent to contact the payer is the lead's: staff cannot set it.
        assert!(
            serde_json::from_value::<DeclarationInput>(json!({
                "payer_kind": "third_party",
                "contact_consent_at": "2026-10-03T09:20:00Z"
            }))
            .is_err()
        );
    }

    #[test]
    fn the_relationship_is_a_kind_and_words_only_for_other() {
        let mut value = input("third_party");
        value.relationship_kind = Some(Some("parent".into()));
        let declaration = from_input(&value).unwrap();
        assert_eq!(declaration.relationship_kind.as_deref(), Some("parent"));
        assert_eq!(
            declaration.relationship, None,
            "the words belong to `other`"
        );
        assert_eq!(
            declaration.relationship_label().as_deref(),
            Some("Elternteil")
        );

        value.relationship_kind = Some(Some("other".into()));
        let declaration = from_input(&value).unwrap();
        assert_eq!(declaration.relationship.as_deref(), Some("Tochter"));
        assert_eq!(declaration.relationship_label().as_deref(), Some("Tochter"));

        // Entered before the list existed: the words stay without a kind.
        let earlier = from_input(&input("third_party")).unwrap();
        assert_eq!(earlier.relationship_kind, None);
        assert_eq!(earlier.relationship.as_deref(), Some("Tochter"));

        value.relationship_kind = Some(Some("neighbour".into()));
        assert_eq!(from_input(&value), Err("payer_relationship_kind_invalid"));
    }

    fn portal_person() -> PortalPayerInput {
        PortalPayerInput {
            first_name: Some("Viktor".into()),
            last_name: Some("Zahler".into()),
            citizenships: vec!["AT".into()],
            ..portal("third_party")
        }
    }

    #[test]
    fn the_cabinet_names_a_person_or_an_organisation_and_what_is_missing() {
        // Left out, the type is a person (older clients).
        let person = from_portal(None, &portal_person()).unwrap();
        assert_eq!(person.payer_type.as_deref(), Some(PAYER_TYPE_PERSON));
        assert_eq!(
            portal_missing(Some(&person)),
            [
                "payer_relationship_kind",
                "payer_contact_consent",
                "payer_cost_estimate_consent"
            ]
        );

        // "Other" asks for the words.
        let mut answer = portal_person();
        answer.relationship_kind = Some("other".into());
        answer.contact_consent = Some(true);
        let other = from_portal(Some(&person), &answer).unwrap();
        assert_eq!(
            portal_missing(Some(&other)),
            ["payer_relationship", "payer_cost_estimate_consent"]
        );
        answer.relationship = Some(" Nachbar ".into());
        let mut complete = from_portal(Some(&other), &answer).unwrap();
        assert_eq!(complete.relationship.as_deref(), Some("Nachbar"));
        assert_eq!(
            portal_missing(Some(&complete)),
            ["payer_cost_estimate_consent"]
        );
        // The consent to pass the cost estimate on (its own endpoint, phase
        // 3b) stays with the same payer through the "who pays" answer.
        complete.cost_estimate_consent_at = Some(
            DateTime::parse_from_rfc3339("2026-10-06T09:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        assert!(portal_missing(Some(&complete)).is_empty());
        let same = from_portal(Some(&complete), &answer).unwrap();
        assert_eq!(
            same.cost_estimate_consent_at,
            complete.cost_estimate_consent_at
        );
        assert!(portal_payload(Some(&same), true)["cost_estimate_consent_at"].is_string());
        assert!(
            same.portal_json().get("cost_estimate_consent_at").is_none(),
            "not part of the marker of the answer"
        );

        // A company pays: its name and seat country instead of the person,
        // whose data are dropped even when the body still carries them.
        let company = PortalPayerInput {
            payer_type: Some("company".into()),
            organisation_name: Some("Beispiel GmbH".into()),
            ..portal_person()
        };
        let organisation = from_portal(Some(&complete), &company).unwrap();
        assert!(organisation.is_organisation());
        assert_eq!(organisation.first_name, None);
        assert_eq!(organisation.last_name, None);
        assert!(organisation.citizenships.is_empty());
        // Another payer: both consents of the lead go.
        assert_eq!(organisation.cost_estimate_consent_at, None);
        assert_eq!(
            portal_missing(Some(&organisation)),
            [
                "payer_relationship_kind",
                "payer_country",
                "payer_contact_consent",
                "payer_cost_estimate_consent"
            ]
        );
        let shown = organisation.portal_json();
        assert_eq!(shown["payer_type"], "company");
        assert_eq!(shown["organisation_name"], "Beispiel GmbH");
        assert!(shown["relationship_kind"].is_null());
        assert!(shown["contact_consent_at"].is_null());

        let unnamed = PortalPayerInput {
            payer_type: Some("organisation".into()),
            relationship_kind: Some("business_partner".into()),
            country: Some("de".into()),
            contact_consent: Some(true),
            ..portal("third_party")
        };
        let insurer = from_portal(None, &unnamed).unwrap();
        assert_eq!(
            portal_missing(Some(&insurer)),
            ["payer_organisation_name", "payer_cost_estimate_consent"]
        );
        let shown = insurer.portal_json();
        assert_eq!(shown["relationship_kind"], "business_partner");
        assert_eq!(shown["contact_consent_at"], "2026-10-03T09:20:00Z");

        assert_eq!(
            from_portal(
                None,
                &PortalPayerInput {
                    payer_type: Some("insurance".into()),
                    ..portal("third_party")
                }
            ),
            Err("payer_type_invalid")
        );

        // A refused value names its field.
        for (refused, code, field) in [
            (
                PortalPayerInput {
                    payer_type: Some("club".into()),
                    ..portal("third_party")
                },
                "payer_type_invalid",
                "payer_type",
            ),
            (
                PortalPayerInput {
                    payer_type: Some("company".into()),
                    organisation_name: Some("x".repeat(SHORT_TEXT_MAX + 1)),
                    ..portal("third_party")
                },
                "payer_organisation_name_too_long",
                "payer_organisation_name",
            ),
            (
                PortalPayerInput {
                    relationship_kind: Some("neighbour".into()),
                    ..portal("third_party")
                },
                "payer_relationship_kind_invalid",
                "payer_relationship_kind",
            ),
        ] {
            let error = from_portal(None, &refused).unwrap_err();
            assert_eq!((error, portal_field_of(error)), (code, field));
        }
    }

    #[test]
    fn the_contact_consent_is_recorded_once_and_belongs_to_the_named_payer() {
        let later = now() + chrono::Duration::hours(2);
        let save = |previous: &Declaration, input: &PortalPayerInput| {
            declaration_from_portal(Some(previous), input, today(), later).unwrap()
        };
        let mut answer = portal_person();
        answer.contact_consent = Some(true);
        let agreed = from_portal(None, &answer).unwrap();
        assert_eq!(agreed.contact_consent_at, Some(now()));

        // Recorded once: the same answer later keeps the first time, and so
        // does a save that leaves the key out.
        assert_eq!(save(&agreed, &answer), agreed);
        answer.contact_consent = None;
        answer.street = Some("Zahlweg 7".into());
        assert_eq!(save(&agreed, &answer).contact_consent_at, Some(now()));

        // Somebody else is named: the consent was not given for that payer.
        answer.last_name = Some("Anders".into());
        assert_eq!(save(&agreed, &answer).contact_consent_at, None);
        answer.contact_consent = Some(true);
        let other = save(&agreed, &answer);
        assert_eq!(other.contact_consent_at, Some(later));

        // `false` removes it; a self-payer has nobody to contact.
        answer.contact_consent = Some(false);
        assert_eq!(save(&other, &answer).contact_consent_at, None);
        let mut own = portal("self");
        own.contact_consent = Some(true);
        assert_eq!(save(&agreed, &own).contact_consent_at, None);
    }

    #[test]
    fn the_order_payer_record_and_the_card_projection_name_the_third_party_only() {
        let third_party = informed(from_input(&input("third_party")).unwrap());
        let record = third_party
            .order_payer_record(Some("Notiz".into()), Some("GmbH"))
            .unwrap();
        // The legal form belongs to an organisation's name only.
        assert_eq!(record.contact_name.as_deref(), Some("Erika Muster"));
        assert_eq!(
            organisation_full_name("Müller und Söhne Spedition".into(), Some(" GmbH ")),
            "Müller und Söhne Spedition GmbH"
        );
        assert_eq!(
            organisation_full_name("Müller GmbH".into(), Some("gmbh")),
            "Müller GmbH"
        );
        assert_eq!(
            organisation_full_name("Müller GmbH & Co. KG".into(), Some("GmbH & Co. KG")),
            "Müller GmbH & Co. KG"
        );
        assert_eq!(
            organisation_full_name("Stadt Köln".into(), None),
            "Stadt Köln"
        );
        assert_eq!(record.contact_relationship.as_deref(), Some("Tochter"));
        assert_eq!(record.address_country.as_deref(), Some("DE"));
        assert_eq!(record.notes.as_deref(), Some("Notiz"));
        assert_eq!(record.payer_role.as_deref(), Some(PAYER_ROLE_COST_BEARER));
        let mut nameless = third_party.clone();
        nameless.first_name = None;
        nameless.last_name = None;
        assert!(nameless.order_payer_record(None, None).is_none());
        assert!(
            from_input(&input("self"))
                .unwrap()
                .order_payer_record(None, None)
                .is_none()
        );

        // The card sees the payer and the contact, never the GwG answers.
        let card = third_party.billing_json();
        assert_eq!(card["name"], "Erika Muster");
        assert_eq!(card["payer_type"], "person");
        assert!(card["payer_informed_at"].is_string());
        for key in [
            "date_of_birth",
            "place_of_birth",
            "citizenships",
            "source_of_funds",
            "acts_on_own_account",
            "beneficial_owner_name",
        ] {
            assert!(card.get(key).is_none(), "{key} must not be shown");
        }
        let own = from_input(&input("self")).unwrap().billing_json();
        assert_eq!(own["payer_kind"], "self");
        assert!(own["name"].is_null());
        assert!(own["payer_type"].is_null());
    }

    fn patch(body: Value) -> PortalBillingPatch {
        PortalBillingPatch::parse(&body).unwrap()
    }

    fn refused_field(result: Result<Declaration, PortalBillingError>) -> String {
        match result {
            Err(PortalBillingError::Invalid { field, .. }) => field,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn the_billing_patch_names_the_refused_key_and_clears_what_depends_on_an_answer() {
        // Unknown keys and wrong types name the key as sent.
        for (body, field) in [
            (json!({ "invoice_vat_id": "DE123" }), "invoice_vat_id"),
            (json!({ "via_third_party": "yes" }), "via_third_party"),
            (json!({ "invoice_city": 7 }), "invoice_city"),
            (json!([]), "body"),
        ] {
            match PortalBillingPatch::parse(&body) {
                Err(PortalBillingError::Invalid { field: named, .. }) => assert_eq!(named, field),
                other => panic!("{body} accepted: {other:?}"),
            }
        }

        // Where the invoice goes is the invoice recipient of step 3, the one
        // source since 2026-10-23: section 7 is derived, never patched.
        for key in [
            "invoice_to",
            "invoice_name",
            "invoice_street",
            "invoice_zip",
            "invoice_city",
            "invoice_country",
            "invoice_email",
        ] {
            match PortalBillingPatch::parse(&json!({ key: "self" })) {
                Err(PortalBillingError::Invalid { field, message }) => {
                    assert_eq!(field, key);
                    assert_eq!(message, "Unknown field");
                }
                other => panic!("{key} accepted: {other:?}"),
            }
        }
        let own = from_input(&input("self")).unwrap();
        // The derived section 7 a save keeps is never changed by the patch.
        let derived = Declaration {
            invoice_to: Some("other".into()),
            invoice_name: Some("Anna Muster".into()),
            invoice_city: Some("Berlin".into()),
            ..own.clone()
        };
        let kept =
            apply_billing_patch(&derived, &patch(json!({ "payment_method": "cash" }))).unwrap();
        assert_eq!(kept.invoice_to.as_deref(), Some("other"));
        assert_eq!(kept.invoice_name.as_deref(), Some("Anna Muster"));
        assert_eq!(kept.invoice_city.as_deref(), Some("Berlin"));
        for (body, field) in [
            (json!({ "payment_method": "cheque" }), "payment_method"),
            (json!({ "account_country": "Austria" }), "account_country"),
            (
                json!({ "via_third_party_details": "x".repeat(LONG_TEXT_MAX + 1) }),
                "via_third_party_details",
            ),
        ] {
            assert_eq!(
                refused_field(apply_billing_patch(&own, &patch(body))),
                field
            );
        }

        // The payment route: the account goes with a transfer or a card, the
        // details with `other`, the description with "yes".
        let transfer = apply_billing_patch(
            &own,
            &patch(json!({
                "payment_method": "bank_transfer",
                "account_country": "de",
                "account_holder": "Anna Muster",
                "bank_name": "Musterbank",
                "via_third_party": true,
                "via_third_party_details": " Mein Bruder überweist.\r\n "
            })),
        )
        .unwrap();
        assert_eq!(transfer.account_country.as_deref(), Some("DE"));
        assert_eq!(
            transfer.via_third_party_details.as_deref(),
            Some("Mein Bruder überweist.")
        );
        assert_eq!(
            transfer.payment_route_flags(),
            ["third_party_payment"],
            "a transfer through a third person is flagged"
        );
        let cash = apply_billing_patch(
            &transfer,
            &patch(json!({ "payment_method": "cash", "via_third_party": false })),
        )
        .unwrap();
        assert_eq!(cash.account_country, None);
        assert_eq!(cash.account_holder, None);
        assert_eq!(cash.bank_name, None);
        assert_eq!(cash.via_third_party, Some(false));
        assert_eq!(cash.via_third_party_details, None);
        assert_eq!(cash.payment_route_flags(), ["cash_payment"]);
        // "Other" is no longer offered (owner 2026-11-10); an older answer
        // keeps its words and its flag and is asked again.
        assert!(
            apply_billing_patch(
                &cash,
                &patch(json!({ "payment_method": "other", "payment_method_details": "Scheck" })),
            )
            .is_err()
        );
        let other = Declaration {
            payment_method: Some("other".into()),
            payment_method_details: Some("Scheck".into()),
            ..cash.clone()
        };
        assert_eq!(
            portal_missing_billing(Some(&other), PaymentRouteBy::Patient),
            ["payment_method"]
        );
        assert_eq!(other.payment_route_flags(), ["other_method"]);
        // Cryptocurrency is no longer offered (owner 2026-10-12); an older
        // answer keeps its flag.
        assert!(
            apply_billing_patch(&other, &patch(json!({ "payment_method": "crypto" }))).is_err()
        );
        let crypto = Declaration {
            payment_method: Some("crypto".into()),
            payment_method_details: None,
            ..other.clone()
        };
        assert_eq!(crypto.payment_route_flags(), ["crypto_payment"]);
        assert!(
            from_input(&input("self"))
                .unwrap()
                .payment_route_flags()
                .is_empty()
        );

        // The marker follows the cabinet's keys, never the tax fields.
        let mut taxed = crypto.clone();
        taxed.invoice_vat_id = Some("DE123456789".into());
        assert_eq!(taxed.billing_marker_value(), crypto.billing_marker_value());
        assert_ne!(cash.billing_marker_value(), crypto.billing_marker_value());
        assert!(!patch(json!({})).touches_payment_route());
        assert!(patch(json!({ "bank_name": null })).touches_payment_route());
    }

    #[test]
    fn the_billing_sections_survive_every_save_and_follow_the_named_payer() {
        // The cabinet answered both sections for a third party (section 7 as
        // derived from the invoice recipient when the declaration is read).
        let mut stored = apply_billing_patch(
            &from_input(&input("third_party")).unwrap(),
            &patch(json!({
                "payment_method": "card",
                "account_country": "AT",
                "account_holder": "Erika Muster",
                "via_third_party": false
            })),
        )
        .unwrap();
        stored.invoice_to = Some("payer".into());

        // The staff form of an older client knows none of the keys: all stay.
        let kept = declaration_from_input(&input("third_party"), Some(&stored), today()).unwrap();
        assert_eq!(kept, stored);
        // Staff add the tax fields; `null` clears, an absent key keeps.
        let mut with_tax = input("third_party");
        with_tax.invoice_vat_id = Some(Some(" DE123456789 ".into()));
        with_tax.invoice_tax_number = Some(Some("12/345/67890".into()));
        let taxed = declaration_from_input(&with_tax, Some(&stored), today()).unwrap();
        assert_eq!(taxed.invoice_vat_id.as_deref(), Some("DE123456789"));
        assert_eq!(taxed.invoice_tax_number.as_deref(), Some("12/345/67890"));
        assert_eq!(taxed.payment_method.as_deref(), Some("card"));
        let mut cleared = input("third_party");
        cleared.invoice_vat_id = Some(None);
        let cleared = declaration_from_input(&cleared, Some(&taxed), today()).unwrap();
        assert_eq!(cleared.invoice_vat_id, None);
        assert_eq!(cleared.invoice_tax_number.as_deref(), Some("12/345/67890"));
        let mut too_long = input("third_party");
        too_long.invoice_vat_id = Some(Some("x".repeat(INVOICE_VAT_ID_MAX + 1)));
        assert_eq!(
            declaration_from_input(&too_long, Some(&taxed), today()),
            Err("invoice_vat_id_too_long")
        );
        let body: DeclarationInput = serde_json::from_value(json!({
            "payer_kind": "third_party",
            "invoice_vat_id": null
        }))
        .unwrap();
        assert_eq!(body.invoice_vat_id, Some(None));
        assert!(body.invoice_tax_number.is_none());
        // The cabinet's keys are not staff's.
        assert!(
            serde_json::from_value::<DeclarationInput>(json!({
                "payer_kind": "third_party",
                "invoice_to": "self"
            }))
            .is_err()
        );

        // Another payer is named: section 8 was that payer's answer.
        let mut renamed = input("third_party");
        renamed.last_name = Some("Anders".into());
        let other = declaration_from_input(&renamed, Some(&taxed), today()).unwrap();
        assert_eq!(other.invoice_to.as_deref(), Some("payer"));
        assert_eq!(other.payment_method, None);
        assert_eq!(other.account_holder, None);
        assert_eq!(other.via_third_party, None);
        assert_eq!(other.invoice_vat_id.as_deref(), Some("DE123456789"));
        // A corrected address keeps it.
        let mut moved = input("third_party");
        moved.street = Some("Zahlweg 7".into());
        let moved = declaration_from_input(&moved, Some(&taxed), today()).unwrap();
        assert_eq!(moved.payment_method.as_deref(), Some("card"));

        // The patient pays himself: "to the payer" is no answer any more and
        // section 8 goes; the cabinet's save does the same.
        let own = declaration_from_input(&input("self"), Some(&taxed), today()).unwrap();
        assert_eq!(own.invoice_to, None);
        assert_eq!(own.payment_method, None);
        assert_eq!(own.invoice_vat_id.as_deref(), Some("DE123456789"));
        let other_address = Declaration {
            invoice_to: Some("other".into()),
            invoice_name: Some("Beispiel GmbH".into()),
            ..taxed.clone()
        };
        let own = from_portal(Some(&other_address), &portal("self")).unwrap();
        assert_eq!(own.invoice_to.as_deref(), Some("other"));
        assert_eq!(own.invoice_name.as_deref(), Some("Beispiel GmbH"));
        assert_eq!(own.payment_method, None);
        // Back to the same payer: section 8 was cleared, it does not return.
        let again = from_portal(Some(&own), &portal_person()).unwrap();
        assert_eq!(again.payment_method, None);
        assert_eq!(again.invoice_to.as_deref(), Some("other"));
    }

    #[test]
    fn the_adopted_identity_stays_with_the_same_payer_only() {
        // The payer stated its identity through its own link.
        let mut adopted = from_input(&input("third_party")).unwrap();
        adopted.identity_adopted_at = Some(now());
        adopted.identity_adopted_key = Some(adopted.payer_key());
        assert!(adopted.identity_adopted_for_current_payer());

        // Staff save the same payer, another e-mail and phone included.
        let kept = declaration_from_input(&input("third_party"), Some(&adopted), today()).unwrap();
        assert_eq!(kept, adopted);
        let mut readdressed = input("third_party");
        readdressed.email = Some("erika.neu@example.org".into());
        readdressed.phone = Some("+43 1 5550100".into());
        readdressed.street = Some("Neuweg 2".into());
        let readdressed = declaration_from_input(&readdressed, Some(&adopted), today()).unwrap();
        assert_eq!(readdressed.identity_adopted_at, Some(now()));
        assert!(readdressed.identity_adopted_for_current_payer());
        // The billing patch of the cabinet keeps it as well.
        let billed =
            apply_billing_patch(&adopted, &patch(json!({ "via_third_party": false }))).unwrap();
        assert!(billed.identity_adopted_for_current_payer());

        // Another person, another date of birth or another type: gone.
        let mut renamed = input("third_party");
        renamed.last_name = Some("Anders".into());
        let renamed = declaration_from_input(&renamed, Some(&adopted), today()).unwrap();
        assert_eq!(renamed.identity_adopted_at, None);
        assert_eq!(renamed.identity_adopted_key, None);
        assert!(!renamed.identity_adopted_for_current_payer());
        let mut younger = input("third_party");
        younger.date_of_birth = Some("1980-05-01".into());
        let younger = declaration_from_input(&younger, Some(&adopted), today()).unwrap();
        assert!(!younger.identity_adopted_for_current_payer());
        let mut company = input("third_party");
        company.payer_type = Some(Some("company".into()));
        company.organisation_name = Some(Some("Zahl GmbH".into()));
        let company = declaration_from_input(&company, Some(&adopted), today()).unwrap();
        assert_eq!(company.identity_adopted_at, None);
        let own = declaration_from_input(&input("self"), Some(&adopted), today()).unwrap();
        assert_eq!(own.identity_adopted_at, None);
        assert!(!own.identity_adopted_for_current_payer());
        // Back to the adopted payer: the record does not return.
        let back = declaration_from_input(&input("third_party"), Some(&renamed), today()).unwrap();
        assert!(!back.identity_adopted_for_current_payer());

        // A record of another key (an older row) never counts.
        let mut stale = adopted.clone();
        stale.last_name = Some("Anders".into());
        assert!(!stale.identity_adopted_for_current_payer());
    }

    #[test]
    fn the_cabinet_needs_the_invoice_recipient_and_the_route_of_whoever_answers() {
        // Where the invoice goes is the invoice recipient's
        // (`lead_invoice_recipient::missing`), never section 7's.
        assert_eq!(
            portal_missing_billing(None, PaymentRouteBy::Patient),
            ["payment_method", "via_third_party"]
        );
        assert!(portal_missing_billing(None, PaymentRouteBy::Payer).is_empty());
        let own = from_input(&input("self")).unwrap();
        let other = apply_billing_patch(
            &own,
            &patch(json!({
                "payment_method": "bank_transfer",
                "via_third_party": true
            })),
        )
        .unwrap();
        assert_eq!(
            portal_missing_billing(Some(&other), PaymentRouteBy::Guardian),
            [
                "account_country",
                "account_holder",
                "bank_name",
                "via_third_party_details"
            ]
        );
        let card = apply_billing_patch(
            &other,
            &patch(json!({
                "payment_method": "card",
                "account_country": "DE",
                "via_third_party": false
            })),
        )
        .unwrap();
        assert_eq!(
            portal_missing_billing(Some(&card), PaymentRouteBy::Patient),
            ["account_holder"],
            "the bank is optional for a card"
        );
        // An older "other" is no answer any more, with or without words.
        let described = Declaration {
            payment_method: Some("other".into()),
            payment_method_details: None,
            ..card.clone()
        };
        assert_eq!(
            portal_missing_billing(Some(&described), PaymentRouteBy::Patient),
            ["payment_method"]
        );
        let complete =
            apply_billing_patch(&described, &patch(json!({ "payment_method": "cash" }))).unwrap();
        assert!(portal_missing_billing(Some(&complete), PaymentRouteBy::Patient).is_empty());

        // What the cabinet and staff see of it.
        let shown = complete.billing_portal_json(PaymentRouteBy::Patient, Some("Anna Muster"));
        assert_eq!(shown["payer_declared"], false);
        assert_eq!(shown["payment_route_by"], "patient");
        assert_eq!(shown["account_holder_suggestion"], "Anna Muster");
        assert_eq!(shown["payment_method"], "cash");
        assert!(shown.get("invoice_vat_id").is_none());
        let staff = complete.billing_staff_json(PaymentRouteBy::Patient);
        assert_eq!(staff["compliance_flags"], json!(["cash_payment"]));
        assert!(staff["invoice_vat_id"].is_null());
        assert!(staff.get("payer_declared").is_none());
        let empty = portal_billing_payload(None, PaymentRouteBy::Payer, None);
        assert!(empty["invoice_to"].is_null());
        assert_eq!(empty["payment_route_by"], "payer");
        assert!(empty["account_holder_suggestion"].is_null());
        // The payer's own answer stays with the payer: a cabinet that is not
        // asked for it sees none of section 8 (phase 3a).
        let hidden = complete.billing_portal_json(PaymentRouteBy::Payer, None);
        for key in [
            "payment_method",
            "payment_method_details",
            "account_country",
            "account_holder",
            "bank_name",
            "via_third_party",
            "via_third_party_details",
        ] {
            assert!(hidden[key].is_null(), "{key}");
        }
        assert_eq!(hidden["payment_route_by"], "payer");
    }

    fn refused_funds(result: Result<Declaration, PortalFundsError>) -> &'static str {
        match result {
            Err(PortalFundsError::Invalid { field, .. }) => field,
            other => panic!("expected a refused field, got {other:?}"),
        }
    }

    fn set(value: &str) -> Option<Option<String>> {
        Some(Some(value.to_string()))
    }

    #[test]
    fn the_self_payer_states_one_source_of_funds_and_staff_need_not_repeat_it() {
        let own = Declaration {
            payer_kind: PAYER_KIND_SELF.into(),
            ..Declaration::default()
        };
        assert!(own.missing().contains(&PayerReason::SourceOfFundsMissing));
        let stated = apply_funds_patch(
            &own,
            &PortalFundsPatch {
                funds_source: set(" income "),
                funds_description: set("  Gehalt als Lehrerin \n seit 2010  "),
                ..PortalFundsPatch::default()
            },
        )
        .unwrap();
        assert_eq!(stated.self_funds_source.as_deref(), Some("income"));
        assert_eq!(
            stated.self_funds_description.as_deref(),
            Some("Gehalt als Lehrerin \n seit 2010")
        );
        assert_eq!(
            changed_funds_fields(&own, &stated),
            ["funds_source", "funds_description"]
        );
        // The lead's statement is the declaration's source of funds as well.
        assert!(stated.source_of_funds_stated(None));
        assert!(
            !stated
                .missing()
                .contains(&PayerReason::SourceOfFundsMissing)
        );
        assert_eq!(stated.to_json()["self_funds_source"], "income");
        // "Other" without words is no statement for staff.
        let other = apply_funds_patch(
            &stated,
            &PortalFundsPatch {
                funds_source: set("other"),
                funds_description: Some(None),
                ..PortalFundsPatch::default()
            },
        )
        .unwrap();
        assert!(!other.source_of_funds_stated(None));
        assert_ne!(stated.funds_marker_value(), other.funds_marker_value());

        // Refused: a code of the old list, an organisation's source, too
        // many words; the payer's funds while the patient pays.
        for value in ["employment", "loan", "income,savings"] {
            assert_eq!(
                refused_funds(apply_funds_patch(
                    &own,
                    &PortalFundsPatch {
                        funds_source: set(value),
                        ..PortalFundsPatch::default()
                    }
                )),
                "funds_source",
                "{value}"
            );
        }
        assert_eq!(
            refused_funds(apply_funds_patch(
                &own,
                &PortalFundsPatch {
                    funds_description: set(&"x".repeat(2001)),
                    ..PortalFundsPatch::default()
                }
            )),
            "funds_description"
        );
        assert!(matches!(
            apply_funds_patch(
                &own,
                &PortalFundsPatch {
                    payer_funds_source: set("savings"),
                    ..PortalFundsPatch::default()
                }
            ),
            Err(PortalFundsError::NotThirdParty)
        ));

        // A staff save keeps the statement while the patient pays; a third
        // party drops it.
        let resaved =
            declaration_from_input(&input(PAYER_KIND_SELF), Some(&stated), today()).unwrap();
        assert_eq!(resaved.self_funds_source, stated.self_funds_source);
        assert_eq!(
            resaved.self_funds_description,
            stated.self_funds_description
        );
        let third =
            declaration_from_input(&input(PAYER_KIND_THIRD_PARTY), Some(&stated), today()).unwrap();
        assert!(third.self_funds_source.is_none());
        assert!(third.self_funds_description.is_none());
    }

    #[test]
    fn the_patient_states_what_he_knows_of_the_payers_funds_for_the_same_payer() {
        let third = from_input(&input(PAYER_KIND_THIRD_PARTY)).unwrap();
        assert!(matches!(
            apply_funds_patch(
                &third,
                &PortalFundsPatch {
                    funds_source: set("savings"),
                    ..PortalFundsPatch::default()
                }
            ),
            Err(PortalFundsError::NotSelf)
        ));
        let stated = apply_funds_patch(
            &third,
            &PortalFundsPatch {
                payer_funds_source: set("inheritance_gift"),
                payer_funds_description: set("Erbe der Großmutter"),
                ..PortalFundsPatch::default()
            },
        )
        .unwrap();
        assert_eq!(
            stated.payer_funds_source_stated.as_deref(),
            Some("inheritance_gift")
        );
        assert_eq!(
            changed_funds_fields(&third, &stated),
            ["payer_funds_source", "payer_funds_description"]
        );
        // The patient's words are no declaration of the payer.
        let funds = super::super::lead_funds::lead_funds(Some(&stated), None);
        assert_eq!(funds.relevant().sources, ["employment"], "staff's entry");
        assert_eq!(funds.relevant().entered_by, Some("staff"));
        assert!(funds.payer_stated_by_patient.is_some());
        assert_eq!(
            stated.to_json()["payer_funds_description_stated"],
            "Erbe der Großmutter"
        );
        // Kept for the same payer, gone with another one or a self-payer.
        let same =
            declaration_from_input(&input(PAYER_KIND_THIRD_PARTY), Some(&stated), today()).unwrap();
        assert_eq!(
            same.payer_funds_source_stated,
            stated.payer_funds_source_stated
        );
        let mut other_person = input(PAYER_KIND_THIRD_PARTY);
        other_person.first_name = Some("Mia".into());
        let other = declaration_from_input(&other_person, Some(&stated), today()).unwrap();
        assert!(other.payer_funds_source_stated.is_none());
        assert!(other.payer_funds_description_stated.is_none());
        let own = declaration_from_input(&input(PAYER_KIND_SELF), Some(&stated), today()).unwrap();
        assert!(own.payer_funds_source_stated.is_none());
    }

    #[test]
    fn the_first_circle_is_spouse_parent_and_child() {
        let person = |kind: Option<&str>| Declaration {
            payer_kind: PAYER_KIND_THIRD_PARTY.into(),
            payer_type: Some(PAYER_TYPE_PERSON.into()),
            relationship_kind: kind.map(str::to_string),
            ..Declaration::default()
        };
        for kind in ["spouse", "parent", "child"] {
            assert!(!outside_first_circle(Some(&person(Some(kind)))), "{kind}");
        }
        for kind in [
            "sibling",
            "grandparent",
            "relative",
            "employer",
            "friend",
            "business_partner",
            "other",
        ] {
            assert!(outside_first_circle(Some(&person(Some(kind)))), "{kind}");
            assert!(RELATIONSHIP_KINDS.contains(&kind));
        }
        // Not stated yet: the cabinet asks the relationship first.
        assert!(!outside_first_circle(Some(&person(None))));
        // A company, an organisation or an insurer is always outside.
        let company = Declaration {
            payer_type: Some("company".into()),
            ..person(Some("parent"))
        };
        assert!(outside_first_circle(Some(&company)));
        let own = Declaration {
            payer_kind: PAYER_KIND_SELF.into(),
            ..Declaration::default()
        };
        assert!(!outside_first_circle(Some(&own)));
        assert!(!outside_first_circle(None));
        // The two new kinds are accepted and named on the order payer.
        let mut sister = input(PAYER_KIND_THIRD_PARTY);
        sister.relationship_kind = Some(Some("sibling".into()));
        let declaration = from_input(&sister).unwrap();
        assert_eq!(
            declaration.relationship_label().as_deref(),
            Some("Bruder/Schwester")
        );
        assert_eq!(
            stated_funds_source_label("asset_sale"),
            "Verkauf von Vermögenswerten"
        );
    }

    #[test]
    fn a_third_party_needs_its_contact_data_and_keeps_its_messenger() {
        // The e-mail for the own link and a person's country; phone and
        // city the payer states on its link (owner 2026-10-24). An
        // organisation's seat country is asked with the name.
        let bare = from_portal(None, &portal_person()).unwrap();
        assert_eq!(
            portal_missing_contact(Some(&bare)),
            ["payer_email", "payer_country"]
        );
        let mut answer = portal_person();
        answer.email = Some("viktor@example.com".into());
        answer.phone = Some("+49 30 1234".into());
        answer.messenger = Some(Some(" +49 170 5555 ".into()));
        answer.country = Some("at".into());
        answer.city = Some("Wien".into());
        let complete = from_portal(Some(&bare), &answer).unwrap();
        assert!(portal_missing_contact(Some(&complete)).is_empty());
        assert_eq!(complete.messenger.as_deref(), Some("+49 170 5555"));
        assert_eq!(complete.portal_json()["messenger"], "+49 170 5555");
        assert_eq!(complete.to_json()["messenger"], "+49 170 5555");
        let company = PortalPayerInput {
            payer_type: Some("company".into()),
            organisation_name: Some("Beispiel GmbH".into()),
            ..portal("third_party")
        };
        assert_eq!(
            portal_missing_contact(Some(&from_portal(None, &company).unwrap())),
            ["payer_email"]
        );
        assert!(
            portal_missing_contact(Some(&from_portal(None, &portal("self")).unwrap())).is_empty()
        );
        assert!(portal_missing_contact(None).is_empty());
        // An invalid e-mail is refused as before; a messenger over 60 chars.
        let mut invalid = answer.clone();
        invalid.email = Some("no address".into());
        assert_eq!(
            declaration_from_portal(Some(&complete), &invalid, today(), now()),
            Err("payer_email_invalid")
        );
        let mut long = answer.clone();
        long.messenger = Some(Some("1".repeat(61)));
        assert_eq!(
            declaration_from_portal(Some(&complete), &long, today(), now()),
            Err("payer_messenger_too_long")
        );
        assert_eq!(
            portal_field_of("payer_messenger_too_long"),
            "payer_messenger"
        );
        // An older cabinet leaves the key out: the number stays.
        let mut older = answer.clone();
        older.messenger = None;
        let kept = from_portal(Some(&complete), &older).unwrap();
        assert_eq!(kept.messenger, complete.messenger);
        // A staff save without the key keeps it, with `null` clears it.
        let mut staff = input(PAYER_KIND_THIRD_PARTY);
        staff.first_name = Some("Viktor".into());
        staff.last_name = Some("Zahler".into());
        staff.date_of_birth = None;
        let resaved = declaration_from_input(&staff, Some(&complete), today()).unwrap();
        assert_eq!(resaved.messenger, complete.messenger);
        staff.messenger = Some(None);
        let cleared = declaration_from_input(&staff, Some(&complete), today()).unwrap();
        assert_eq!(cleared.messenger, None);
        // Another payer: the number goes.
        let mut other = answer.clone();
        other.first_name = Some("Ben".into());
        other.messenger = None;
        let changed = from_portal(Some(&complete), &other).unwrap();
        assert_eq!(changed.messenger, None);
        // Hidden once the payer answered on the own link.
        assert!(portal_payload(Some(&complete), true)["messenger"].is_null());
        // A row without a number keeps the marker it had before the key.
        assert!(bare.portal_json().get("messenger").is_none());
    }

    /// One source of the patient's funds (owner decision 2026-10-23): staff
    /// correct the lead's record in the AML form, marked as theirs; the lead's
    /// next change is the lead's again; staff's earlier choice is history.
    #[test]
    fn staff_correct_the_leads_own_record_of_the_funds() {
        let lead = Declaration {
            self_funds_source: Some("income".into()),
            self_funds_description: Some("Gehalt".into()),
            self_funds_entered_by: Some("lead".into()),
            source_of_funds: Some("savings".into()),
            ..from_input(&input(PAYER_KIND_SELF)).unwrap()
        };
        // A save without the keys keeps the lead's answer and its author; the
        // staff choice sent by an older client is not written.
        let mut staff = input(PAYER_KIND_SELF);
        staff.self_funds_source = None;
        staff.source_of_funds = Some("asset_sale".into());
        let kept = declaration_from_input(&staff, Some(&lead), today()).unwrap();
        assert_eq!(kept.self_funds_source.as_deref(), Some("income"));
        assert_eq!(kept.self_funds_entered_by.as_deref(), Some("lead"));
        assert_eq!(kept.source_of_funds.as_deref(), Some("savings"));
        assert!(kept.source_of_funds_stated(None));

        // Staff correct the record itself.
        staff.self_funds_source = Some(Some("other".into()));
        staff.self_funds_description = Some(Some(" Verkauf eines Autos ".into()));
        let corrected = declaration_from_input(&staff, Some(&lead), today()).unwrap();
        assert_eq!(corrected.self_funds_source.as_deref(), Some("other"));
        assert_eq!(
            corrected.self_funds_description.as_deref(),
            Some("Verkauf eines Autos")
        );
        assert_eq!(corrected.self_funds_entered_by.as_deref(), Some("staff"));
        assert_eq!(corrected.to_json()["self_funds_entered_by"], "staff");
        let funds = super::super::lead_funds::lead_funds(Some(&corrected), None);
        assert_eq!(
            funds.relevant().text().as_deref(),
            Some("Sonstiges: Verkauf eines Autos")
        );
        // The same values again change nothing, also not the author.
        let same = declaration_from_input(&staff, Some(&corrected), today()).unwrap();
        assert_eq!(same, corrected);
        // A source outside the cabinet's list is refused.
        staff.self_funds_source = Some(Some("employment".into()));
        assert_eq!(
            declaration_from_input(&staff, Some(&lead), today()),
            Err("self_funds_source_invalid")
        );
        // Emptied: nothing stated, no author, the source is missing again.
        staff.self_funds_source = Some(None);
        staff.self_funds_description = Some(None);
        let emptied = declaration_from_input(&staff, Some(&lead), today()).unwrap();
        assert_eq!(emptied.self_funds_entered_by, None);
        assert!(!emptied.source_of_funds_stated(None));
        assert_eq!(
            emptied.missing(),
            [PayerReason::SourceOfFundsMissing],
            "staff's earlier choice does not count"
        );

        // The lead changes the corrected record in the cabinet: the lead's again.
        let relabelled = apply_funds_patch(
            &corrected,
            &PortalFundsPatch {
                funds_description: Some(Some("Verkauf meines Autos".into())),
                ..PortalFundsPatch::default()
            },
        )
        .unwrap();
        assert_eq!(relabelled.self_funds_entered_by.as_deref(), Some("lead"));

        // The keys are ignored while somebody else pays.
        let mut third = input(PAYER_KIND_THIRD_PARTY);
        third.self_funds_source = Some(Some("income".into()));
        let third = declaration_from_input(&third, Some(&lead), today()).unwrap();
        assert_eq!(third.self_funds_source, None);
        assert_eq!(third.self_funds_entered_by, None);
    }

    /// The payer's funds are the payer's sent statement; staff's entry stands
    /// in only until the payer answered (owner decision 2026-10-23).
    #[test]
    fn the_payers_statement_states_the_payers_funds() {
        let mut staff = input(PAYER_KIND_THIRD_PARTY);
        staff.source_of_funds = None;
        let declaration = informed(from_input(&staff).unwrap());
        assert!(
            declaration
                .missing_with(true, None)
                .contains(&PayerReason::SourceOfFundsMissing)
        );
        let sent = super::super::lead_funds::StatementFunds {
            sources: vec!["employment".into()],
            description: None,
        };
        assert!(
            !declaration
                .missing_with(true, Some(&sent))
                .contains(&PayerReason::SourceOfFundsMissing)
        );
        // What the patient said of the payer's funds is no answer.
        let patient_words = Declaration {
            payer_funds_source_stated: Some("savings".into()),
            payer_funds_description_stated: Some("Ersparnisse".into()),
            ..declaration.clone()
        };
        assert!(!patient_words.source_of_funds_stated(None));
        // Staff's entry while the payer has not answered.
        let stand_in = Declaration {
            source_of_funds: Some("savings".into()),
            ..declaration
        };
        assert!(stand_in.source_of_funds_stated(None));
        assert!(stand_in.missing_with(false, None).is_empty());
    }
}
