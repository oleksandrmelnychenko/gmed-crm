//! Who an invoice is addressed to and paid by (Rechnungsempfänger, Zahler).
//!
//! A payer is one whole record: a relative (patient relation), another
//! patient record, or a free-text contact, with its own e-mail and postal
//! address. A new invoice takes the payer of its head order (a family order
//! paid by one person), else of its own order, else the patient's default
//! payer relation, else what the patient's payer declaration says (the
//! lead's "Кто платит" and "where does the invoice go", kept with the
//! patient after conversion), else the contracting party when that is the
//! patient's legal representatives (a minor's parents). The record is taken
//! as a whole, never mixed field by field from different people.
//!
//! Two chains read the same steps ([`inherited_invoice_payer`] and
//! [`inherited_cost_bearer`]): the recipient chain follows section 7 of the
//! lead's form — "to me" skips the Kostenübernehmer the declaration itself
//! wrote on the order and names nobody, "to another address" names the party
//! at that address (role [`PAYER_ROLE_INVOICE_ADDRESS`], no Kostenübernehmer)
//! —, the cost-bearer chain ignores it: the Einzelauftrag, the
//! Kostenübernahmeerklärung and the `payer` signer keep naming the third
//! party who joins the debt, wherever the invoice goes.
//!
//! The recipient is resolved by the database function
//! `invoice_recipient_resolve`; when the declaration names it, a draft's
//! recipient also carries the e-mail for invoices and the USt-IdNr. and
//! Steuernummer of section 7 ([`add_declared_recipient_details`]). It is
//! frozen into `recipient_snapshot` when the invoice is released;
//! [`release_recipient_snapshot`] checks it first:
//! a full postal address (§ 14 Abs. 4 Nr. 1 UStG), a minor patient as
//! recipient, a recipient other than the contracting party, and advances of
//! the order billed to someone else (§ 14 Abs. 5 Satz 2 UStG). See
//! `docs/architecture/invoice-payer-model_ua.md`.

use axum::{
    Json,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

use super::{
    coded_err, document, ensure_invoice_access, err, load_invoice_detail, normalize_optional,
};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::lead_payer;
use crate::services::contracting_party::{self, ContractingParty, PartyKind, is_minor_on};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;

/// The recipient as `invoice_recipient_resolve` builds it, for readers
/// outside the invoice module (the patient card's payer summary).
pub(crate) use document::{InvoiceRecipient, missing_address_parts};

/// The portal's view of a minor's invoice (owner decision 2026-11-13): for a
/// parent signed in through the guardian link (`patient_assignments.source =
/// 'lead_guardian'`), an invoice addressed to a relation of the patient that
/// is not this parent — the contracting parent — is paid by that person, not
/// by the viewer. The viewer's own relations: the trusted contact the
/// guardian access was granted for (copied to the relation at conversion as
/// `source_contact_id`), the viewer's own patient record, or the login's
/// e-mail. Only when one of them is found among the patient's relations, so a
/// login that cannot be matched keeps seeing its invoices as its own.
///
/// `invoice` is the alias of the `invoices` row, `viewer` the SQL expression
/// (a bind parameter) of the signed-in user's id; NULL is never the viewer.
/// The SQL boolean is false for staff (no viewer).
pub(crate) fn other_representative_payer_sql(invoice: &str, viewer: &str) -> String {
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

pub(crate) const PAYER_ROLE_CONTRACTING_PARTY: &str = "contracting_party";
pub(crate) const PAYER_ROLE_COST_BEARER: &str = "cost_bearer";
/// The contracting party itself at another address (the lead's "invoice to
/// another address", phase 2): not a Kostenübernehmer — no Schuldbeitritt, no
/// Kostenübernahmeerklärung, no confirmation at release, never written on an
/// order by the declaration, and left out of the documents' payer fallback.
/// Only under the party's own name: another name at that address is a third
/// party and is identified like one before the release (owner 2026-11-10,
/// [`later_payer_missing`]).
pub(crate) const PAYER_ROLE_INVOICE_ADDRESS: &str = "invoice_address";

/// One payer as stored on an order or invoice.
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
    /// The box "Организация" of the payer dialogs for the free-text contact
    /// (`payer_contact_is_organisation`, 2026-10-12): the sanctions screening
    /// takes the contact for an organisation (`Some(true)`) or a person
    /// (`Some(false)`); `None` without a contact name and for rows from
    /// before the box — the legal form in the name decides then
    /// ([`crate::sanctions::screening::contact_name_is_organisation`]).
    pub contact_is_organisation: Option<bool>,
}

/// Select list of the payer columns of `alias`, prefixed with `prefix`.
pub(crate) fn payer_columns(alias: &str, prefix: &str) -> String {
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
    /// Someone other than the patient is named.
    pub fn is_set(&self) -> bool {
        self.payer_patient_id.is_some()
            || self.payer_patient_relation_id.is_some()
            || self.contact_name.is_some()
    }

    fn has_own_address(&self) -> bool {
        self.address_supplement.is_some()
            || self.address_street.is_some()
            || self.address_zip.is_some()
            || self.address_city.is_some()
            || self.address_country.is_some()
    }

    /// Reads the columns selected with [`payer_columns`].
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

    /// Audit form: who pays, without free-text notes.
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

    /// The same payer apart from the organisation box: an order the payer
    /// declaration wrote before the box existed keeps counting as written by
    /// the declaration.
    pub fn same_apart_from_organisation_box(&self, other: &Self) -> bool {
        Self {
            contact_is_organisation: other.contact_is_organisation,
            ..self.clone()
        } == *other
    }

    /// The organisation box as the payer dialogs show it: the stored answer,
    /// else how the screening takes the contact name (legal form); `None`
    /// without a contact name.
    pub fn contact_is_organisation_shown(&self) -> Option<bool> {
        contact_organisation_shown(self.contact_name.clone(), self.contact_is_organisation)
    }

    /// An older client sends no answer: a contact under the same name keeps
    /// the stored one.
    pub fn keep_organisation_answer_of(&mut self, previous: &Self) {
        if self.contact_is_organisation.is_none()
            && self.contact_name.is_some()
            && self.contact_name == previous.contact_name
        {
            self.contact_is_organisation = previous.contact_is_organisation;
        }
    }
}

/// The organisation box of a free-text payer contact as the order and
/// invoice payer dialogs show it: the stored `answer`, else how the sanctions
/// screening takes the name (legal form, a single word); `None` without a
/// contact name.
pub(crate) fn contact_organisation_shown(
    contact_name: Option<String>,
    answer: Option<bool>,
) -> Option<bool> {
    let name = contact_name.filter(|name| !name.trim().is_empty())?;
    Some(answer.unwrap_or_else(|| crate::sanctions::screening::contact_name_is_organisation(&name)))
}

/// A valid e-mail address (`crate::email_address`).
pub(crate) fn is_plausible_email(value: &str) -> bool {
    crate::email_address::is_valid_email(value)
}

/// Payer fields as sent by the order and invoice payer dialogs.
#[derive(Deserialize, Default)]
pub(crate) struct PayerInput {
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
    /// The free-text contact is an organisation (box "Организация"); kept
    /// only with a contact name.
    pub payer_contact_is_organisation: Option<bool>,
    /// Patient number (`P-…`) of a payer patient record, for dialogs without
    /// a patient picker; used when `payer_patient_id` is not given.
    pub payer_patient_pid: Option<String>,
    /// Counterparty recipient links and B2B / EN 16931 fields.
    pub recipient_provider_id: Option<Uuid>,
    pub recipient_provider_doctor_id: Option<Uuid>,
    pub recipient_entity_type: Option<String>,
    pub recipient_entity_id: Option<Uuid>,
    pub payer_vat_id: Option<String>,
    pub payer_tax_number: Option<String>,
    pub payer_buyer_reference: Option<String>,
}

impl PayerInput {
    /// Turns `payer_patient_pid` into `payer_patient_id`. `Err` when no patient
    /// has that number.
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

/// Response for [`PayerInput::resolve_patient_pid`] failures.
pub(crate) fn payer_pid_error(error: Option<sqlx::Error>) -> axum::response::Response {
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

/// Normalizes and validates a payer: `Err((code, message))` for a 422.
pub(crate) fn payer_from_input(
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
        // Without a payer the patient receives the invoice.
        record = PayerRecord::default();
    }
    Ok(record)
}

/// Checks that a relation belongs to the patient and a payer patient exists.
pub(crate) async fn validate_payer_links(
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

/// Carries a payer chosen for one patient over to an invoice of another
/// patient of the same family order. A relation is patient-scoped: a relative
/// with a patient record becomes that record, a relative without one becomes
/// a contact with the relation's name, e-mail, phone and address.
pub(crate) async fn adapt_payer_to_patient(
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
                            // The relation's own answer to the organisation
                            // box goes with its name.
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

/// The payer a new invoice starts with, and where it came from.
#[derive(Clone, Debug, Default)]
pub struct InheritedPayer {
    pub record: PayerRecord,
    /// `head_order`, `order`, `default_payer`, `payer_declaration`,
    /// `invoice_address` (the declaration's "to another address", recipient
    /// chain only), `contracting_party` or `none`.
    pub source: &'static str,
    /// A minor patient would receive the invoice: the creation answer warns
    /// and the release asks for confirmation.
    pub minor_without_payer: bool,
}

/// The recipient a new invoice inherits (see the module documentation):
/// the chain that follows where the lead said the invoice should go.
pub async fn inherited_invoice_payer(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    patient_id: Uuid,
) -> Result<InheritedPayer, sqlx::Error> {
    inherit(conn, order_id, patient_id, true).await
}

/// The Kostenübernehmer of an order (the Einzelauftrag, the
/// Kostenübernahmeerklärung, the `payer` signer): the same steps without
/// section 7 of the lead's form — the order payer counts whatever the lead
/// said about the invoice, the declaration names its third party or nobody.
pub async fn inherited_cost_bearer(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    patient_id: Uuid,
) -> Result<InheritedPayer, sqlx::Error> {
    inherit(conn, order_id, patient_id, false).await
}

/// Whether the declaration asks to skip the Kostenübernehmer it wrote on the
/// order itself ("to me" or "to another address") and what it names instead:
/// the party at the other address, the third party, or nobody.
struct DeclaredRecipient {
    /// The Kostenübernehmer record the declaration syncs onto the lead's
    /// orders (`notes` are taken from the order record it is compared with).
    synced: Option<lead_payer::Declaration>,
    /// A minor's paying parent as the declaration writes it on the orders
    /// (role `contracting_party`, owner decision 2026-10-19): with section 7
    /// "to another address" or "to me" it is skipped like the third party.
    synced_parent: Option<PayerRecord>,
    record: Option<PayerRecord>,
    source: &'static str,
}

async fn inherit(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    patient_id: Uuid,
    recipient: bool,
) -> Result<InheritedPayer, sqlx::Error> {
    let declared_full = lead_payer::patient_declaration(conn, patient_id).await?;
    // The paying parent's order record, for the recipient chain only.
    let synced_parent = match declared_full.as_ref() {
        Some(declared)
            if recipient
                && matches!(
                    declared.declaration.invoice_to.as_deref(),
                    Some(lead_payer::INVOICE_TO_OTHER | lead_payer::INVOICE_TO_SELF)
                )
                && (declared.declaration.is_representative()
                    || declared.declaration.is_third_party()) =>
        {
            let on = crate::app_time::date_of(declared.converted_at);
            crate::routes::lead_representatives::load_on(conn, declared.lead_id, on)
                .await?
                .and_then(|loaded| {
                    declared
                        .declaration
                        .representative_payer_record(&loaded.representation, None)
                })
        }
        _ => None,
    };
    let legal_form = match declared_full.as_ref() {
        Some(declared) => lead_payer::payer_legal_form(conn, declared.lead_id).await?,
        None => None,
    };
    let declared = match declared_full.map(|declared| declared.declaration) {
        Some(declaration) => {
            let invoice_to = declaration.invoice_to.as_deref();
            let other = recipient && invoice_to == Some(lead_payer::INVOICE_TO_OTHER);
            let to_self = recipient && invoice_to == Some(lead_payer::INVOICE_TO_SELF);
            let address = other
                .then(|| invoice_address_record(&declaration))
                .flatten();
            let (record, source) = if let Some(address) = address {
                (Some(address), "invoice_address")
            } else if to_self || other {
                // "To me", or another address without a name: nobody from
                // the declaration; the contracting party decides.
                (None, "payer_declaration")
            } else {
                (
                    declaration.order_payer_record(None, legal_form.as_deref()),
                    "payer_declaration",
                )
            };
            DeclaredRecipient {
                synced: (to_self || other).then_some(declaration),
                synced_parent,
                record,
                source,
            }
        }
        None => DeclaredRecipient {
            synced: None,
            synced_parent: None,
            record: None,
            source: "payer_declaration",
        },
    };

    if let Some(order_id) = order_id {
        let sql = format!(
            "SELECT {}, {} FROM orders o LEFT JOIN orders h ON h.id = o.head_order_id WHERE o.id = $1",
            payer_columns("o", "own_"),
            payer_columns("h", "head_"),
        );
        if let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(order_id)
            .fetch_optional(&mut *conn)
            .await?
        {
            for (prefix, source) in [("head_", "head_order"), ("own_", "order")] {
                let record = PayerRecord::from_row(&row, prefix);
                if !record.is_set() {
                    continue;
                }
                // The Kostenübernehmer the declaration itself wrote on the
                // order is not where the lead wants the invoice; a payer
                // staff set or corrected on the order wins. An order written
                // before the legal form joined the name counts as written too.
                if declared.synced.as_ref().is_some_and(|declaration| {
                    [legal_form.as_deref(), None].into_iter().any(|form| {
                        declaration
                            .order_payer_record(record.notes.clone(), form)
                            .is_some_and(|written| {
                                written.same_apart_from_organisation_box(&record)
                            })
                    })
                }) {
                    continue;
                }
                if declared.synced_parent.as_ref().is_some_and(|written| {
                    PayerRecord {
                        notes: record.notes.clone(),
                        ..written.clone()
                    }
                    .same_apart_from_organisation_box(&record)
                }) {
                    continue;
                }
                let record = adapt_payer_to_patient(conn, record, patient_id).await?;
                let record = party_relation_of_contact(conn, record, patient_id, order_id).await?;
                if record.is_set() {
                    return Ok(InheritedPayer {
                        record,
                        source,
                        minor_without_payer: false,
                    });
                }
            }
        }
    }

    let party =
        contracting_party::resolve(conn, patient_id, order_id, None, crate::app_time::today())
            .await?;
    let default_relation = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM patient_relations WHERE patient_id = $1 AND is_default_payer",
    )
    .bind(patient_id)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(relation_id) = default_relation {
        let is_party = party.kind == PartyKind::LegalRepresentatives
            && party
                .representatives
                .iter()
                .any(|representative| representative.relation_id == relation_id);
        return Ok(InheritedPayer {
            record: PayerRecord {
                payer_patient_relation_id: Some(relation_id),
                payer_role: is_party.then(|| PAYER_ROLE_CONTRACTING_PARTY.to_string()),
                ..PayerRecord::default()
            },
            source: "default_payer",
            minor_without_payer: false,
        });
    }
    // What the patient's payer declaration says (the lead's "Кто платит"
    // and, for the recipient, "where does the invoice go"): the party at
    // another address, or the third party as a free-text contact with the
    // declared address — the record the declaration wrote on the lead's
    // orders. "To me" and a self-payer declaration set nothing; the steps
    // below decide then.
    if let Some(record) = declared.record {
        return Ok(InheritedPayer {
            record,
            source: declared.source,
            minor_without_payer: false,
        });
    }
    if party.kind == PartyKind::LegalRepresentatives
        && let Some(representative) = party.billing_representative()
    {
        return Ok(InheritedPayer {
            record: PayerRecord {
                payer_patient_relation_id: Some(representative.relation_id),
                payer_role: Some(PAYER_ROLE_CONTRACTING_PARTY.to_string()),
                ..PayerRecord::default()
            },
            source: "contracting_party",
            minor_without_payer: false,
        });
    }
    Ok(InheritedPayer {
        record: PayerRecord::default(),
        source: "none",
        minor_without_payer: party.patient_is_minor,
    })
}

/// A minor's paying parent as a lead's declaration writes it on the order —
/// a free-text contact in the role `contracting_party` (owner decision
/// 2026-10-19) — is, once the patient's legal representatives are recorded
/// as relations, the party's own relation of that name: the invoice is then
/// addressed to the contracting party itself, with no Kostenübernehmer and
/// no confirmation of another recipient. Any other record, and a name that
/// matches no representative, stays as it is.
async fn party_relation_of_contact(
    conn: &mut PgConnection,
    record: PayerRecord,
    patient_id: Uuid,
    order_id: Uuid,
) -> Result<PayerRecord, sqlx::Error> {
    if record.payer_role.as_deref() != Some(PAYER_ROLE_CONTRACTING_PARTY)
        || record.payer_patient_relation_id.is_some()
        || record.payer_patient_id.is_some()
    {
        return Ok(record);
    }
    let Some(name) = record.contact_name.clone() else {
        return Ok(record);
    };
    let party = contracting_party::resolve(
        conn,
        patient_id,
        Some(order_id),
        None,
        crate::app_time::today(),
    )
    .await?;
    if party.kind != PartyKind::LegalRepresentatives {
        return Ok(record);
    }
    Ok(
        match party
            .representatives
            .iter()
            .find(|representative| same_name(&representative.name, &name))
        {
            Some(representative) => PayerRecord {
                payer_patient_relation_id: Some(representative.relation_id),
                payer_role: Some(PAYER_ROLE_CONTRACTING_PARTY.to_string()),
                notes: record.notes,
                ..PayerRecord::default()
            },
            None => record,
        },
    )
}

/// The party at the other address the declaration names (section 7 of the
/// lead's form, `invoice_to = other`): a free-text contact with that name,
/// e-mail and address, role [`PAYER_ROLE_INVOICE_ADDRESS`]. `None` without a
/// name — the chain then goes on as for "to me".
fn invoice_address_record(declaration: &lead_payer::Declaration) -> Option<PayerRecord> {
    let name = declaration
        .invoice_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())?;
    Some(PayerRecord {
        contact_name: Some(name.to_string()),
        contact_email: declaration.invoice_email.clone(),
        address_supplement: declaration.invoice_address_supplement.clone(),
        address_street: declaration.invoice_street.clone(),
        address_zip: declaration.invoice_zip.clone(),
        address_city: declaration.invoice_city.clone(),
        address_country: declaration.invoice_country.clone(),
        payer_role: Some(PAYER_ROLE_INVOICE_ADDRESS.to_string()),
        ..PayerRecord::default()
    })
}

/// Whom the patient's payer declaration addresses invoices to (section 7 of
/// the lead's form), to recognise that recipient on a draft.
enum DeclaredAddressee {
    /// The contracting party — the patient, a minor's parents: "to me", or a
    /// self-payer who left section 7 open.
    Party,
    /// A free-text contact under this name: the party at the other address,
    /// or the third party who pays ("to the payer", or no answer).
    Named(String),
}

impl DeclaredAddressee {
    /// `None` for another address without a name: the chain then names the
    /// party as for "to me", but the e-mail and the tax numbers were given
    /// for the other address.
    fn of(declaration: &lead_payer::Declaration) -> Option<Self> {
        match declaration.invoice_to.as_deref() {
            Some(lead_payer::INVOICE_TO_SELF) => Some(Self::Party),
            Some(lead_payer::INVOICE_TO_OTHER) => invoice_address_record(declaration)?
                .contact_name
                .map(Self::Named),
            _ if declaration.is_third_party() => declaration.payer_name().map(Self::Named),
            _ => Some(Self::Party),
        }
    }
}

/// The same name, ignoring case and runs of whitespace.
fn same_name(left: &str, right: &str) -> bool {
    let normal = |value: &str| {
        value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let left = normal(left);
    !left.is_empty() && left == normal(right)
}

/// Completes a draft's recipient (as `invoice_recipient_resolve` builds it)
/// with what the patient's payer declaration says about the invoice
/// recipient (section 7 of the lead's form): the e-mail for invoices and the
/// USt-IdNr. and Steuernummer staff added (keys `vat_id`, `tax_number`).
///
/// Only the recipient the declaration names is completed: the contracting
/// party (the patient, a minor's parents) for "to me" and for a self-payer,
/// otherwise a contact under the declared name — the party at the other
/// address or the third party who pays. A payer staff chose instead gets
/// nothing. "To me" replaces the patient's or parents' e-mail; the other
/// address's e-mail fills a contact without one (a staff-entered e-mail
/// stays). The release freezes the result in `recipient_snapshot`; a released
/// invoice keeps what it was issued with.
pub(crate) async fn add_declared_recipient_details(
    conn: &mut PgConnection,
    recipient: &mut Value,
    patient_id: Uuid,
    order_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    if !recipient.is_object() {
        return Ok(());
    }
    let Some(declared) = lead_payer::patient_declaration(conn, patient_id).await? else {
        return Ok(());
    };
    let declaration = declared.declaration;
    let email = normalize_optional(declaration.invoice_email.as_deref());
    let vat_id = normalize_optional(declaration.invoice_vat_id.as_deref());
    let tax_number = normalize_optional(declaration.invoice_tax_number.as_deref());
    if email.is_none() && vat_id.is_none() && tax_number.is_none() {
        return Ok(());
    }
    let Some(addressee) = DeclaredAddressee::of(&declaration) else {
        return Ok(());
    };
    let kind = recipient
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("patient");
    let named_by_declaration = match &addressee {
        DeclaredAddressee::Party if kind == "patient" => true,
        DeclaredAddressee::Party => {
            contracting_party::resolve(conn, patient_id, order_id, None, crate::app_time::today())
                .await?
                .is_recipient(recipient)
        }
        DeclaredAddressee::Named(name) => {
            kind == "contact"
                && recipient
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|recipient_name| same_name(recipient_name, name))
        }
    };
    if !named_by_declaration {
        return Ok(());
    }
    let Some(map) = recipient.as_object_mut() else {
        return Ok(());
    };
    if let Some(email) = email {
        let replace = declaration.invoice_to.as_deref() == Some(lead_payer::INVOICE_TO_SELF);
        let fill = declaration.invoice_to.as_deref() == Some(lead_payer::INVOICE_TO_OTHER)
            && map
                .get("email")
                .and_then(Value::as_str)
                .is_none_or(|current| current.trim().is_empty());
        if replace || fill {
            map.insert("email".into(), json!(email));
        }
    }
    for (key, value) in [("vat_id", vat_id), ("tax_number", tax_number)] {
        if let Some(value) = value {
            map.insert(key.into(), json!(value));
        }
    }
    Ok(())
}

/// Whether the recipient's name is the contracting party's own (trimmed,
/// case-insensitive): the party at another address is still the party, so
/// the invoice names no separate Leistungsempfänger.
pub(crate) fn recipient_is_named_party(
    recipient_name: Option<&str>,
    party: &ContractingParty,
) -> bool {
    let party_name = party.debtor_name().trim().to_lowercase();
    recipient_name
        .map(|name| name.trim().to_lowercase())
        .is_some_and(|name| !name.is_empty() && name == party_name)
}

/// Writes a payer onto an invoice inside the caller's transaction.
pub(crate) async fn store_invoice_payer(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    record: &PayerRecord,
    actor_id: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let updated = sqlx::query(
        r#"UPDATE invoices
           SET payer_patient_id = $2,
               payer_patient_relation_id = $3,
               payer_contact_name = $4,
               payer_contact_email = $5,
               payer_contact_phone = $6,
               payer_contact_relationship = $7,
               payer_notes = $8,
               payer_address_street = $9,
               payer_address_zip = $10,
               payer_address_city = $11,
               payer_address_country = $12,
               payer_role = $13,
               payer_updated_by = COALESCE($14, payer_updated_by),
               payer_updated_at = CASE WHEN $14::uuid IS NULL THEN payer_updated_at ELSE now() END,
               payer_contact_is_organisation = $15,
               payer_address_supplement = $16
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(record.payer_patient_id)
    .bind(record.payer_patient_relation_id)
    .bind(&record.contact_name)
    .bind(&record.contact_email)
    .bind(&record.contact_phone)
    .bind(&record.contact_relationship)
    .bind(&record.notes)
    .bind(&record.address_street)
    .bind(&record.address_zip)
    .bind(&record.address_city)
    .bind(&record.address_country)
    .bind(&record.payer_role)
    .bind(actor_id)
    .bind(record.contact_is_organisation)
    .bind(&record.address_supplement)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if record.is_set()
        && !matches!(
            record.payer_role.as_deref(),
            Some(PAYER_ROLE_INVOICE_ADDRESS | PAYER_ROLE_CONTRACTING_PARTY)
        )
    {
        hide_payer_invoice_from_minor_portal(conn, invoice_id).await?;
    }
    Ok(updated)
}

/// An invoice a third party pays is hidden from a minor patient's portal
/// unless staff already decided on its visibility (owner decision
/// 2026-10-01); adults see their invoices as before.
async fn hide_payer_invoice_from_minor_portal(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE invoices invoice
           SET portal_visible = false,
               pdf_visible_to_patient = false,
               hide_amounts_from_patient = true
           FROM patients patient
           WHERE invoice.id = $1
             AND patient.id = invoice.patient_id
             AND invoice.visibility_updated_at IS NULL
             AND invoice.payer_role IS DISTINCT FROM 'invoice_address'
             AND invoice.payer_role IS DISTINCT FROM 'contracting_party'
             AND patient.birth_date > ($2::date - INTERVAL '18 years')
             -- A parent or guardian who pays is no third party: the invoice
             -- addressed to them stays in the minor's portal, which they use
             -- (owner 2026-11-04 «Показувати», QA A-6).
             AND NOT EXISTS (
                 SELECT 1 FROM patient_relations relation
                 WHERE relation.patient_id = invoice.patient_id
                   AND relation.relation_type IN ('mother', 'father', 'parent', 'guardian')
                   AND (relation.id = invoice.payer_patient_relation_id
                        OR (invoice.payer_patient_id IS NOT NULL
                            AND relation.related_patient_id = invoice.payer_patient_id))
             )"#,
    )
    .bind(invoice_id)
    .bind(crate::app_time::today())
    .execute(conn)
    .await
    .map(|_| ())
}

/// Confirmations a release may carry.
#[derive(Deserialize, Default, Clone, Copy, Debug)]
pub(crate) struct ReleaseConfirmations {
    /// Release an invoice addressed to a minor patient.
    #[serde(default)]
    pub confirm_minor_recipient: bool,
    /// Release an invoice addressed to someone other than the contracting
    /// party without marking the payer as Kostenübernehmer.
    #[serde(default)]
    pub confirm_recipient_not_party: bool,
    /// Release a final invoice whose advances went to another recipient.
    #[serde(default)]
    pub confirm_advance_recipient_mismatch: bool,
}

/// Why a release cannot go ahead (yet).
#[derive(Debug)]
pub(crate) enum ReleaseRecipientBlock {
    /// The recipient lacks name or postal address parts.
    Incomplete(Vec<&'static str>),
    /// Refused outright; no confirmation releases it.
    Refused {
        code: &'static str,
        message: &'static str,
        details: Value,
    },
    /// A warning billing must confirm with `field`.
    NeedsConfirmation {
        code: &'static str,
        message: &'static str,
        field: &'static str,
        details: Value,
    },
    Database(sqlx::Error),
}

impl From<sqlx::Error> for ReleaseRecipientBlock {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl ReleaseRecipientBlock {
    pub fn into_response(self, invoice_id: Uuid) -> axum::response::Response {
        match self {
            Self::Incomplete(missing) => coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recipient_address_incomplete",
                "The invoice recipient needs a full name and postal address with country before release",
                json!({ "missing": missing }),
            ),
            Self::Refused {
                code,
                message,
                details,
            } => coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message, details),
            Self::NeedsConfirmation {
                code,
                message,
                field,
                details,
            } => coded_err(
                StatusCode::CONFLICT,
                code,
                message,
                json!({ "confirm_field": field, "details": details }),
            ),
            Self::Database(error) => {
                tracing::error!(%error, %invoice_id, "check invoice recipient for release");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                )
            }
        }
    }
}

fn confirmation(actor_id: Uuid, at: &str) -> Value {
    json!({ "by": actor_id, "at": at })
}

/// Everything a release checks about the recipient of a draft.
struct RecipientEvaluation {
    live: Value,
    recipient: document::InvoiceRecipient,
    missing: Vec<&'static str>,
    party: ContractingParty,
    payer_role: Option<String>,
    /// A minor patient would receive the invoice.
    minor_recipient: bool,
    /// The recipient is the contracting party.
    is_party: bool,
    /// The patient's first and last name without the academic title the
    /// party's name carries.
    patient_plain_name: String,
    /// Released advances of another recipient that this final invoice bills
    /// (same quote, still open).
    mismatched_advances: Vec<MismatchedAdvance>,
    /// Advances whose recipient record differs only because the same person
    /// is addressed at another address (the patient, and the patient's own
    /// name as invoice address): the same recipient, so billing is not asked;
    /// the release notes their numbers, which is what the settlement reads.
    same_person_advances: Vec<MismatchedAdvance>,
}

/// An advance of another recipient that a final invoice would settle: named
/// to billing before it confirms (QA D2-03).
struct MismatchedAdvance {
    invoice_number: Option<String>,
    recipient_name: Option<String>,
    total_gross: Decimal,
    paid_gross: Decimal,
    /// What the recipient of the advance still owes on it (never the amount
    /// that is merely not yet deducted in a final invoice).
    open_gross: Decimal,
}

/// Whether an advance and the final invoice name the same person although
/// their recipient records differ: the same name on both, and neither of
/// them a Kostenübernehmer (a third party stays another recipient even under
/// an equal name). The credit transfer between two invoices compares its two
/// recipients with the same rule (release QA D R-02).
pub(super) fn advance_names_same_person(
    advance_name: Option<&str>,
    advance_role: Option<&str>,
    recipient_name: &str,
    recipient_role: Option<&str>,
) -> bool {
    advance_role != Some(PAYER_ROLE_COST_BEARER)
        && recipient_role != Some(PAYER_ROLE_COST_BEARER)
        && advance_name.is_some_and(|name| same_name(name, recipient_name))
}

impl MismatchedAdvance {
    fn to_json(&self) -> Value {
        json!({
            "invoice_number": self.invoice_number,
            "recipient_name": self.recipient_name,
            "total_gross": crate::money::money_string(self.total_gross),
            "paid_gross": crate::money::money_string(self.paid_gross),
            "open_gross": crate::money::money_string(self.open_gross),
        })
    }
}

fn mismatched_numbers(advances: &[MismatchedAdvance]) -> Vec<Option<String>> {
    advances
        .iter()
        .map(|advance| advance.invoice_number.clone())
        .collect()
}

fn mismatched_json(advances: &[MismatchedAdvance]) -> Vec<Value> {
    advances.iter().map(MismatchedAdvance::to_json).collect()
}

impl RecipientEvaluation {
    /// Addressed to someone other than the party and marked neither as
    /// Kostenübernehmer nor as the party's other address (a minor recipient
    /// is asked about separately).
    fn needs_party_confirmation(&self) -> bool {
        !self.is_party
            && !self.minor_recipient
            && !matches!(
                self.payer_role.as_deref(),
                Some(PAYER_ROLE_COST_BEARER | PAYER_ROLE_INVOICE_ADDRESS)
            )
    }

    /// The Leistungsempfänger line of the invoice: the contracting party
    /// when the invoice is addressed to somebody else; not when the recipient
    /// is the party under its own name at another address (§ 14 Abs. 4 Nr. 1
    /// UStG names the same person once).
    fn service_recipient_name(&self) -> Option<String> {
        if self.is_party || recipient_is_named_party(Some(&self.recipient.name), &self.party) {
            None
        } else {
            Some(self.party.debtor_name())
        }
    }

    /// Whether a recipient in the role [`PAYER_ROLE_INVOICE_ADDRESS`] is what
    /// the role says — the contracting party at another address: it carries
    /// the party's name ([`recipient_is_named_party`]), the patient's name
    /// without the title when the patient contracts, or the name of one of
    /// the legal representatives (compared as [`party_relation_of_contact`]
    /// does). Any other name at that address is a third party.
    fn invoice_address_names_party(&self) -> bool {
        invoice_address_names_party(&self.recipient.name, &self.party, &self.patient_plain_name)
    }

    /// The release was refused, or will be, only because the "invoice
    /// address" carries another name than the contracting party.
    fn invoice_address_of_third_party(&self) -> bool {
        self.payer_role.as_deref() == Some(PAYER_ROLE_INVOICE_ADDRESS)
            && !self.is_party
            && !self.invoice_address_names_party()
    }
}

fn invoice_address_names_party(
    recipient_name: &str,
    party: &ContractingParty,
    patient_plain_name: &str,
) -> bool {
    recipient_is_named_party(Some(recipient_name), party)
        || (party.kind != PartyKind::LegalRepresentatives
            && same_name(recipient_name, patient_plain_name))
        || party
            .representatives
            .iter()
            .any(|representative| same_name(&representative.name, recipient_name))
}

/// Whether a recipient in the role [`PAYER_ROLE_CONTRACTING_PARTY`] that is
/// not the party by its record (`is_party`) is still a person the record
/// knows as the contracting party (owner 2026-11-10; before, one confirmation
/// released an invoice to any free-text name in this role):
///
/// - the party's own name ([`invoice_address_names_party`]);
/// - for a minor or a represented patient: a parent or guardian among the
///   patient's relations;
/// - a representative of the converted lead while the lead was a minor — the
///   paying parent the declaration wrote on the order as a free-text contact
///   before the parents became relations
///   (`Declaration::representative_payer_record`).
///
/// A name that matches none of them is a third party. Old records with a
/// parent typed by hand and neither relation nor lead behind it get the
/// third-party check.
async fn contracting_role_names_party(
    conn: &mut PgConnection,
    evaluation: &RecipientEvaluation,
) -> Result<bool, sqlx::Error> {
    let name = evaluation.recipient.name.as_str();
    let party = &evaluation.party;
    if invoice_address_names_party(name, party, &evaluation.patient_plain_name) {
        return Ok(true);
    }
    let comparable = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if comparable.is_empty() {
        return Ok(false);
    }
    if party.patient_is_minor || party.kind != PartyKind::Patient {
        let related = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1
                   FROM patient_relations relation
                   LEFT JOIN patients person ON person.id = relation.related_patient_id
                   WHERE relation.patient_id = $1
                     AND relation.relation_type IN ('mother', 'father', 'parent', 'guardian')
                     AND lower(regexp_replace(btrim(COALESCE(
                             NULLIF(btrim(relation.related_name), ''),
                             concat_ws(' ', person.first_name, person.last_name)
                         )), '\s+', ' ', 'g')) = $2
               )"#,
        )
        .bind(party.patient_id)
        .bind(&comparable)
        .fetch_one(&mut *conn)
        .await?;
        if related {
            return Ok(true);
        }
    }
    let Some(declared) = lead_payer::patient_declaration(conn, party.patient_id).await? else {
        return Ok(false);
    };
    let on = crate::app_time::date_of(declared.converted_at);
    Ok(
        crate::routes::lead_representatives::load_on(conn, declared.lead_id, on)
            .await?
            .is_some_and(|loaded| {
                loaded.representation.minor
                    && loaded
                        .representation
                        .representatives
                        .iter()
                        .any(|person| same_name(&person.name(), name))
            }),
    )
}

async fn evaluate_recipient(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<RecipientEvaluation, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT invoice.patient_id, invoice.order_id, invoice.invoice_type, invoice.payer_role,
                  patient.birth_date,
                  btrim(concat_ws(' ', patient.first_name, patient.last_name)) AS patient_plain_name
           FROM invoices invoice
           JOIN patients patient ON patient.id = invoice.patient_id
           WHERE invoice.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut *conn)
    .await?;
    let patient_id = row.try_get::<Uuid, _>("patient_id")?;
    let order_id = row.try_get::<Option<Uuid>, _>("order_id")?;
    let invoice_type = row.try_get::<String, _>("invoice_type")?;
    let payer_role = row.try_get::<Option<String>, _>("payer_role")?;
    let birth_date = row.try_get::<Option<NaiveDate>, _>("birth_date")?;
    let patient_plain_name = row
        .try_get::<Option<String>, _>("patient_plain_name")?
        .unwrap_or_default();

    let live = document::resolve_live_recipient(conn, invoice_id).await?;
    let recipient = document::InvoiceRecipient::from_json(&live, false);
    let missing = document::missing_address_parts(&recipient);
    let today = crate::app_time::today();
    let party = contracting_party::resolve(conn, patient_id, order_id, None, today).await?;
    let minor_recipient = recipient.kind == "patient" && is_minor_on(birth_date, today);
    let is_party = party.is_recipient(&live);
    // Only advances this final invoice bills (same quote, unless it settles
    // the whole order) and that still ask for something: an advance of
    // another quote or one already credited into another invoice is not
    // settled by it, so billing neither confirms nor stores it (QA D2-03).
    let other_record_advances = match (invoice_type.as_str(), order_id) {
        ("final", Some(order_id)) => {
            let sql = format!(
                r#"SELECT advance.invoice_number,
                          advance.recipient_snapshot ->> 'name' AS recipient_name,
                          advance.payer_role AS advance_payer_role,
                          advance.total_gross, advance.paid_amount,
                          GREATEST(
                              advance.total_gross - advance.credited_amount - advance.paid_amount,
                              0
                          ) AS open_gross
                   FROM invoices final_invoice
                   JOIN invoices advance
                     ON advance.order_id = final_invoice.order_id
                    AND advance.patient_id = final_invoice.patient_id
                   WHERE final_invoice.id = $4
                     AND advance.order_id = $1
                     AND advance.patient_id = $2
                     AND advance.invoice_type = 'advance'
                     AND advance.released_at IS NOT NULL
                     AND advance.status <> 'cancelled'
                     AND invoice_recipient_identity(advance.recipient_snapshot)
                         IS DISTINCT FROM invoice_recipient_identity($3::jsonb)
                     AND advance.total_gross - advance.credited_amount
                         - COALESCE((
                             SELECT SUM(allocation.amount_gross)
                             FROM invoice_prepayment_allocations allocation
                             WHERE allocation.advance_invoice_id = advance.id
                         ), 0) > 0
                     AND {covers}
                   ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#,
                covers = super::advance_settlement::FINAL_QUOTE_COVERS_ADVANCE,
            );
            sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
                .bind(order_id)
                .bind(patient_id)
                .bind(&live)
                .bind(invoice_id)
                .fetch_all(&mut *conn)
                .await?
                .into_iter()
                .map(|row| {
                    let advance_role: Option<String> = row.try_get("advance_payer_role")?;
                    Ok((
                        MismatchedAdvance {
                            invoice_number: row.try_get("invoice_number")?,
                            recipient_name: row.try_get("recipient_name")?,
                            total_gross: row.try_get("total_gross")?,
                            paid_gross: row.try_get("paid_amount")?,
                            open_gross: row.try_get("open_gross")?,
                        },
                        advance_role,
                    ))
                })
                .collect::<Result<Vec<_>, sqlx::Error>>()?
        }
        _ => Vec::new(),
    };
    // The same person at another address is the same recipient (the patient
    // and the patient's own name as invoice address): no question to billing.
    let (same_person_advances, mismatched_advances): (Vec<_>, Vec<_>) = other_record_advances
        .into_iter()
        .partition(|(advance, advance_role)| {
            advance_names_same_person(
                advance.recipient_name.as_deref(),
                advance_role.as_deref(),
                &recipient.name,
                payer_role.as_deref(),
            )
        });
    let same_person_advances: Vec<MismatchedAdvance> = same_person_advances
        .into_iter()
        .map(|(advance, _)| advance)
        .collect();
    let mismatched_advances: Vec<MismatchedAdvance> = mismatched_advances
        .into_iter()
        .map(|(advance, _)| advance)
        .collect();
    Ok(RecipientEvaluation {
        live,
        recipient,
        missing,
        party,
        payer_role,
        minor_recipient,
        is_party,
        patient_plain_name,
        mismatched_advances,
        same_person_advances,
    })
}

/// Refusal code of a release to a third party who was not identified.
pub(crate) const PAYER_NOT_IDENTIFIED: &str = "payer_not_identified";

/// What a third-party payer named on the patient's side — after the
/// conversion, on an order or an invoice — still lacks before an invoice is
/// addressed to them (owner 2026-11-04 «да»): the signed
/// Kostenübernahmeerklärung of the order and the payer's identity document
/// (an organisation's register extract counts, owner 2026-10-30), both made
/// after the payer was last set. The payer the lead's declaration names was
/// identified before the conversion; the patient, the contracting party and
/// the party at another address are no third party. Empty when nothing is
/// missing.
async fn later_payer_missing(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    evaluation: &RecipientEvaluation,
) -> Result<Vec<&'static str>, sqlx::Error> {
    // "Invoice address" is the contracting party at another address. Under
    // any other name it is a third party like a Kostenübernehmer (owner
    // 2026-11-10, QA D-02): the role alone no longer skips the checks.
    // The role «recipient is the contracting party» is no word of honour
    // either (owner 2026-11-10): it passes only for a name the record knows
    // as the party — see [`contracting_role_names_party`].
    if evaluation.is_party || evaluation.recipient.kind == "patient" {
        return Ok(Vec::new());
    }
    let names_party = match evaluation.payer_role.as_deref() {
        Some(PAYER_ROLE_CONTRACTING_PARTY) => {
            contracting_role_names_party(conn, evaluation).await?
        }
        Some(PAYER_ROLE_INVOICE_ADDRESS) => evaluation.invoice_address_names_party(),
        _ => false,
    };
    if names_party {
        return Ok(Vec::new());
    }
    let sql = format!(
        r#"SELECT i.patient_id, i.order_id, {columns},
                  GREATEST(i.payer_updated_at, o.payer_updated_at) AS payer_since
           FROM invoices i LEFT JOIN orders o ON o.id = i.order_id
           WHERE i.id = $1"#,
        columns = payer_columns("i", ""),
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_one(&mut *conn)
        .await?;
    let patient_id: Uuid = row.try_get("patient_id")?;
    let order_id: Option<Uuid> = row.try_get("order_id")?;
    let since: Option<chrono::DateTime<Utc>> = row.try_get("payer_since")?;
    let mut record = PayerRecord::from_row(&row, "");
    if !record.is_set() {
        let inherited = inherited_invoice_payer(conn, order_id, patient_id).await?;
        if inherited.source == "payer_declaration" || !inherited.record.is_set() {
            return Ok(Vec::new());
        }
        record = inherited.record;
    }
    // A third party the lead's declaration names only as the invoice
    // recipient (section 7, `invoice_to = other`) pays the invoice too
    // (owner 2026-11-10): no exemption, the papers are needed like for any
    // third-party payer. Only the payer the declaration names — identified
    // with the request — passes below.
    if let Some(declared) = lead_payer::patient_declaration(conn, patient_id).await?
        && declared.declaration.is_third_party()
    {
        let legal_form = lead_payer::payer_legal_form(conn, declared.lead_id).await?;
        let named = [legal_form.as_deref(), None].into_iter().any(|form| {
            declared
                .declaration
                .order_payer_record(record.notes.clone(), form)
                .is_some_and(|written| {
                    PayerRecord {
                        payer_role: record.payer_role.clone(),
                        ..written
                    }
                    .same_apart_from_organisation_box(&record)
                })
        });
        if named {
            return Ok(Vec::new());
        }
    }
    let (coverage, identity) = sqlx::query_as::<_, (bool, bool)>(
        r#"SELECT
              EXISTS (
                  SELECT 1 FROM documents d
                  WHERE d.patient_id = $1
                    AND ($2::uuid IS NULL OR d.order_id = $2)
                    AND (d.generated_template_id = 'cost_coverage_declaration'
                         OR d.art = 'cost_coverage_declaration')
                    AND d.signed_at IS NOT NULL
                    AND d.status <> 'archived'
                    AND d.file_deleted_at IS NULL
                    AND COALESCE(
                            (SELECT original.created_at FROM documents original
                             WHERE original.id = d.replaces_document_id),
                            d.created_at) >= COALESCE($3, '-infinity'::timestamptz)
              ),
              EXISTS (
                  SELECT 1 FROM documents d
                  WHERE d.patient_id = $1
                    AND d.art = 'payer_identity'
                    AND d.status <> 'archived'
                    AND d.file_deleted_at IS NULL
                    AND d.created_at >= COALESCE($3, '-infinity'::timestamptz)
              ) OR EXISTS (
                  -- A payer who is a patient was identified on the own record.
                  SELECT 1 FROM patients payer
                  WHERE payer.id = $4
                    AND NULLIF(btrim(payer.passport_number), '') IS NOT NULL
              )"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(since)
    .bind(record.payer_patient_id)
    .fetch_one(&mut *conn)
    .await?;
    let mut missing = Vec::new();
    if !coverage {
        missing.push("cost_coverage_signed");
    }
    if !identity {
        missing.push("payer_identity_document");
    }
    Ok(missing)
}

/// What the release of a draft will check, for the invoice detail: shown as
/// warnings before billing presses "release".
pub(crate) async fn draft_release_checks(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    _viewer: Uuid,
) -> Result<Value, sqlx::Error> {
    let invoice_patient_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_one(&mut *conn)
            .await?;
    if invoice_patient_id.is_none() {
        let mut warnings = Vec::new();
        if !super::release::issuer_tax_registration_configured(conn).await? {
            warnings.push(json!({ "code": super::release::ISSUER_TAX_REGISTRATION_MISSING }));
        }
        let live = document::resolve_live_recipient(conn, invoice_id).await?;
        let recipient = document::InvoiceRecipient::from_json(&live, false);
        let missing = document::missing_address_parts(&recipient);
        if !missing.is_empty() {
            warnings.push(json!({
                "code": "recipient_address_incomplete",
                "missing": missing,
            }));
        }
        return Ok(json!({
            "warnings": warnings,
            "contracting_party": Value::Null,
            "recipient_is_contracting_party": true,
        }));
    }

    let evaluation = evaluate_recipient(conn, invoice_id).await?;
    let mut warnings = Vec::new();
    // Blocks the release until the system settings name GMED's Steuernummer
    // or USt-IdNr.
    if !super::release::issuer_tax_registration_configured(conn).await? {
        warnings.push(json!({ "code": super::release::ISSUER_TAX_REGISTRATION_MISSING }));
    }
    if !evaluation.missing.is_empty() {
        warnings.push(json!({
            "code": "recipient_address_incomplete",
            "missing": evaluation.missing,
        }));
    }
    if evaluation
        .party
        .recipient_renames_representative(&evaluation.live)
    {
        warnings.push(
            json!({ "code": crate::routes::lead_invoice_recipient::RECIPIENT_NOT_CONTRACTING }),
        );
    }
    let payer_missing = later_payer_missing(conn, invoice_id, &evaluation).await?;
    if !payer_missing.is_empty() {
        warnings.push(json!({
            "code": PAYER_NOT_IDENTIFIED,
            "missing": payer_missing,
            // "Invoice address" under another name than the party's: the
            // page names the party, so billing can correct the name.
            "invoice_address_not_party": evaluation.invoice_address_of_third_party(),
            "contracting_party_name": evaluation.party.debtor_name(),
        }));
    }
    if evaluation.minor_recipient {
        warnings.push(json!({ "code": "minor_patient_recipient" }));
    }
    if evaluation.needs_party_confirmation() {
        warnings.push(json!({ "code": "recipient_not_contracting_party" }));
    }
    if !evaluation.mismatched_advances.is_empty() {
        warnings.push(json!({
            "code": "advance_recipient_mismatch",
            "advance_invoice_numbers": mismatched_numbers(&evaluation.mismatched_advances),
            "advances": mismatched_json(&evaluation.mismatched_advances),
        }));
    }
    // A settlement invoice for services not rendered yet: allowed, printed as
    // "Leistung noch nicht erbracht" (§ 14 Abs. 4 Nr. 6 UStG); billing sees it
    // before releasing (QA D-11). No confirmation is needed. The printed
    // invoice reads the same answer (`load_invoice_service_timing`), so the
    // warning never promises a text the document does not carry.
    let (invoice_type, order_id, line_items) = sqlx::query_as::<_, (String, Option<Uuid>, Value)>(
        "SELECT invoice_type, order_id, line_items FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_one(&mut *conn)
    .await?;
    let (_, not_rendered) =
        super::document::load_invoice_service_timing(conn, &invoice_type, order_id, &line_items)
            .await?;
    if not_rendered.any() {
        warnings.push(json!({
            "code": "services_not_delivered",
            // `all`: no service date is printed; `some`: the period of the
            // rendered services stays and the statement is added.
            "scope": if not_rendered == super::document::ServicesNotRendered::All {
                "all"
            } else {
                "some"
            },
        }));
    }
    Ok(json!({
        "warnings": warnings,
        "contracting_party": party_summary(&evaluation.party),
        "recipient_is_contracting_party": evaluation.is_party,
    }))
}

/// Validates the recipient of a draft about to be released and builds the
/// snapshot the release freezes. Runs inside the releasing transaction after
/// the invoice row is locked.
pub(crate) async fn release_recipient_snapshot(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    confirmations: ReleaseConfirmations,
    actor_id: Uuid,
) -> Result<Value, ReleaseRecipientBlock> {
    let invoice_patient_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_one(&mut *conn)
            .await?;
    if invoice_patient_id.is_none() {
        let live = document::resolve_live_recipient(conn, invoice_id).await?;
        let recipient = document::InvoiceRecipient::from_json(&live, false);
        let missing = document::missing_address_parts(&recipient);
        if !missing.is_empty() {
            return Err(ReleaseRecipientBlock::Incomplete(missing));
        }
        let now = Utc::now().to_rfc3339();
        let mut snapshot = match live {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        snapshot.insert("service_recipient_name".into(), Value::Null);
        snapshot.insert("contracting_party".into(), Value::Null);
        snapshot.insert("confirmations".into(), Value::Object(Map::new()));
        snapshot.insert("captured".into(), json!("release"));
        snapshot.insert("captured_at".into(), json!(now));
        snapshot.insert("captured_by".into(), json!(actor_id));
        return Ok(Value::Object(snapshot));
    }

    let evaluation = evaluate_recipient(conn, invoice_id).await?;
    if !evaluation.missing.is_empty() {
        return Err(ReleaseRecipientBlock::Incomplete(evaluation.missing));
    }
    if evaluation
        .party
        .recipient_renames_representative(&evaluation.live)
    {
        return Err(ReleaseRecipientBlock::Refused {
            code: crate::routes::lead_invoice_recipient::RECIPIENT_NOT_CONTRACTING,
            message: "A parent contracts for the minor patient and receives the invoice; address it to that parent or record another payer",
            details: json!({
                "recipient_name": evaluation.recipient.name,
                "contracting_party": party_summary(&evaluation.party),
            }),
        });
    }
    let payer_missing = later_payer_missing(conn, invoice_id, &evaluation).await?;
    if !payer_missing.is_empty() {
        return Err(ReleaseRecipientBlock::Refused {
            code: PAYER_NOT_IDENTIFIED,
            message: "A third party pays: the signed cost coverage declaration and the payer's identity document are needed first",
            details: json!({
                "missing": payer_missing,
                "recipient_name": evaluation.recipient.name,
                "invoice_address_not_party": evaluation.invoice_address_of_third_party(),
                "contracting_party_name": evaluation.party.debtor_name(),
            }),
        });
    }
    let now = Utc::now().to_rfc3339();
    let mut confirmed = Map::new();

    if evaluation.minor_recipient {
        if !confirmations.confirm_minor_recipient {
            return Err(ReleaseRecipientBlock::NeedsConfirmation {
                code: "minor_patient_recipient",
                message: "The invoice is addressed to a minor patient; set the payer (e.g. a parent) or confirm",
                field: "confirm_minor_recipient",
                details: json!({ "contracting_party": party_summary(&evaluation.party) }),
            });
        }
        confirmed.insert(
            "minor_patient_recipient".into(),
            confirmation(actor_id, &now),
        );
    }

    if evaluation.needs_party_confirmation() {
        if !confirmations.confirm_recipient_not_party {
            return Err(ReleaseRecipientBlock::NeedsConfirmation {
                code: "recipient_not_contracting_party",
                message: "The invoice recipient is not the contracting party; mark the payer as cost bearer or confirm",
                field: "confirm_recipient_not_party",
                details: json!({
                    "recipient_name": evaluation.recipient.name,
                    "contracting_party": party_summary(&evaluation.party),
                }),
            });
        }
        confirmed.insert(
            "recipient_not_contracting_party".into(),
            confirmation(actor_id, &now),
        );
    }

    if !evaluation.mismatched_advances.is_empty() {
        if !confirmations.confirm_advance_recipient_mismatch {
            return Err(ReleaseRecipientBlock::NeedsConfirmation {
                code: "advance_recipient_mismatch",
                message: "Advance invoices of this order went to another recipient; the final invoice deducts advances of the same recipient only",
                field: "confirm_advance_recipient_mismatch",
                details: json!({
                    "advance_invoice_numbers": mismatched_numbers(&evaluation.mismatched_advances),
                    "advances": mismatched_json(&evaluation.mismatched_advances),
                }),
            });
        }
        // The settlement reads `advance_invoice_numbers`: the confirmed
        // advances and those of the same person at another address.
        let mut numbers = mismatched_numbers(&evaluation.mismatched_advances);
        numbers.extend(mismatched_numbers(&evaluation.same_person_advances));
        confirmed.insert(
            "advance_recipient_mismatch".into(),
            json!({
                "by": actor_id,
                "at": now,
                "advance_invoice_numbers": numbers,
                "advances": mismatched_json(&evaluation.mismatched_advances),
                "same_person_advance_invoice_numbers":
                    mismatched_numbers(&evaluation.same_person_advances),
            }),
        );
    } else if !evaluation.same_person_advances.is_empty() {
        // Nobody was asked: the advances went to the same person at another
        // address. Their numbers are noted so that the final invoice deducts
        // them like any advance of its own recipient.
        confirmed.insert(
            "advance_recipient_mismatch".into(),
            json!({
                "at": now,
                "same_person": true,
                "advance_invoice_numbers":
                    mismatched_numbers(&evaluation.same_person_advances),
                "same_person_advance_invoice_numbers":
                    mismatched_numbers(&evaluation.same_person_advances),
            }),
        );
    }

    let service_recipient_name = evaluation.service_recipient_name();
    let mut snapshot = match evaluation.live {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    snapshot.insert(
        "service_recipient_name".into(),
        json!(service_recipient_name),
    );
    snapshot.insert("contracting_party".into(), party_summary(&evaluation.party));
    snapshot.insert("payer_role".into(), json!(evaluation.payer_role));
    snapshot.insert("confirmations".into(), Value::Object(confirmed));
    snapshot.insert("captured".into(), json!("release"));
    snapshot.insert("captured_at".into(), json!(now));
    snapshot.insert("captured_by".into(), json!(actor_id));
    Ok(Value::Object(snapshot))
}

/// The contracting party as kept in a snapshot or shown in a warning: kind
/// and names only (data minimisation).
pub(crate) fn party_summary(party: &ContractingParty) -> Value {
    json!({
        "kind": party.kind.as_str(),
        "explicit": party.explicit,
        "debtor_name": party.debtor_name(),
        "patient_is_minor": party.patient_is_minor,
        "representatives": party.representatives.iter().map(|representative| json!({
            "relation_id": representative.relation_id,
            "name": representative.name,
        })).collect::<Vec<_>>(),
    })
}

/// `POST /invoices/{id}/payer`: sets the payer of a draft invoice. The row is
/// locked, so a concurrent release either sees the new payer or makes this
/// request fail; the audit row (old and new payer) commits with the change.
pub(crate) async fn update_invoice_payer(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: super::JsonBody<PayerInput>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to update invoice payer";
    if !auth.can(Capability::InvoicesPayer) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut body = match super::read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    if let Err(error) = body.resolve_patient_pid(&state.db).await {
        return payer_pid_error(error);
    }
    let invoice_ctx =
        match sqlx::query("SELECT patient_id, invoice_scope FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(error) => {
                tracing::error!(%error, %invoice_id, "load invoice payer context");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        };
    let patient_id: Option<Uuid> = invoice_ctx.try_get("patient_id").unwrap_or_default();
    let invoice_scope: String = invoice_ctx
        .try_get("invoice_scope")
        .unwrap_or_else(|_| "patient".to_string());
    if let Err(response) = ensure_invoice_access(&state, &auth, patient_id).await {
        return response;
    }

    let payer_vat_id = normalize_optional(body.payer_vat_id.as_deref());
    let payer_tax_number = normalize_optional(body.payer_tax_number.as_deref());
    let payer_buyer_reference = normalize_optional(body.payer_buyer_reference.as_deref());

    if invoice_scope == "counterparty" {
        return update_counterparty_invoice_recipient(
            state,
            auth,
            invoice_id,
            body,
            payer_vat_id,
            payer_tax_number,
            payer_buyer_reference,
        )
        .await;
    }

    let Some(patient_id) = patient_id else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    };
    let record = match payer_from_input(&body, Some(patient_id)) {
        Ok(record) => record,
        Err((code, message)) => {
            return coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message, json!({}));
        }
    };
    if let Some(payer_patient_id) = record.payer_patient_id
        && let Err(response) = ensure_invoice_access(&state, &auth, Some(payer_patient_id)).await
    {
        return response;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "begin invoice payer transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let sql = format!(
        "SELECT i.patient_id, i.released_at IS NOT NULL AS released, i.status::text AS status, {} FROM invoices i WHERE i.id = $1 FOR UPDATE",
        payer_columns("i", "")
    );
    let locked = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *transaction)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "lock invoice payer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if locked
        .try_get::<Option<Uuid>, _>("patient_id")
        .ok()
        .flatten()
        != Some(patient_id)
    {
        return err(
            StatusCode::CONFLICT,
            "Invoice changed; reload and try again",
        );
    }
    // The recipient is part of the issued document (§ 14 UStG, GoBD).
    if locked.try_get::<bool, _>("released").unwrap_or(false)
        || locked.try_get::<String, _>("status").ok().as_deref() != Some("draft")
    {
        return err(
            StatusCode::CONFLICT,
            "The payer of a released invoice cannot change; cancel the invoice and issue a new one",
        );
    }
    match validate_payer_links(&mut transaction, &record, patient_id).await {
        Ok(None) => {}
        Ok(Some((code, message))) => {
            return coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message, json!({}));
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "validate invoice payer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }
    let previous = PayerRecord::from_row(&locked, "");
    let mut record = record;
    record.keep_organisation_answer_of(&previous);
    if let Err(error) =
        store_invoice_payer(&mut transaction, invoice_id, &record, Some(auth.user_id)).await
    {
        tracing::error!(%error, %invoice_id, "update invoice payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE invoices
           SET payer_vat_id = $2,
               payer_tax_number = $3,
               payer_buyer_reference = $4
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(&payer_vat_id)
    .bind(&payer_tax_number)
    .bind(&payer_buyer_reference)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %invoice_id, "update invoice payer tax/buyer reference");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let mut event = audit::domain_diff_event(
        "payer_assigned",
        Some(auth.user_id),
        "invoice",
        Some(invoice_id),
        previous.to_audit_json(),
        record.to_audit_json(),
    );
    event.context = json!({ "patient_id": patient_id });
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %invoice_id, "audit invoice payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit invoice payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payer_changed",
        invoice_id,
        json!({
            "patient_id": patient_id,
            "payer_patient_relation_id": record.payer_patient_relation_id,
            "payer_patient_id": record.payer_patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

async fn update_counterparty_invoice_recipient(
    state: AppState,
    auth: AuthUser,
    invoice_id: Uuid,
    body: PayerInput,
    payer_vat_id: Option<String>,
    payer_tax_number: Option<String>,
    payer_buyer_reference: Option<String>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to update counterparty invoice recipient";
    if body.payer_patient_relation_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Counterparty invoices cannot reference a patient relation",
        );
    }
    let linked_count = usize::from(body.payer_patient_id.is_some())
        + usize::from(body.recipient_provider_id.is_some())
        + usize::from(body.recipient_provider_doctor_id.is_some());
    if linked_count > 1 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Specify at most one of provider, doctor, or patient",
        );
    }

    let contact_name = normalize_optional(body.payer_contact_name.as_deref());
    let contact_email = normalize_optional(body.payer_contact_email.as_deref());
    let contact_phone = normalize_optional(body.payer_contact_phone.as_deref());
    let notes = normalize_optional(body.payer_notes.as_deref());
    let address_supplement = normalize_optional(body.payer_address_supplement.as_deref());
    let address_street = normalize_optional(body.payer_address_street.as_deref());
    let address_zip = normalize_optional(body.payer_address_zip.as_deref());
    let address_city = normalize_optional(body.payer_address_city.as_deref());
    let address_country = normalize_optional(body.payer_address_country.as_deref());
    let mut entity_type =
        match super::counterparty::normalize_entity_type(body.recipient_entity_type.as_deref()) {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
    let mut entity_id = body.recipient_entity_id;

    if contact_email
        .as_deref()
        .is_some_and(|email| !is_plausible_email(email))
    {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "payer_email_invalid",
            "Invalid recipient e-mail address",
            json!({}),
        );
    }

    if body.payer_patient_id.is_none()
        && body.recipient_provider_id.is_none()
        && body.recipient_provider_doctor_id.is_none()
        && contact_name.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A counterparty invoice requires a provider, doctor, patient, or contact name",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "begin counterparty recipient update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };

    let locked = match sqlx::query(
        r#"SELECT invoice_scope, released_at IS NOT NULL AS released, status::text AS status,
                  recipient_provider_id, recipient_provider_doctor_id, payer_patient_id,
                  recipient_entity_type, recipient_entity_id,
                  payer_contact_name, payer_contact_email, payer_address_street,
                  payer_address_zip, payer_address_city, payer_address_country,
                  payer_vat_id, payer_tax_number, payer_buyer_reference
           FROM invoices
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "lock counterparty invoice recipient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };

    if locked.try_get::<bool, _>("released").unwrap_or(false)
        || locked.try_get::<String, _>("status").ok().as_deref() != Some("draft")
    {
        return err(
            StatusCode::CONFLICT,
            "The recipient of a released invoice cannot change; cancel the invoice and issue a new one",
        );
    }

    if let Some(pid) = body.recipient_provider_id {
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
            .bind(pid)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "provider".to_string());
                entity_id.get_or_insert(pid);
            }
            Ok(false) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found"),
            Err(error) => {
                tracing::error!(%error, %pid, "validate recipient provider");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else if let Some(did) = body.recipient_provider_doctor_id {
        match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM provider_doctors WHERE id = $1)",
        )
        .bind(did)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "provider_doctor".to_string());
                entity_id.get_or_insert(did);
            }
            Ok(false) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Provider doctor not found",
                );
            }
            Err(error) => {
                tracing::error!(%error, %did, "validate recipient provider doctor");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else if let Some(ppid) = body.payer_patient_id {
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(ppid)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "patient".to_string());
                entity_id.get_or_insert(ppid);
            }
            Ok(false) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Patient not found"),
            Err(error) => {
                tracing::error!(%error, %ppid, "validate recipient patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else {
        entity_type.get_or_insert_with(|| "custom".to_string());
    }

    if let Err(error) = sqlx::query(
        r#"UPDATE invoices
           SET payer_patient_id = $2,
               recipient_provider_id = $3,
               recipient_provider_doctor_id = $4,
               recipient_entity_type = $5,
               recipient_entity_id = $6,
               payer_contact_name = $7,
               payer_contact_email = $8,
               payer_contact_phone = $9,
               payer_notes = $10,
               payer_address_supplement = $20,
               payer_address_street = $11,
               payer_address_zip = $12,
               payer_address_city = $13,
               payer_address_country = $14,
               payer_contact_is_organisation = $15,
               payer_vat_id = $16,
               payer_tax_number = $17,
               payer_buyer_reference = $18,
               payer_updated_by = $19,
               payer_updated_at = now(),
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(body.payer_patient_id)
    .bind(body.recipient_provider_id)
    .bind(body.recipient_provider_doctor_id)
    .bind(&entity_type)
    .bind(entity_id)
    .bind(&contact_name)
    .bind(&contact_email)
    .bind(&contact_phone)
    .bind(&notes)
    .bind(&address_street)
    .bind(&address_zip)
    .bind(&address_city)
    .bind(&address_country)
    .bind(body.payer_contact_is_organisation)
    .bind(&payer_vat_id)
    .bind(&payer_tax_number)
    .bind(&payer_buyer_reference)
    .bind(auth.user_id)
    .bind(&address_supplement)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %invoice_id, "update counterparty invoice recipient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    let mut event = audit::domain_diff_event(
        "payer_assigned",
        Some(auth.user_id),
        "invoice",
        Some(invoice_id),
        json!({
            "recipient_provider_id": locked.try_get::<Option<Uuid>, _>("recipient_provider_id").unwrap_or_default(),
            "recipient_provider_doctor_id": locked.try_get::<Option<Uuid>, _>("recipient_provider_doctor_id").unwrap_or_default(),
            "payer_patient_id": locked.try_get::<Option<Uuid>, _>("payer_patient_id").unwrap_or_default(),
            "payer_contact_name": locked.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
            "payer_vat_id": locked.try_get::<Option<String>, _>("payer_vat_id").unwrap_or_default(),
            "payer_tax_number": locked.try_get::<Option<String>, _>("payer_tax_number").unwrap_or_default(),
            "payer_buyer_reference": locked.try_get::<Option<String>, _>("payer_buyer_reference").unwrap_or_default(),
        }),
        json!({
            "recipient_provider_id": body.recipient_provider_id,
            "recipient_provider_doctor_id": body.recipient_provider_doctor_id,
            "payer_patient_id": body.payer_patient_id,
            "payer_contact_name": contact_name,
            "payer_vat_id": payer_vat_id,
            "payer_tax_number": payer_tax_number,
            "payer_buyer_reference": payer_buyer_reference,
        }),
    );
    event.context = json!({ "invoice_scope": "counterparty" });
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %invoice_id, "audit counterparty invoice recipient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit counterparty invoice recipient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    crate::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payer_changed",
        invoice_id,
        json!({
            "invoice_scope": "counterparty",
            "recipient_provider_id": body.recipient_provider_id,
            "recipient_provider_doctor_id": body.recipient_provider_doctor_id,
            "payer_patient_id": body.payer_patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_name_at_another_address_is_the_same_advance_recipient() {
        // The patient, and the patient's own name as invoice address.
        assert!(advance_names_same_person(
            Some("Anna Portal"),
            None,
            "  anna   PORTAL ",
            Some(PAYER_ROLE_INVOICE_ADDRESS),
        ));
        assert!(advance_names_same_person(
            Some("Anna Portal"),
            Some(PAYER_ROLE_CONTRACTING_PARTY),
            "Anna Portal",
            None,
        ));
        // Another name, no name, or a Kostenübernehmer on either side.
        assert!(!advance_names_same_person(
            Some("Beispiel GmbH"),
            None,
            "Anna Portal",
            Some(PAYER_ROLE_INVOICE_ADDRESS),
        ));
        assert!(!advance_names_same_person(None, None, "Anna Portal", None));
        assert!(!advance_names_same_person(
            Some("Anna Portal"),
            Some(PAYER_ROLE_COST_BEARER),
            "Anna Portal",
            None,
        ));
        assert!(!advance_names_same_person(
            Some("Anna Portal"),
            None,
            "Anna Portal",
            Some(PAYER_ROLE_COST_BEARER),
        ));
    }

    #[test]
    fn the_organisation_box_of_a_payer_contact_is_kept_with_its_name() {
        let input = |name: Option<&str>, organisation: Option<bool>| PayerInput {
            payer_contact_name: name.map(str::to_string),
            payer_patient_pid: None,
            payer_contact_is_organisation: organisation,
            ..PayerInput::default()
        };
        let record =
            payer_from_input(&input(Some(" Polartek Shipping "), Some(true)), None).unwrap();
        assert_eq!(record.contact_is_organisation, Some(true));
        assert_eq!(record.contact_is_organisation_shown(), Some(true));
        assert_eq!(
            record.to_audit_json()["payer_contact_is_organisation"],
            true
        );
        // No contact name, no answer.
        let without = payer_from_input(&input(None, Some(true)), None).unwrap();
        assert_eq!(without.contact_is_organisation, None);
        assert_eq!(without.contact_is_organisation_shown(), None);
        // Without an answer the dialog shows the screening's guess.
        assert_eq!(
            contact_organisation_shown(Some("Beispiel GmbH".into()), None),
            Some(true)
        );
        assert_eq!(
            contact_organisation_shown(Some("Viktor Zahler".into()), None),
            Some(false)
        );
        assert_eq!(
            contact_organisation_shown(Some("Beispiel GmbH".into()), Some(false)),
            Some(false)
        );
        assert_eq!(
            contact_organisation_shown(Some("  ".into()), Some(true)),
            None
        );
        // An older client keeps the stored answer for the same name only.
        let mut older = payer_from_input(&input(Some("Polartek Shipping"), None), None).unwrap();
        older.keep_organisation_answer_of(&record);
        assert_eq!(older.contact_is_organisation, Some(true));
        let mut renamed = payer_from_input(&input(Some("Beispiel AG"), None), None).unwrap();
        renamed.keep_organisation_answer_of(&record);
        assert_eq!(renamed.contact_is_organisation, None);
        // The declaration's record is the same payer whatever the box says.
        assert!(record.same_apart_from_organisation_box(&PayerRecord {
            contact_is_organisation: None,
            ..record.clone()
        }));
        assert!(!record.same_apart_from_organisation_box(&renamed));
    }

    #[test]
    fn email_plausibility_rejects_obvious_typos() {
        assert!(is_plausible_email("max.muster@example.test"));
        assert!(!is_plausible_email("max.muster@example"));
        assert!(!is_plausible_email("max muster@example.test"));
        assert!(!is_plausible_email("@example.test"));
        assert!(!is_plausible_email("max@@example.test"));
        assert!(!is_plausible_email("max@example.test."));
    }

    #[test]
    fn payer_input_is_normalized_and_validated() {
        let patient = Uuid::new_v4();
        let record = payer_from_input(
            &PayerInput {
                payer_contact_name: Some("  Ivan Zahler ".into()),
                payer_contact_email: Some(" ivan@example.test ".into()),
                payer_address_city: Some(" ".into()),
                payer_role: Some("cost_bearer".into()),
                ..PayerInput::default()
            },
            Some(patient),
        )
        .unwrap();
        assert_eq!(record.contact_name.as_deref(), Some("Ivan Zahler"));
        assert_eq!(record.contact_email.as_deref(), Some("ivan@example.test"));
        assert_eq!(record.address_city, None);

        let cleared = payer_from_input(
            &PayerInput {
                payer_notes: Some("left over".into()),
                payer_role: Some("cost_bearer".into()),
                ..PayerInput::default()
            },
            Some(patient),
        )
        .unwrap();
        assert_eq!(cleared, PayerRecord::default());

        for (input, code) in [
            (
                PayerInput {
                    payer_contact_name: Some("Ivan".into()),
                    payer_contact_email: Some("ivan@".into()),
                    ..PayerInput::default()
                },
                "payer_email_invalid",
            ),
            (
                PayerInput {
                    payer_patient_id: Some(Uuid::new_v4()),
                    payer_patient_relation_id: Some(Uuid::new_v4()),
                    ..PayerInput::default()
                },
                "payer_single_record",
            ),
            (
                PayerInput {
                    payer_patient_id: Some(patient),
                    ..PayerInput::default()
                },
                "payer_is_patient",
            ),
            (
                PayerInput {
                    payer_contact_name: Some("Ivan".into()),
                    payer_role: Some("guarantor".into()),
                    ..PayerInput::default()
                },
                "payer_role_invalid",
            ),
        ] {
            assert_eq!(payer_from_input(&input, Some(patient)).unwrap_err().0, code);
        }
    }

    #[test]
    fn the_declared_invoice_recipient_follows_section_7() {
        let addressee =
            |declaration: &lead_payer::Declaration| match DeclaredAddressee::of(declaration) {
                Some(DeclaredAddressee::Party) => "party".to_string(),
                Some(DeclaredAddressee::Named(name)) => name,
                None => "none".to_string(),
            };
        let own = lead_payer::Declaration {
            payer_kind: lead_payer::PAYER_KIND_SELF.into(),
            ..Default::default()
        };
        assert_eq!(addressee(&own), "party");
        let viktor = lead_payer::Declaration {
            payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
            payer_type: Some(lead_payer::PAYER_TYPE_PERSON.into()),
            first_name: Some("Viktor".into()),
            last_name: Some("Zahler".into()),
            ..Default::default()
        };
        assert_eq!(addressee(&viktor), "Viktor Zahler");
        for (invoice_to, name, expected) in [
            ("payer", None, "Viktor Zahler"),
            ("self", None, "party"),
            ("other", Some(" Beispiel GmbH "), "Beispiel GmbH"),
            ("other", None, "none"),
        ] {
            let declaration = lead_payer::Declaration {
                invoice_to: Some(invoice_to.into()),
                invoice_name: name.map(Into::into),
                ..viktor.clone()
            };
            assert_eq!(addressee(&declaration), expected, "{invoice_to}");
        }
        assert!(same_name(" Viktor  Zahler", "viktor zahler"));
        assert!(!same_name("", ""));
        assert!(!same_name("Viktor Zahler", "Viktoria Zahler"));
    }
}
