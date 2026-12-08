//! Content of the printed invoice beyond the stored invoice row: who receives
//! it, when the services were rendered, how the amounts split by VAT rate
//! (§ 14 Abs. 4 Nr. 1, 6 and 8 UStG) and which advances a settlement invoice
//! deducts (§ 14 Abs. 5 Satz 2 UStG).
//!
//! The recipient is resolved once here and used by both the printed invoice
//! and the ZUGFeRD buyer, so the visible document and the embedded XML cannot
//! name different parties. The same holds for the deducted advances.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

use super::{InvoicePdfLineItem, credit_notes, zugferd};
use crate::money::CommercialRounding;

/// Select list naming the recipient: the frozen snapshot of a released
/// invoice, else resolved live by `invoice_recipient_resolve` (the database
/// function the release snapshot is taken with). Needs `invoices i`.
pub(super) const RECIPIENT_COLUMNS: &str = r#"
    COALESCE(i.recipient_snapshot, invoice_recipient_resolve(
        i.patient_id, i.payer_patient_id, i.payer_patient_relation_id,
        i.payer_contact_name, i.payer_contact_email,
        i.payer_address_street, i.payer_address_zip, i.payer_address_city,
        i.payer_address_country, i.payer_address_supplement,
        i.recipient_provider_id, i.recipient_provider_doctor_id,
        i.recipient_entity_type, i.recipient_entity_id,
        i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference
    )) AS rcpt_recipient,
    i.recipient_snapshot IS NOT NULL AS rcpt_frozen
"#;

/// The party the invoice is addressed to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct InvoiceRecipient {
    pub name: String,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    /// Country as stored (a name or a code).
    pub country: Option<String>,
    /// ISO 3166-1 alpha-2 for the e-invoice.
    pub country_code: Option<String>,
    pub email: Option<String>,
    /// The payer set on the invoice, not the patient.
    pub is_payer: bool,
    /// `patient`, `relation`, `payer_patient`, `provider`, `provider_doctor`, or `contact`.
    pub kind: String,
    /// Read from the snapshot taken at release.
    pub frozen: bool,
    /// The Leistungsempfänger (contracting party) when the invoice is
    /// addressed to someone else, e.g. a Kostenübernehmer.
    pub service_recipient_name: Option<String>,
    /// USt-IdNr. (EN 16931 BT-48) and Steuernummer of the recipient.
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
    /// Buyer reference / Leitweg-ID (EN 16931 BT-10).
    pub buyer_reference: Option<String>,
    pub provider_id: Option<Uuid>,
    pub provider_doctor_id: Option<Uuid>,
    pub entity_type: Option<String>,
    pub entity_id: Option<Uuid>,
}

fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn country_code(country: Option<&str>, residence_country: Option<&str>) -> Option<String> {
    crate::routes::patients::patient_label_country_code(country, residence_country)
}

/// Which postal address parts a recipient lacks for § 14 Abs. 4 Nr. 1 UStG
/// and the e-invoice buyer address (BG-8 with country code BT-55).
pub(crate) fn missing_address_parts(recipient: &InvoiceRecipient) -> Vec<&'static str> {
    let mut missing = Vec::new();
    if recipient.name.trim().is_empty() {
        missing.push("name");
    }
    if recipient.street.is_none() {
        missing.push("street");
    }
    if recipient.zip.is_none() {
        missing.push("zip");
    }
    if recipient.city.is_none() {
        missing.push("city");
    }
    if recipient.country_code.is_none() {
        missing.push("country");
    }
    missing
}

impl InvoiceRecipient {
    /// Reads a recipient as built by `invoice_recipient_resolve` (and stored
    /// in `recipient_snapshot`).
    pub fn from_json(value: &Value, frozen: bool) -> Self {
        let text = |key: &str| clean(value.get(key).and_then(Value::as_str));
        let uuid = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .and_then(|raw| Uuid::parse_str(raw.trim()).ok())
        };
        let country = text("country");
        Self {
            name: text("name").unwrap_or_default(),
            address_supplement: text("address_supplement"),
            street: text("street"),
            zip: text("zip"),
            city: text("city"),
            country_code: country_code(country.as_deref(), text("residence_country").as_deref()),
            country,
            email: text("email"),
            is_payer: value
                .get("is_payer")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            kind: text("kind").unwrap_or_else(|| "patient".to_string()),
            frozen,
            service_recipient_name: text("service_recipient_name"),
            vat_id: text("vat_id"),
            tax_number: text("tax_number"),
            buyer_reference: text("buyer_reference"),
            provider_id: uuid("provider_id"),
            provider_doctor_id: uuid("provider_doctor_id"),
            entity_type: text("entity_type"),
            entity_id: uuid("entity_id"),
        }
    }

    /// Address lines under the name: optional address supplement, street, postcode and city, country.
    pub fn address_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(supplement) = clean(self.address_supplement.as_deref()) {
            lines.push(supplement);
        }
        if let Some(street) = &self.street {
            lines.push(street.clone());
        }
        let locality = [self.zip.as_deref(), self.city.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        if !locality.is_empty() {
            lines.push(locality);
        }
        // As the contracts print it: "Deutschland", not the stored "DE".
        if let Some(country) = &self.country {
            lines.push(crate::routes::documents::german_document_country(country));
        }
        lines
    }

    /// Addressed to someone other than the contracting party: the document
    /// names the type of each service, never its medical text, its remark or
    /// the invoice notes (owner rule 2026-10-06, QA 2026-11-01). A minor's
    /// contracting parent and the party at another address are no such payer.
    pub fn is_third_party_payer(&self) -> bool {
        self.is_payer && self.service_recipient_name.is_some()
    }

    /// Street plus postcode or city: enough to deliver the invoice.
    pub fn has_postal_address(&self) -> bool {
        self.street.is_some() && (self.zip.is_some() || self.city.is_some())
    }

    /// Full postal address including a country an e-invoice can encode.
    pub fn has_complete_address(&self) -> bool {
        missing_address_parts(self).is_empty()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "address_supplement": self.address_supplement,
            "street": self.street,
            "zip": self.zip,
            "city": self.city,
            "country": self.country,
            "email": self.email,
            "is_payer": self.is_payer,
            "kind": self.kind,
            "frozen": self.frozen,
            "service_recipient_name": self.service_recipient_name,
            "vat_id": self.vat_id,
            "tax_number": self.tax_number,
            "buyer_reference": self.buyer_reference,
            "provider_id": self.provider_id,
            "provider_doctor_id": self.provider_doctor_id,
            "entity_type": self.entity_type,
            "entity_id": self.entity_id,
            "has_postal_address": self.has_postal_address(),
            "has_complete_address": self.has_complete_address(),
            "missing_address_parts": missing_address_parts(self),
        })
    }
}

/// Reads the recipient selected with [`RECIPIENT_COLUMNS`] as stored: the
/// snapshot of a released invoice (dunning letters), or the bare live
/// recipient. The printed draft reads it with [`read_recipient`].
pub(super) fn recipient_from_row(row: &PgRow) -> InvoiceRecipient {
    let value = row
        .try_get::<Option<Value>, _>("rcpt_recipient")
        .unwrap_or_default()
        .unwrap_or(Value::Null);
    let frozen = row.try_get::<bool, _>("rcpt_frozen").unwrap_or(false);
    InvoiceRecipient::from_json(&value, frozen)
}

/// Reads the recipient selected with [`RECIPIENT_COLUMNS`] the way the
/// invoice names it: a released invoice's snapshot as frozen; a draft's live
/// recipient with what the patient's payer declaration adds (the e-mail for
/// invoices, USt-IdNr. and Steuernummer,
/// [`super::payer::add_declared_recipient_details`]) and the
/// Leistungsempfänger line — what its release will freeze.
pub(super) async fn read_recipient(
    conn: &mut PgConnection,
    row: &PgRow,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<InvoiceRecipient, sqlx::Error> {
    let mut value = row
        .try_get::<Option<Value>, _>("rcpt_recipient")
        .unwrap_or_default()
        .unwrap_or(Value::Null);
    if row.try_get::<bool, _>("rcpt_frozen").unwrap_or(false) {
        return Ok(InvoiceRecipient::from_json(&value, true));
    }
    if let Some(patient_id) = patient_id {
        super::payer::add_declared_recipient_details(conn, &mut value, patient_id, order_id)
            .await?;
        let mut recipient = InvoiceRecipient::from_json(&value, false);
        if recipient.is_payer {
            recipient.service_recipient_name =
                live_service_recipient_name(conn, &value, patient_id, order_id).await?;
        }
        return Ok(recipient);
    }
    Ok(InvoiceRecipient::from_json(&value, false))
}

/// The live recipient of an invoice as JSON (before release), with what the
/// patient's payer declaration adds to it.
pub(super) async fn resolve_live_recipient(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Value, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT i.patient_id, i.order_id, invoice_recipient_resolve(
               i.patient_id, i.payer_patient_id, i.payer_patient_relation_id,
               i.payer_contact_name, i.payer_contact_email,
               i.payer_address_street, i.payer_address_zip, i.payer_address_city,
               i.payer_address_country, i.payer_address_supplement,
               i.recipient_provider_id, i.recipient_provider_doctor_id,
               i.recipient_entity_type, i.recipient_entity_id,
               i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference) AS recipient
           FROM invoices i WHERE i.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Value::Null);
    };
    let mut recipient = row
        .try_get::<Option<Value>, _>("recipient")?
        .unwrap_or(Value::Null);
    if let Some(patient_id) = row.try_get::<Option<Uuid>, _>("patient_id")? {
        super::payer::add_declared_recipient_details(
            conn,
            &mut recipient,
            patient_id,
            row.try_get("order_id")?,
        )
        .await?;
    }
    Ok(recipient)
}

/// Loads the recipient of one invoice: the frozen one of a released invoice,
/// the live one of a draft as its release will freeze it ([`read_recipient`]).
pub(super) async fn load_invoice_recipient(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Option<InvoiceRecipient>, sqlx::Error> {
    let sql = format!(
        "SELECT {RECIPIENT_COLUMNS}, i.patient_id, i.order_id FROM invoices i WHERE i.id = $1"
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    read_recipient(
        conn,
        &row,
        row.try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        row.try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
    )
    .await
    .map(Some)
}

/// The contracting party's name when it is not the invoice recipient — and
/// not the recipient's own name either: the party at another address is
/// still the party (the lead's "invoice to another address"), so it is not
/// named a second time as Leistungsempfänger.
pub(super) async fn live_service_recipient_name(
    conn: &mut PgConnection,
    recipient: &Value,
    patient_id: Uuid,
    order_id: Option<Uuid>,
) -> Result<Option<String>, sqlx::Error> {
    let party = crate::services::contracting_party::resolve(
        conn,
        patient_id,
        order_id,
        None,
        crate::app_time::today(),
    )
    .await?;
    let named = super::payer::recipient_is_named_party(
        recipient.get("name").and_then(Value::as_str),
        &party,
    );
    Ok((!party.is_recipient(recipient) && !named).then(|| party.debtor_name()))
}

/// First and last day the invoiced services were rendered (Leistungszeitraum).
///
/// The invoice's own lines date it first: order services by their medical
/// appointment, else by the order's planned period, else by the day they were
/// marked delivered; Concierge services by
/// their service day; re-billed receipts and supplier invoices by their own
/// invoice date. Only when no line carries a date do the order's appointments
/// give the period (an advance invoice bills services still ahead) — never
/// for dated lines: an interim invoice of a Concierge service and its receipt
/// printed the order's planned visits weeks ahead (QA 2026-11-13, F-B1).
/// A supplier's date alone dates the invoice only when every line is such a
/// receipt: next to an undated line it would claim a service date for that
/// line too (QA 2026-10-31, R4-2).
pub(super) async fn load_invoice_service_period(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    line_items: &Value,
) -> Result<Option<(NaiveDate, NaiveDate)>, sqlx::Error> {
    let mut service_days = concierge_service_days(line_items);
    let source_line_ids = super::extract_source_line_ids(line_items);
    if !source_line_ids.is_empty() {
        // A service without an appointment of its own is dated by the
        // order's planned period (its visits, else its programme); only an
        // order without either keeps the day the service was marked
        // delivered. A draft left without a period printed the day staff
        // clicked «оказано» instead of the programme (QA 2026-11-19 S3).
        let sql = format!(
            r#"SELECT min(days.first_day) AS first_day, max(days.last_day) AS last_day
               FROM (
                   -- The day staff stated when marking the service delivered
                   -- comes right after the service's own appointment.
                   SELECT COALESCE(dated.appointment_day, service.service_date,
                                   planned.first_day, dated.delivered_day) AS first_day,
                          -- A basket item over a period ends on its last day.
                          COALESCE(dated.appointment_day,
                                   GREATEST(service.service_date, service.service_date_to),
                                   planned.last_day, dated.delivered_day) AS last_day
                   FROM order_leistungen service
                   LEFT JOIN orders o ON o.id = service.order_id
                   CROSS JOIN LATERAL (
                       SELECT {ORDER_SERVICE_APPOINTMENT_DAY_SQL} AS appointment_day,
                              (service.delivered_at AT TIME ZONE 'Europe/Berlin')::date
                                  AS delivered_day
                   ) dated
                   CROSS JOIN {ORDER_PLANNED_PERIOD_SQL}
                   WHERE service.id = ANY($1)
               ) days"#
        );
        let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(&source_line_ids)
            .fetch_one(&mut *conn)
            .await?;
        service_days.extend(
            row.try_get::<Option<NaiveDate>, _>("first_day")
                .unwrap_or_default(),
        );
        service_days.extend(
            row.try_get::<Option<NaiveDate>, _>("last_day")
                .unwrap_or_default(),
        );
    }
    let supplier_days = supplier_invoice_days(line_items);
    if !service_days.is_empty() {
        service_days.extend(supplier_days);
        return Ok(day_span(&service_days));
    }
    let line_count = line_items.as_array().map_or(0, Vec::len);
    if !supplier_days.is_empty() && supplier_days.len() == line_count {
        return Ok(day_span(&supplier_days));
    }

    match order_id {
        Some(order_id) => order_planned_period(conn, order_id).await,
        None => Ok(None),
    }
}

/// The order's planned period: its first and last appointment, else the
/// start and end set on the order (owner 2026-11-17). The «Новый счёт»
/// dialog proposes the same period (`ORDER_PLANNED_PERIOD_SQL`).
pub(crate) async fn order_planned_period(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<Option<(NaiveDate, NaiveDate)>, sqlx::Error> {
    let sql = format!(
        "SELECT planned.first_day, planned.last_day FROM orders o, {ORDER_PLANNED_PERIOD_SQL} WHERE o.id = $1"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(order_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row.and_then(|row| {
        row.try_get::<Option<NaiveDate>, _>("first_day")
            .unwrap_or_default()
            .zip(
                row.try_get::<Option<NaiveDate>, _>("last_day")
                    .unwrap_or_default(),
            )
    }))
}

/// `LATERAL` subquery `planned(first_day, last_day)` of an order `o`: the
/// first and last appointment not cancelled, else `date_from`/`date_to`.
pub(crate) const ORDER_PLANNED_PERIOD_SQL: &str = r#"LATERAL (
    SELECT CASE WHEN visits.first_day IS NOT NULL THEN visits.first_day
                WHEN o.date_from IS NOT NULL AND o.date_to IS NOT NULL THEN o.date_from END
               AS first_day,
           CASE WHEN visits.first_day IS NOT NULL THEN visits.last_day
                WHEN o.date_from IS NOT NULL AND o.date_to IS NOT NULL THEN o.date_to END
               AS last_day
    FROM (
        SELECT min(appointment.date) AS first_day, max(appointment.date) AS last_day
        FROM appointments appointment
        WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'
    ) visits
) planned"#;

/// The service period staff set on the invoice: a range, or only its end
/// («bis MM.YYYY»).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StatedServicePeriod {
    pub from: Option<NaiveDate>,
    pub to: NaiveDate,
}

impl StatedServicePeriod {
    pub(crate) fn from_columns(from: Option<NaiveDate>, to: Option<NaiveDate>) -> Option<Self> {
        to.map(|to| Self { from, to })
    }

    /// The period as a day range, when both ends are known.
    pub(crate) fn range(self) -> Option<(NaiveDate, NaiveDate)> {
        self.from.map(|from| (from, self.to))
    }
}

/// Money that arrived before the invoice was issued, as the invoice states it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReceivedPayment {
    pub received_on: NaiveDate,
    pub amount: Decimal,
}

impl ReceivedPayment {
    pub(crate) fn from_columns(on: Option<NaiveDate>, amount: Option<Decimal>) -> Option<Self> {
        on.zip(amount).map(|(received_on, amount)| Self {
            received_on,
            amount,
        })
    }
}

/// Paid advance money that the release of a final invoice set off as a
/// payment because no VAT category of the final took it (owner 2026-11-17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SetOffAdvanceRest {
    pub invoice_number: String,
    pub amount: Decimal,
}

/// The advance rests the release of `invoice_id` set off, as the issued
/// invoice states them (also when a Storno reversed them later).
pub(super) async fn load_set_off_advance_rests(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<SetOffAdvanceRest>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT advance.invoice_number, transfer.amount_gross
           FROM invoice_credit_transfers transfer
           JOIN invoices advance ON advance.id = transfer.source_invoice_id
           WHERE transfer.final_release_invoice_id = $1
             AND transfer.target_invoice_id = $1
           ORDER BY transfer.created_at, transfer.id"#,
    )
    .bind(invoice_id)
    .fetch_all(conn)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SetOffAdvanceRest {
                invoice_number: row
                    .try_get::<Option<String>, _>("invoice_number")?
                    .unwrap_or_default(),
                amount: row.try_get("amount_gross")?,
            })
        })
        .collect()
}

/// Service days (Europe/Berlin) of the Concierge service lines.
fn concierge_service_days(line_items: &Value) -> Vec<NaiveDate> {
    let mut days: Vec<NaiveDate> = line_items
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item.get("source").and_then(Value::as_str) == Some("concierge_service"))
        .filter_map(|item| item.get("source_service_date").and_then(Value::as_str))
        .filter_map(|raw| DateTime::parse_from_rfc3339(raw.trim()).ok())
        .map(|instant| crate::app_time::date_of(instant.with_timezone(&Utc)))
        .collect();
    days.extend(
        line_items
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| {
                item.get("source").and_then(Value::as_str)
                    == Some(super::counterparty::COUNTERPARTY_LINE_SOURCE)
            })
            .filter_map(|item| item.get("service_date").and_then(Value::as_str))
            .filter_map(|raw| NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok()),
    );
    days
}

/// Invoice dates of the re-billed receipts and supplier invoices.
fn supplier_invoice_days(line_items: &Value) -> Vec<NaiveDate> {
    line_items
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("source_invoice_date").and_then(Value::as_str))
        .filter_map(|raw| NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok())
        .collect()
}

fn day_span(days: &[NaiveDate]) -> Option<(NaiveDate, NaiveDate)> {
    days.iter().min().copied().zip(days.iter().max().copied())
}

/// The day an order service (alias `service`) was rendered (§ 14 Abs. 4
/// Nr. 6 UStG): the day of its medical appointment, of the appointment its
/// interpreter report covers, or of the service group's appointment; a
/// service without any of them (marked delivered by hand) has the day staff
/// stated then (`service_date`), else the day it was marked delivered. Before, interpreter hours were dated by the
/// approval of the report (verify2-A S2-4).
pub(crate) const ORDER_SERVICE_DAY_SQL: &str = r#"COALESCE(
    (SELECT appointment.date FROM appointments appointment
      WHERE appointment.id = service.source_medical_appointment_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM interpreter_reports report
       JOIN appointments appointment ON appointment.id = report.appointment_id
      WHERE report.id = service.source_interpreter_report_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM order_service_groups service_group
       JOIN appointments appointment ON appointment.id = service_group.appointment_id
      WHERE service_group.id = service.source_service_group_id
        AND appointment.status <> 'cancelled'),
    service.service_date,
    (service.delivered_at AT TIME ZONE 'Europe/Berlin')::date
)"#;

/// [`ORDER_SERVICE_DAY_SQL`] without the fallback to the day the service was
/// marked delivered: NULL for a service without an appointment.
pub(super) const ORDER_SERVICE_APPOINTMENT_DAY_SQL: &str = r#"COALESCE(
    (SELECT appointment.date FROM appointments appointment
      WHERE appointment.id = service.source_medical_appointment_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM interpreter_reports report
       JOIN appointments appointment ON appointment.id = report.appointment_id
      WHERE report.id = service.source_interpreter_report_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM order_service_groups service_group
       JOIN appointments appointment ON appointment.id = service_group.appointment_id
      WHERE service_group.id = service.source_service_group_id
        AND appointment.status <> 'cancelled')
)"#;

/// An order service (alias `service`) that was neither delivered nor approved
/// yet: still planned, or invoiced ahead of its delivery.
/// A planned block whose units were delivered on lines of their own (a
/// completed appointment, a second interpreter report) is rendered by them
/// (QA3 B S3: an interim of delivered hours read «услуги ещё не оказаны»).
pub(super) const SERVICE_NOT_RENDERED_SQL: &str = r#"(
    (( service.status = 'planned'
       OR (service.status = 'invoiced'
           AND service.delivered_at IS NULL
           AND service.approved_at IS NULL
           AND service.source_interpreter_report_id IS NULL))
     AND NOT EXISTS (
         SELECT 1 FROM order_leistungen sibling
         WHERE sibling.order_id = service.order_id
           AND sibling.id <> service.id
           AND service.agency_service_id IS NOT NULL
           AND sibling.agency_service_id = service.agency_service_id
           AND sibling.status IN ('delivered', 'approved', 'invoiced')
           AND (sibling.delivered_at IS NOT NULL OR sibling.approved_at IS NOT NULL
                OR sibling.source_interpreter_report_id IS NOT NULL
                OR sibling.source_medical_appointment_id IS NOT NULL)
     ))
)"#;

/// How many of the order services an invoice bills were not rendered yet
/// (§ 14 Abs. 4 Nr. 6 UStG, UStAE 14.5 Abs. 17). The warning before the
/// release, the printed invoice and the e-invoice all read this one answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ServicesNotRendered {
    /// Every billed order service is delivered or approved.
    #[default]
    None,
    /// Some are rendered: their period is printed, the others are named as
    /// not rendered yet.
    Some,
    /// None is rendered: the invoice says so and claims no service date.
    All,
}

impl ServicesNotRendered {
    pub(crate) fn any(self) -> bool {
        self != Self::None
    }
}

/// Whether the invoice bills order services that were neither delivered nor
/// approved yet (a settlement invoice ahead of the treatment), and whether it
/// bills rendered ones next to them.
async fn services_not_rendered(
    conn: &mut PgConnection,
    line_items: &Value,
) -> Result<ServicesNotRendered, sqlx::Error> {
    let source_line_ids = super::extract_source_line_ids(line_items);
    if source_line_ids.is_empty() {
        return Ok(ServicesNotRendered::None);
    }
    let sql = format!(
        r#"SELECT COUNT(*) FILTER (WHERE {SERVICE_NOT_RENDERED_SQL}) AS not_rendered,
                  COUNT(*) FILTER (
                      WHERE service.status <> 'cancelled'
                        AND NOT {SERVICE_NOT_RENDERED_SQL}
                  ) AS rendered
           FROM order_leistungen service
           WHERE service.id = ANY($1)"#
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(&source_line_ids)
        .fetch_one(&mut *conn)
        .await?;
    let not_rendered = row.try_get::<i64, _>("not_rendered")?;
    let rendered = row.try_get::<i64, _>("rendered")?;
    Ok(if not_rendered == 0 {
        ServicesNotRendered::None
    } else if rendered == 0 {
        ServicesNotRendered::All
    } else {
        ServicesNotRendered::Some
    })
}

/// First and last service day of the billed order services that are rendered
/// (delivered or approved). The planned ones give no date: neither their own
/// appointment nor the order's other appointments.
async fn load_rendered_service_period(
    conn: &mut PgConnection,
    line_items: &Value,
) -> Result<Option<(NaiveDate, NaiveDate)>, sqlx::Error> {
    let source_line_ids = super::extract_source_line_ids(line_items);
    if source_line_ids.is_empty() {
        return Ok(None);
    }
    let sql = format!(
        r#"SELECT min(service_day) AS first_day, max(service_day) AS last_day
           FROM (
               SELECT {ORDER_SERVICE_DAY_SQL} AS service_day
               FROM order_leistungen service
               WHERE service.id = ANY($1)
                 AND service.status <> 'cancelled'
                 AND NOT {SERVICE_NOT_RENDERED_SQL}
               UNION ALL
               -- The last day of a basket item rendered over a period.
               SELECT service.service_date_to
               FROM order_leistungen service
               WHERE service.id = ANY($1)
                 AND service.status <> 'cancelled'
                 AND service.service_date_to IS NOT NULL
                 AND NOT {SERVICE_NOT_RENDERED_SQL}
               UNION ALL
               -- A planned block rendered by its delivered units: their days.
               SELECT {ORDER_SERVICE_DAY_SQL}
               FROM order_leistungen block
               JOIN order_leistungen service
                 ON service.order_id = block.order_id
                AND service.id <> block.id
                AND block.agency_service_id IS NOT NULL
                AND service.agency_service_id = block.agency_service_id
                AND service.status IN ('delivered', 'approved', 'invoiced')
               WHERE block.id = ANY($1)
                 AND block.status IN ('planned', 'invoiced')
                 AND block.delivered_at IS NULL
                 AND block.approved_at IS NULL
           ) days"#
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(&source_line_ids)
        .fetch_one(&mut *conn)
        .await?;
    Ok(row
        .try_get::<Option<NaiveDate>, _>("first_day")
        .unwrap_or_default()
        .zip(
            row.try_get::<Option<NaiveDate>, _>("last_day")
                .unwrap_or_default(),
        ))
}

/// The time of supply an invoice states (§ 14 Abs. 4 Nr. 6 UStG): the period
/// of its services and whether it bills services still ahead.
///
/// An interim invoice that bills a service neither delivered nor approved
/// says so. When none of its services is rendered it claims no date at all —
/// not from planned appointments either; when some are, the period is the one
/// of the rendered services. An advance invoice is a prepayment request by
/// its title and keeps the period of the order.
///
/// A final invoice settles the order: what it bills counts as rendered. It
/// never prints «Leistung noch nicht erbracht» or an expected period, only
/// the service period of its services, else of the order (owner 2026-11-28).
pub(super) async fn load_invoice_service_timing(
    conn: &mut PgConnection,
    invoice_type: &str,
    order_id: Option<Uuid>,
    line_items: &Value,
) -> Result<(Option<(NaiveDate, NaiveDate)>, ServicesNotRendered), sqlx::Error> {
    let not_rendered = if invoice_type == "interim" {
        services_not_rendered(conn, line_items).await?
    } else {
        ServicesNotRendered::None
    };
    let period = match not_rendered {
        ServicesNotRendered::None => {
            match load_invoice_service_period(conn, order_id, line_items).await? {
                Some(period) => Some(period),
                // Rendered by delivered units of a planned block: their days,
                // never the invoice date (QA3 B S3).
                None if invoice_type == "interim" => {
                    load_rendered_service_period(conn, line_items).await?
                }
                None => None,
            }
        }
        ServicesNotRendered::Some => load_rendered_service_period(conn, line_items).await?,
        ServicesNotRendered::All => None,
    };
    Ok((period, not_rendered))
}

/// How a VAT breakdown row is taxed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum VatGroupKind {
    Taxed,
    /// 0 % and not a pass-through cost.
    ZeroRated,
    /// Pass-through cost (durchlaufender Posten).
    Passthrough,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VatBreakdownRow {
    pub kind: VatGroupKind,
    pub rate: Decimal,
    pub net: Decimal,
    pub vat: Decimal,
    pub gross: Decimal,
}

fn vat_group_kind(vat_rate: Decimal, is_cost_passthrough: bool) -> VatGroupKind {
    if vat_rate > Decimal::ZERO {
        VatGroupKind::Taxed
    } else if is_cost_passthrough {
        VatGroupKind::Passthrough
    } else {
        VatGroupKind::ZeroRated
    }
}

/// Adds one line's amounts to the row of its kind and rate.
fn add_to_vat_rows(
    rows: &mut Vec<VatBreakdownRow>,
    kind: VatGroupKind,
    rate: Decimal,
    (net, vat, gross): (Decimal, Decimal, Decimal),
) {
    let rate = rate.normalize();
    match rows
        .iter_mut()
        .find(|row| row.kind == kind && row.rate == rate)
    {
        Some(row) => {
            row.net += net;
            row.vat += vat;
            row.gross += gross;
        }
        None => rows.push(VatBreakdownRow {
            kind,
            rate,
            net,
            vat,
            gross,
        }),
    }
}

/// Rounds the summed rows to cents; taxed rates first, highest first.
fn finish_vat_rows(mut rows: Vec<VatBreakdownRow>) -> Vec<VatBreakdownRow> {
    for row in &mut rows {
        row.net = row.net.round_cents();
        row.vat = row.vat.round_cents();
        row.gross = row.gross.round_cents();
    }
    rows.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| right.rate.cmp(&left.rate))
    });
    rows
}

/// Net, VAT and gross per rate, summed from the stored line amounts so the
/// rows add up to the invoice totals. Taxed rates come first, highest first.
pub(super) fn vat_breakdown(lines: &[InvoicePdfLineItem]) -> Vec<VatBreakdownRow> {
    let mut rows: Vec<VatBreakdownRow> = Vec::new();
    for line in lines {
        add_to_vat_rows(
            &mut rows,
            vat_group_kind(line.vat_rate_value, line.is_cost_passthrough),
            line.vat_rate_value,
            (line.line_net, line.line_vat, line.line_gross_value),
        );
    }
    finish_vat_rows(rows)
}

/// An advance invoice credited against a settlement invoice, as the
/// settlement invoice states it (§ 14 Abs. 5 Satz 2 UStG): the advance
/// invoice's number and date, and the net and VAT per rate of the amount
/// credited (the rows add up to it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DeductedAdvance {
    pub invoice_number: String,
    pub issue_date: NaiveDate,
    pub rows: Vec<VatBreakdownRow>,
}

/// Net, VAT and gross per rate that an advance invoice still charges once
/// its active credit notes are taken off: the VAT split the advance invoice
/// itself printed (a prepayment advance splits the prepayment over the
/// quote's VAT groups when it is created, see
/// `build_prepayment_advance_snapshot`).
pub(super) fn advance_vat_rows(
    line_items: &Value,
    credits: &[credit_notes::ExistingCredit],
) -> Vec<VatBreakdownRow> {
    let mut rows: Vec<VatBreakdownRow> = Vec::new();
    for line in credit_notes::creditable_lines(line_items, credits) {
        add_to_vat_rows(
            &mut rows,
            vat_group_kind(line.vat_rate, line.is_cost_passthrough),
            line.vat_rate,
            (
                line.net - line.credited_net,
                line.vat - line.credited_vat,
                line.gross - line.credited_gross,
            ),
        );
    }
    let mut rows = finish_vat_rows(rows);
    rows.retain(|row| row.gross > Decimal::ZERO);
    rows
}

/// The part of an advance's VAT rows that `amount` (gross) credits. The
/// whole advance keeps its rows exactly as invoiced. A part (an advance paid
/// only in part, or larger than what the settlement invoice asks for) takes
/// the same share of every row's gross and VAT, the share the advance
/// invoice's own payment is booked with (`invoice_cash_targets`); rounding
/// cents go to the first row that is not a pass-through cost, so the
/// pass-through share matches that booking exactly.
pub(super) fn deducted_advance_rows(
    advance_rows: &[VatBreakdownRow],
    amount: Decimal,
) -> Vec<VatBreakdownRow> {
    let amount = amount.round_cents();
    let total: Decimal = advance_rows.iter().map(|row| row.gross).sum();
    if amount <= Decimal::ZERO || total <= Decimal::ZERO {
        return Vec::new();
    }
    if amount >= total {
        return advance_rows.to_vec();
    }
    let share = |part: Decimal| (amount * part / total).round_cents();
    let mut rows = advance_rows
        .iter()
        .map(|row| {
            let (gross, vat) = (share(row.gross), share(row.vat));
            VatBreakdownRow {
                kind: row.kind,
                rate: row.rate,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect::<Vec<_>>();
    let rest = amount - rows.iter().map(|row| row.gross).sum::<Decimal>();
    if !rest.is_zero() {
        let index = rows
            .iter()
            .position(|row| row.kind != VatGroupKind::Passthrough)
            .unwrap_or(0);
        rows[index].gross += rest;
        rows[index].net += rest;
    }
    rows.retain(|row| !row.gross.is_zero() || !row.vat.is_zero());
    rows
}

/// Advances credited against `invoice_id`, oldest advance invoice first, one
/// entry per advance invoice however often it was applied. Read through the
/// caller's connection, so a release renders exactly the advances it has
/// just credited.
pub(super) async fn load_deducted_advances(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<DeductedAdvance>, sqlx::Error> {
    // Per category as stored on each allocation (money QA 2026-11-15);
    // allocations made before take the former pro rata share
    // (`advance_rows::allocation_rows`).
    let allocations = super::advance_rows::allocation_rows(conn, invoice_id, false).await?;
    let mut per_advance = std::collections::BTreeMap::<Uuid, Vec<VatBreakdownRow>>::new();
    for allocation in &allocations {
        super::advance_rows::add_rows(
            per_advance
                .entry(allocation.advance_invoice_id)
                .or_default(),
            &allocation.rows,
        );
    }
    let advance_ids = per_advance.keys().copied().collect::<Vec<_>>();
    let rows = sqlx::query(
        r#"SELECT advance.id, advance.invoice_number, advance.issued_at
           FROM invoices advance
           WHERE advance.id = ANY($1)
           ORDER BY advance.issued_at, advance.id"#,
    )
    .bind(&advance_ids)
    .fetch_all(&mut *conn)
    .await?;
    let mut advances = Vec::with_capacity(rows.len());
    for row in rows {
        let advance_id = row.try_get::<Uuid, _>("id")?;
        let mut deducted = finish_vat_rows(per_advance.remove(&advance_id).unwrap_or_default());
        deducted.retain(|item| !item.gross.is_zero() || !item.vat.is_zero());
        advances.push(DeductedAdvance {
            invoice_number: row
                .try_get::<Option<String>, _>("invoice_number")?
                .unwrap_or_default(),
            issue_date: super::invoice_document_date(row.try_get::<DateTime<Utc>, _>("issued_at")?),
            rows: deducted,
        });
    }
    Ok(advances)
}

/// The statutory reasons printed for 0 % lines that are not pass-through
/// costs: each line's tax profile reason (QA3 B S2-2), the same the embedded
/// e-invoice states; lines without one keep the former classification.
pub(super) fn zero_rate_exemption_note(lines: &[InvoicePdfLineItem]) -> Option<String> {
    let mut reasons: Vec<String> = Vec::new();
    for line in lines
        .iter()
        .filter(|line| !line.is_cost_passthrough && line.vat_rate_value <= Decimal::ZERO)
    {
        let reason = line.exemption_reason.clone().or_else(|| {
            zugferd::line_exemption_reason(line.vat_rate_value, false).map(str::to_string)
        });
        if let Some(reason) = reason
            && !reasons.contains(&reason)
        {
            reasons.push(reason);
        }
    }
    (!reasons.is_empty()).then(|| reasons.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipient_reads_the_resolved_json_and_names_missing_address_parts() {
        let recipient = InvoiceRecipient::from_json(
            &json!({
                "kind": "relation",
                "is_payer": true,
                "name": "Max Muster",
                "street": "Nebenweg 2",
                "zip": "80331",
                "city": "München",
                "country": "Deutschland",
                "email": "max@example.test",
            }),
            true,
        );
        assert!(recipient.is_payer && recipient.frozen);
        assert_eq!(recipient.country_code.as_deref(), Some("DE"));
        assert_eq!(
            recipient.address_lines(),
            vec!["Nebenweg 2", "80331 München", "Deutschland"]
        );
        assert!(recipient.has_complete_address());

        let contact = InvoiceRecipient::from_json(
            &json!({ "kind": "contact", "is_payer": true, "name": "Ivan Payer", "street": " " }),
            false,
        );
        assert_eq!(
            missing_address_parts(&contact),
            vec!["street", "zip", "city", "country"]
        );
        assert!(!contact.has_postal_address());
        assert_eq!(
            InvoiceRecipient::from_json(&Value::Null, false).kind,
            "patient"
        );
    }

    fn line(rate: &str, passthrough: bool, net: &str, vat: &str) -> InvoicePdfLineItem {
        let net = Decimal::from_str_exact(net).unwrap();
        let vat = Decimal::from_str_exact(vat).unwrap();
        InvoicePdfLineItem {
            description: "Line".to_string(),
            comment: None,
            service_day: None,
            quantity: "1".to_string(),
            unit: None,
            unit_price: net.to_string(),
            vat_rate: rate.to_string(),
            vat_rate_value: Decimal::from_str_exact(rate).unwrap(),
            is_cost_passthrough: passthrough,
            line_gross: (net + vat).to_string(),
            line_net: net,
            line_vat: vat,
            line_gross_value: net + vat,
            discount: None,
            exemption_reason: None,
        }
    }

    #[test]
    fn each_zero_rate_line_prints_its_profile_reason_once() {
        let mut exempt = line("0", false, "30", "0");
        exempt.exemption_reason = Some("Steuerfreie Leistung".to_string());
        let lines = vec![
            line("0", false, "50", "0"),
            exempt.clone(),
            exempt,
            line("0", true, "200", "0"),
        ];
        assert_eq!(
            zero_rate_exemption_note(&lines).as_deref(),
            Some("Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG; Steuerfreie Leistung")
        );
    }

    #[test]
    fn breakdown_sums_lines_per_rate_and_orders_taxed_rates_first() {
        let lines = vec![
            line("0", true, "200", "0"),
            line("7", false, "10", "0.70"),
            line("19", false, "100", "19"),
            line("0", false, "50", "0"),
            line("19", false, "20.5", "3.90"),
        ];
        let rows = vat_breakdown(&lines);
        let summary = rows
            .iter()
            .map(|row| {
                format!(
                    "{:?} {}% {} {} {}",
                    row.kind,
                    row.rate,
                    crate::money::cents_string(row.net),
                    crate::money::cents_string(row.vat),
                    crate::money::cents_string(row.gross)
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            vec![
                "Taxed 19% 120.50 22.90 143.40",
                "Taxed 7% 10.00 0.70 10.70",
                "ZeroRated 0% 50.00 0.00 50.00",
                "Passthrough 0% 200.00 0.00 200.00",
            ]
        );
        assert_eq!(
            zero_rate_exemption_note(&lines).as_deref(),
            Some("Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG")
        );
        // Pass-through lines alone carry no § 4 note.
        assert_eq!(zero_rate_exemption_note(&lines[..1]), None);
    }

    fn summary(rows: &[VatBreakdownRow]) -> Vec<String> {
        rows.iter()
            .map(|row| {
                format!(
                    "{:?} {}% {} {} {}",
                    row.kind,
                    row.rate,
                    crate::money::cents_string(row.net),
                    crate::money::cents_string(row.vat),
                    crate::money::cents_string(row.gross)
                )
            })
            .collect()
    }

    /// Prepayment advance of the QA walkthrough: 1,000 over a quote with a
    /// 19 % group, medical care and pass-through costs.
    fn walkthrough_advance_lines() -> Value {
        json!([
            {
                "description": "Anzahlung – Anteil 0 % USt.", "quantity": "1",
                "unit_price": "336.63", "vat_rate": "0", "is_cost_passthrough": false,
                "line_net": "336.63", "line_vat": "0", "line_gross": "336.63"
            },
            {
                "description": "Anzahlung – Anteil 19 % USt.", "quantity": "1",
                "unit_price": "314.98", "vat_rate": "19", "is_cost_passthrough": false,
                "line_net": "314.98", "line_vat": "59.85", "line_gross": "374.83"
            },
            {
                "description": "Anzahlung – Anteil Auslagen", "quantity": "1",
                "unit_price": "288.54", "vat_rate": "0", "is_cost_passthrough": true,
                "line_net": "288.54", "line_vat": "0", "line_gross": "288.54"
            }
        ])
    }

    #[test]
    fn a_fully_credited_advance_keeps_the_vat_split_it_was_invoiced_with() {
        let advance = advance_vat_rows(&walkthrough_advance_lines(), &[]);
        let expected = vec![
            "Taxed 19% 314.98 59.85 374.83",
            "ZeroRated 0% 336.63 0.00 336.63",
            "Passthrough 0% 288.54 0.00 288.54",
        ];
        assert_eq!(summary(&advance), expected);
        assert_eq!(
            summary(&deducted_advance_rows(&advance, Decimal::new(1000, 0))),
            expected
        );
        assert!(deducted_advance_rows(&advance, Decimal::ZERO).is_empty());
    }

    #[test]
    fn a_partly_credited_advance_takes_the_same_share_of_every_row() {
        // Only 400 of the 1,000 advance was paid, so only 400 is credited:
        // 40 % of every row's gross and VAT, as the payment was booked.
        let advance = advance_vat_rows(&walkthrough_advance_lines(), &[]);
        let rows = deducted_advance_rows(&advance, Decimal::new(400, 0));
        assert_eq!(
            summary(&rows),
            vec![
                "Taxed 19% 125.99 23.94 149.93",
                "ZeroRated 0% 134.65 0.00 134.65",
                "Passthrough 0% 115.42 0.00 115.42",
            ]
        );
        // 1.50: the shares add up to 1.49; the cent goes to the first row
        // that is not a pass-through cost.
        let rows = deducted_advance_rows(&advance, Decimal::new(150, 2));
        assert_eq!(
            summary(&rows),
            vec![
                "Taxed 19% 0.48 0.09 0.57",
                "ZeroRated 0% 0.50 0.00 0.50",
                "Passthrough 0% 0.43 0.00 0.43",
            ]
        );
    }

    #[test]
    fn credit_notes_on_the_advance_leave_their_rate_out_of_the_deduction() {
        // A credit note took 100 gross off the 19 % share of the advance.
        let credit = credit_notes::ExistingCredit {
            vat: Decimal::new(1597, 2),
            gross: Decimal::new(100, 0),
            lines: Some(vec![credit_notes::CreditNoteLine {
                invoice_line_index: 1,
                description: "Anzahlung – Anteil 19 % USt.".to_string(),
                quantity: None,
                unit_price: None,
                vat_rate: Decimal::new(19, 0),
                is_cost_passthrough: false,
                discount_percent: Decimal::ZERO,
                net: Decimal::new(8403, 2),
                vat: Decimal::new(1597, 2),
                gross: Decimal::new(100, 0),
            }]),
        };
        let advance = advance_vat_rows(&walkthrough_advance_lines(), &[credit]);
        assert_eq!(
            summary(&advance),
            vec![
                "Taxed 19% 230.95 43.88 274.83",
                "ZeroRated 0% 336.63 0.00 336.63",
                "Passthrough 0% 288.54 0.00 288.54",
            ]
        );
        // A fully credited line drops out.
        let whole_line = credit_notes::ExistingCredit {
            vat: Decimal::ZERO,
            gross: Decimal::new(28854, 2),
            lines: Some(vec![credit_notes::CreditNoteLine {
                invoice_line_index: 2,
                description: String::new(),
                quantity: None,
                unit_price: None,
                vat_rate: Decimal::ZERO,
                is_cost_passthrough: true,
                discount_percent: Decimal::ZERO,
                net: Decimal::new(28854, 2),
                vat: Decimal::ZERO,
                gross: Decimal::new(28854, 2),
            }]),
        };
        let advance = advance_vat_rows(&walkthrough_advance_lines(), &[whole_line]);
        assert_eq!(advance.len(), 2);
        assert!(
            advance
                .iter()
                .all(|row| row.kind != VatGroupKind::Passthrough)
        );
    }

    #[test]
    fn an_advance_without_lines_is_one_group_at_its_implied_rate() {
        let rows = advance_vat_rows(
            &json!([{ "line_net": "100.00", "line_vat": "19.00", "line_gross": "119.00" }]),
            &[],
        );
        assert_eq!(summary(&rows), vec!["Taxed 19% 100.00 19.00 119.00"]);
    }

    #[test]
    fn concierge_and_receipt_lines_carry_their_own_service_days() {
        let lines = json!([
            {
                "source": "concierge_service",
                "source_service_date": "2026-11-11T23:30:00+00:00",
            },
            { "source": "concierge_service", "source_service_date": null },
            { "source": "external_invoice", "source_invoice_date": "2026-11-10" },
            { "source": "manual" },
        ]);
        let day = |d| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        // 23:30 UTC is already the next day in Berlin.
        assert_eq!(concierge_service_days(&lines), vec![day(12)]);
        assert_eq!(supplier_invoice_days(&lines), vec![day(10)]);
        assert_eq!(day_span(&[day(12), day(10)]), Some((day(10), day(12))));
        assert_eq!(day_span(&[]), None);
    }

    #[test]
    fn invoice_recipient_places_optional_address_supplement_before_street() {
        let with_supplement = InvoiceRecipient::from_json(
            &json!({
                "name": "Tim Muster",
                "address_supplement": "Institut auf dem Rosenberg",
                "street": "Höhenweg 60",
                "zip": "9000",
                "city": "St. Gallen",
                "country": "CH",
                "is_payer": false,
                "kind": "patient"
            }),
            false,
        );
        assert_eq!(
            with_supplement.address_lines(),
            vec![
                "Institut auf dem Rosenberg".to_string(),
                "Höhenweg 60".to_string(),
                "9000 St. Gallen".to_string(),
                "Schweiz".to_string(),
            ]
        );
        assert!(missing_address_parts(&with_supplement).is_empty());

        let without_supplement = InvoiceRecipient::from_json(
            &json!({
                "name": "Tim Muster",
                "street": "Höhenweg 60",
                "zip": "9000",
                "city": "St. Gallen",
                "country": "CH",
                "is_payer": false,
                "kind": "patient"
            }),
            false,
        );
        assert_eq!(
            without_supplement.address_lines(),
            vec![
                "Höhenweg 60".to_string(),
                "9000 St. Gallen".to_string(),
                "Schweiz".to_string(),
            ]
        );
        assert!(missing_address_parts(&without_supplement).is_empty());
    }
}
