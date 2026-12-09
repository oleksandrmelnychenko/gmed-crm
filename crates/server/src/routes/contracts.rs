use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post, put},
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding};
use crate::routes::invoices::termination_settlements;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/agency-services",
            get(list_agency_services).post(create_agency_service),
        )
        .route("/agency-services/order", put(reorder_agency_services))
        .route(
            "/agency-services/{service_id}/update",
            post(update_agency_service),
        )
        .route(
            "/agency-services/{service_id}/price-versions",
            post(create_agency_service_price_version),
        )
        .route(
            "/agency-services/{service_id}/price-versions/{price_version_id}",
            post(update_agency_service_price_version).delete(delete_agency_service_price_version),
        )
        .route(
            "/agency-services/{service_id}",
            delete(delete_agency_service),
        )
        .route(
            "/framework-contracts",
            get(list_framework_contracts).post(create_framework_contract),
        )
        .route(
            "/framework-contracts/{contract_id}",
            get(get_framework_contract).delete(delete_framework_contract),
        )
        .route(
            "/framework-contracts/{contract_id}/status",
            post(update_framework_contract_status),
        )
        .route(
            "/framework-contracts/{contract_id}/contracting-party",
            post(set_framework_contract_party),
        )
        .route(
            "/framework-contracts/{contract_id}/terminate",
            post(terminate_framework_contract),
        )
        .route(
            "/framework-contracts/{contract_id}/termination-preview",
            get(preview_framework_contract_termination),
        )
        .route("/quotes", get(list_quotes))
        .route(
            "/orders/{order_id}/quotes",
            get(list_order_quotes).post(create_quote),
        )
        .route("/quotes/{quote_id}", get(get_quote).delete(delete_quote))
        .route("/quotes/{quote_id}/versions", get(list_quote_versions))
        .route("/quotes/{quote_id}/status", post(update_quote_status))
        .route(
            "/quotes/{quote_id}/internal-note",
            post(update_quote_internal_note),
        )
        .route(
            "/documents/{id}/extend-quote-validity",
            post(extend_estimate_quote_validity),
        )
}

#[derive(Deserialize)]
struct ListFrameworkContractsQuery {
    search: Option<String>,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    status: Option<String>,
}

#[derive(Deserialize)]
struct ListAgencyServicesQuery {
    search: Option<String>,
    active_only: Option<bool>,
}

#[derive(Deserialize)]
struct ReorderAgencyServicesRequest {
    service_ids: Vec<Uuid>,
}

const MAX_REORDERED_AGENCY_SERVICES: usize = 2000;

#[derive(Deserialize)]
struct CreateFrameworkContractRequest {
    patient_id: Option<String>,
    lead_id: Option<String>,
    signed_at: Option<String>,
    valid_from: Option<String>,
    conditions: Option<Value>,
    status: Option<String>,
    client_reference: Option<String>,
}

#[derive(Deserialize)]
struct TerminateFrameworkContractRequest {
    reason: Option<String>,
}

#[derive(Deserialize)]
struct UpdateFrameworkContractStatusRequest {
    status: String,
    signed_at: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    conditions: Option<Value>,
}

#[derive(Deserialize)]
struct ListQuotesQuery {
    search: Option<String>,
    order_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    status: Option<String>,
    /// Only quotes an invoice can still be created from, so an open quote is
    /// not pushed out of the capped list by newer closed ones.
    #[serde(default)]
    invoiceable: bool,
}

#[derive(Deserialize, Clone)]
struct QuoteLineItemInput {
    description_items: Option<Vec<crate::service_description::ServiceDescriptionItem>>,
    description: String,
    quantity: f64,
    unit_price: f64,
    vat_rate: Option<f64>,
    is_cost_passthrough: Option<bool>,
    /// Discount in percent (0–100, two decimals); none when left out.
    #[serde(default)]
    discount_percent: Option<Value>,
    source_order_leistung_id: Option<Uuid>,
    external_document_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    notes: Option<String>,
    #[serde(default)]
    tax_profile_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct CreateQuoteRequest {
    valid_until: Option<String>,
    /// Customer remark, printed on the cost estimate and copied into its
    /// invoices.
    notes: Option<String>,
    /// Staff-only note: never printed, never copied into invoices.
    internal_note: Option<String>,
    line_items: Option<Vec<QuoteLineItemInput>>,
}

#[derive(Deserialize)]
struct UpdateQuoteInternalNoteRequest {
    /// Empty or absent clears the note.
    internal_note: Option<String>,
}

#[derive(Deserialize)]
struct UpdateQuoteStatusRequest {
    status: String,
    paid_amount: Option<f64>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct UpsertAgencyServiceRequest {
    description_items: Option<Vec<crate::service_description::ServiceDescriptionItem>>,
    service_key: Option<String>,
    service_name: String,
    description: Option<String>,
    unit_label: Option<String>,
    unit_price: f64,
    currency: Option<String>,
    vat_rate: Option<f64>,
    is_active: Option<bool>,
    valid_from: String,
    valid_to: Option<String>,
    /// Flat fee that becomes due in full when the framework contract is
    /// terminated (e.g. the treatment-organisation Pauschale).
    due_in_full_on_termination: Option<bool>,
    /// Russian UI name and description; the base texts are the German
    /// document texts. Absent keeps the stored value, empty clears it.
    name_ru: Option<String>,
    description_ru: Option<String>,
}

#[derive(Deserialize)]
struct CreateAgencyServicePriceVersionRequest {
    name: String,
    unit_price: Decimal,
    currency: Option<String>,
    vat_rate: Option<Decimal>,
    valid_from: String,
    valid_to: Option<String>,
}

struct NormalizedAgencyServicePriceVersion {
    name: String,
    unit_price: Decimal,
    currency: String,
    vat_rate: Decimal,
    valid_from: NaiveDate,
    valid_to: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AgencyServiceKeyUpdate {
    /// Leave the stored key unchanged on update; generate a slug on create.
    Keep,
    /// Explicitly clear a system assignment (`service_key: ""`) to a generated custom slug.
    ClearToGenerated,
    /// Bind an explicit normalized key (e.g. `interpreter_hours`, `treatment_organization`).
    Set(String),
}

struct NormalizedAgencyServicePayload {
    description_items: Option<serde_json::Value>,
    service_key: AgencyServiceKeyUpdate,
    service_name: String,
    description: Option<String>,
    unit_label: String,
    unit_price: Decimal,
    currency: String,
    vat_rate: Decimal,
    is_active: bool,
    valid_from: NaiveDate,
    valid_to: Option<NaiveDate>,
    due_in_full_on_termination: Option<bool>,
    /// `None`: not sent (keep); `Some(None)`: clear.
    name_ru: Option<Option<String>>,
    description_ru: Option<Option<String>>,
}

#[derive(Serialize, Clone)]
struct QuoteLineItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    description_items: Option<Value>,
    description: String,
    quantity: String,
    unit_price: String,
    vat_rate: String,
    is_cost_passthrough: bool,
    /// The line's discount in percent and its amount, only on a line with a
    /// discount (owner 2026-11-18); `line_net` is after the discount.
    #[serde(skip_serializing_if = "Option::is_none")]
    discount_percent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    discount_amount: Option<String>,
    line_net: String,
    line_vat: String,
    line_gross: String,
    source_order_leistung_id: Option<Uuid>,
    external_document_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    notes: Option<String>,
    /// The order position's tax profile and its category (owner
    /// 2026-11-19): invoices bill this profile's rate and category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tax_profile_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vat_category: Option<String>,
}

/// `discount_percent` and `discount_amount` of a stored line: both only when
/// the line has a discount, so lines without one keep their stored shape.
fn line_discount_fields(
    quantity: Decimal,
    unit_price: Decimal,
    discount_percent: Decimal,
) -> (Option<String>, Option<String>) {
    if discount_percent <= Decimal::ZERO {
        return (None, None);
    }
    (
        Some(decimal_to_string(discount_percent)),
        Some(decimal_to_string(money::line_discount_amount(
            quantity,
            unit_price,
            discount_percent,
        ))),
    )
}

struct OrderAccessContext {
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    contract_id: Option<Uuid>,
    order_number: String,
}

impl OrderAccessContext {
    fn subject(&self) -> Result<access::RecordSubject, access::RecordSubjectError> {
        if let Some(patient_id) = self.patient_id {
            Ok(access::RecordSubject::Patient(patient_id))
        } else {
            access::RecordSubject::from_ids(None, self.lead_id)
        }
    }
}

struct QuoteTotals {
    total_net: Decimal,
    total_vat: Decimal,
    total_gross: Decimal,
}

struct QuoteVersionSnapshotInput {
    quote_id: Uuid,
    order_id: Uuid,
    quote_number: String,
    status: String,
    total_net: Decimal,
    total_vat: Decimal,
    total_gross: Decimal,
    valid_until: Option<NaiveDate>,
    paid_amount: Decimal,
    paid_at: Option<DateTime<Utc>>,
    line_items: Value,
    notes: Option<String>,
    change_reason: Option<String>,
    /// `None` for a change the system made (automatic quote expiry).
    created_by: Option<Uuid>,
}

/// A framework contract has no dates (owner decision): it runs from signature
/// until it is terminated, so there is no `expired` status (existing rows were
/// migrated to `terminated` by 20260928211200).
fn is_valid_contract_status(value: &str) -> bool {
    matches!(value, "draft" | "sent" | "signed" | "terminated")
}

/// A signed contract goes back to draft or sent only while no order runs
/// under it (status active or paused): those orders were accepted on the
/// signed contract.
/// A signed framework contract is binding once signed with evidence and cannot
/// be rolled back to `draft` or `sent`; terminate it and issue a new contract.
fn contract_status_rollback_blocked(current: &str, next: &str, _running_orders: i64) -> bool {
    current == "signed" && matches!(next, "draft" | "sent")
}

/// The fields a signed framework contract was signed with.
#[derive(Debug, Clone, PartialEq)]
struct FrameworkContractTerms {
    signed_at: Option<DateTime<Utc>>,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    conditions: Option<Value>,
}

impl FrameworkContractTerms {
    fn to_json(&self) -> Value {
        json!({
            "signed_at": self.signed_at.map(|value| value.to_rfc3339()),
            "valid_from": self.valid_from.map(|value| value.to_string()),
            "valid_to": self.valid_to.map(|value| value.to_string()),
            "conditions": self.conditions,
        })
    }
}

/// A signed contract stays as it was signed: a `signed → signed` call must
/// not rewrite the signing time, the dates or the conditions. Returns the
/// requested fields that differ from the stored ones; a field the request
/// leaves out is kept and never counts. The signing time is compared to the
/// minute, the precision of the status form.
fn changed_signed_contract_fields(
    stored: &FrameworkContractTerms,
    requested: &FrameworkContractTerms,
) -> Vec<&'static str> {
    let minute = |value: DateTime<Utc>| value.timestamp().div_euclid(60);
    let mut changed = Vec::new();
    if requested
        .signed_at
        .is_some_and(|value| stored.signed_at.map(minute) != Some(minute(value)))
    {
        changed.push("signed_at");
    }
    if requested.valid_from.is_some() && requested.valid_from != stored.valid_from {
        changed.push("valid_from");
    }
    if requested.valid_to.is_some() && requested.valid_to != stored.valid_to {
        changed.push("valid_to");
    }
    if requested.conditions.is_some() && requested.conditions != stored.conditions {
        changed.push("conditions");
    }
    changed
}

fn patient_contract_status(framework_status: &str) -> &str {
    match framework_status {
        "draft" => "not_started",
        status => status,
    }
}

/// The patient's contract status as its framework contracts give it, or `None`
/// while the patient has no framework contract.
pub(crate) async fn effective_patient_contract_status<'e, E>(
    executor: E,
    patient_id: Uuid,
) -> Result<Option<String>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    // A framework contract is concluded for an unlimited term and ends only by
    // termination, so a signed contract is the effective patient status even
    // if another contract is edited afterwards. In the absence of one, prefer
    // the most advanced actionable contract (sent, then draft) over historical
    // terminated records.
    let framework_status = sqlx::query_scalar::<_, String>(
        r#"SELECT status
           FROM framework_contracts
           WHERE patient_id = $1
           ORDER BY CASE status
                      WHEN 'signed' THEN 0
                      WHEN 'sent' THEN 1
                      WHEN 'draft' THEN 2
                      WHEN 'terminated' THEN 3
                      ELSE 4
                    END,
                    updated_at DESC,
                    created_at DESC,
                    id DESC
           LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_optional(executor)
    .await?;

    Ok(framework_status.map(|status| patient_contract_status(&status).to_string()))
}

pub(crate) async fn sync_patient_contract_status_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let Some(status) = effective_patient_contract_status(&mut **tx, patient_id).await? else {
        return Ok(None);
    };

    sqlx::query(
        r#"UPDATE patients
           SET legal_status = jsonb_set(
                   COALESCE(legal_status, '{}'::jsonb),
                   '{contract_status}',
                   to_jsonb($2::text),
                   true
               ),
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(&status)
    .execute(&mut **tx)
    .await?;

    Ok(Some(status))
}

/// A quote is valid through its `valid_until` day (a Europe/Berlin calendar
/// day); from the next day on it has expired. Without a date it stays valid.
fn quote_validity_passed(valid_until: Option<NaiveDate>, today: NaiveDate) -> bool {
    valid_until.is_some_and(|date| date < today)
}

const QUOTE_EXPIRY_CHECK_INTERVAL_SECS: u64 = 60 * 60;

#[derive(Debug, Default)]
pub struct QuoteExpiryRunSummary {
    pub expired: u64,
}

/// Expire open offers whose validity date has passed: `draft` and `sent`
/// quotes with `valid_until` before today (Europe/Berlin). Accepted quotes are
/// agreed and stay; a quote an invoice was already issued from stays too (it
/// is the basis of that invoice). Each expiry writes a version snapshot and
/// its audit row in the same transaction; nobody is recorded as the actor.
pub async fn run_quote_expiry_once(state: &AppState) -> Result<QuoteExpiryRunSummary, sqlx::Error> {
    let today = crate::app_time::today();
    let mut summary = QuoteExpiryRunSummary::default();
    let candidates = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT quote.id
           FROM quotes quote
           WHERE quote.status IN ('draft', 'sent')
             AND quote.valid_until < $1
             AND NOT EXISTS (
                 SELECT 1 FROM invoices invoice
                 WHERE invoice.quote_id = quote.id AND invoice.status <> 'cancelled'
             )
           ORDER BY quote.valid_until, quote.id"#,
    )
    .bind(today)
    .fetch_all(&state.db)
    .await?;

    for quote_id in candidates {
        let mut tx = state.db.begin().await?;
        let row = sqlx::query(
            r#"UPDATE quotes quote
               SET status = 'expired'
               FROM quotes previous
               WHERE previous.id = quote.id
                 AND quote.id = $1
                 AND quote.status IN ('draft', 'sent')
                 AND quote.valid_until < $2
                 AND NOT EXISTS (
                     SELECT 1 FROM invoices invoice
                     WHERE invoice.quote_id = quote.id AND invoice.status <> 'cancelled'
                 )
               RETURNING quote.order_id, quote.quote_number, previous.status AS previous_status,
                         quote.total_net, quote.total_vat, quote.total_gross, quote.valid_until,
                         quote_recorded_cash_paid(quote.id) AS paid_amount,
                         quote_recorded_cash_received_at(quote.id) AS paid_at,
                         quote.line_items, quote.notes"#,
        )
        .bind(quote_id)
        .bind(today)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            continue;
        };
        let order_id = row.try_get::<Uuid, _>("order_id")?;
        let quote_number = row.try_get::<String, _>("quote_number")?;
        let previous_status = row.try_get::<String, _>("previous_status")?;
        let valid_until = row.try_get::<Option<NaiveDate>, _>("valid_until")?;
        insert_quote_version_snapshot(
            &mut tx,
            &QuoteVersionSnapshotInput {
                quote_id,
                order_id,
                quote_number: quote_number.clone(),
                status: "expired".to_string(),
                total_net: row.try_get::<Decimal, _>("total_net")?,
                total_vat: row.try_get::<Decimal, _>("total_vat")?,
                total_gross: row.try_get::<Decimal, _>("total_gross")?,
                valid_until,
                paid_amount: row
                    .try_get::<Option<Decimal>, _>("paid_amount")?
                    .unwrap_or(Decimal::ZERO),
                paid_at: row.try_get::<Option<DateTime<Utc>>, _>("paid_at")?,
                line_items: row.try_get::<Value, _>("line_items")?,
                notes: row.try_get::<Option<String>, _>("notes")?,
                change_reason: Some("expired".to_string()),
                created_by: None,
            },
        )
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "auto_expire_quote",
                None,
                "quote",
                Some(quote_id),
                json!({
                    "quote_number": quote_number,
                    "order_id": order_id,
                    "previous_status": previous_status,
                    "status": "expired",
                    "valid_until": valid_until.map(|date| date.to_string()),
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        summary.expired += 1;
        crate::realtime::publish_quote_event(
            state,
            None,
            "quote.status_changed",
            quote_id,
            json!({
                "status": "expired",
                "previous_status": previous_status,
                "order_id": order_id,
                "reason": "valid_until_passed",
            }),
        )
        .await;
    }
    Ok(summary)
}

pub fn spawn_quote_expiry_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            QUOTE_EXPIRY_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            match run_quote_expiry_once(&state).await {
                Ok(summary) if summary.expired > 0 => {
                    tracing::info!(
                        expired = summary.expired,
                        "Quote expiry scheduler expired quotes"
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::error!(error = %error, "Quote expiry scheduler failed");
                }
            }
        }
    });
}

/// Quote statuses a list can filter by. `superseded` is set only by the system
/// when a newer quote of the same order is created; staff cannot choose it.
fn is_valid_quote_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "sent" | "accepted" | "rejected" | "expired" | "superseded"
    )
}

/// Framework contract and cost estimate numbers carry the German date
/// (Europe/Berlin, `crate::app_time`), not the UTC one: a contract created at
/// 00:30 in Berlin belongs to that day (owner 2026-10-23).
fn gen_contract_number(seq: i64) -> String {
    contract_number_on(crate::app_time::today(), seq)
}

fn gen_quote_number(seq: i64) -> String {
    quote_number_on(crate::app_time::today(), seq)
}

fn contract_number_on(date: NaiveDate, seq: i64) -> String {
    format!("FC-{}-{:04}", date.format("%Y%m%d"), seq)
}

fn quote_number_on(date: NaiveDate, seq: i64) -> String {
    format!("KV-{}-{:04}", date.format("%Y%m%d"), seq)
}

fn parse_optional_date(value: Option<&str>) -> Result<Option<NaiveDate>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| "Invalid date (YYYY-MM-DD)"),
        _ => Ok(None),
    }
}

fn parse_optional_datetime(value: Option<&str>) -> Result<Option<DateTime<Utc>>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => DateTime::parse_from_rfc3339(raw)
            .map(|value| Some(value.with_timezone(&Utc)))
            .map_err(|_| "Invalid datetime (RFC3339)"),
        _ => Ok(None),
    }
}

fn parse_optional_subject_uuid(
    value: Option<&str>,
    invalid_message: &'static str,
) -> Result<Option<Uuid>, &'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => Uuid::parse_str(raw).map(Some).map_err(|_| invalid_message),
        None => Ok(None),
    }
}

fn decimal_to_string(value: Decimal) -> String {
    money::money_string(value)
}

fn quantity_to_string(value: Decimal) -> String {
    value.round_commercial(4).normalize().to_string()
}

fn quote_decimal_value(value: Option<&Value>) -> Decimal {
    value
        .and_then(|value| match value {
            Value::String(value) => value.parse::<Decimal>().ok(),
            Value::Number(value) => value.to_string().parse::<Decimal>().ok(),
            _ => None,
        })
        .unwrap_or(Decimal::ZERO)
}

fn strict_quote_decimal_value(value: Option<&Value>) -> Option<Decimal> {
    value.and_then(|value| match value {
        Value::String(value) => value.parse::<Decimal>().ok(),
        Value::Number(value) => value.to_string().parse::<Decimal>().ok(),
        _ => None,
    })
}

fn quote_line_signature(
    description: &str,
    quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
    is_cost_passthrough: bool,
    discount_percent: Decimal,
    tax_profile_id: Option<Uuid>,
) -> String {
    json!([
        description.trim(),
        quantity_to_string(quantity),
        decimal_to_string(unit_price),
        decimal_to_string(vat_rate),
        is_cost_passthrough,
        decimal_to_string(discount_percent),
        tax_profile_id.map(|id| id.to_string()),
    ])
    .to_string()
}

fn normalized_quote_line_signatures(
    items: &[QuoteLineItem],
    include_tax_profile: bool,
) -> Vec<String> {
    let mut signatures = items
        .iter()
        .filter_map(|item| {
            Some(quote_line_signature(
                &item.description,
                item.quantity.parse::<Decimal>().ok()?,
                item.unit_price.parse::<Decimal>().ok()?,
                item.vat_rate.parse::<Decimal>().ok()?,
                item.is_cost_passthrough,
                item.discount_percent
                    .as_deref()
                    .map_or(Some(Decimal::ZERO), |value| value.parse::<Decimal>().ok())?,
                include_tax_profile.then_some(item.tax_profile_id).flatten(),
            ))
        })
        .collect::<Vec<_>>();
    signatures.sort();
    signatures
}

fn stored_quote_line_signatures(value: &Value) -> Option<(Vec<String>, bool)> {
    let items = value.as_array()?;
    let mut signatures = Vec::with_capacity(items.len());
    let mut has_tax_profile = false;
    for item in items {
        let item = item.as_object()?;
        let tax_profile_id = item
            .get("tax_profile_id")
            .and_then(Value::as_str)
            .and_then(|raw| Uuid::parse_str(raw).ok());
        if tax_profile_id.is_some() {
            has_tax_profile = true;
        }
        signatures.push(quote_line_signature(
            item.get("description")?.as_str()?,
            strict_quote_decimal_value(item.get("quantity"))?,
            strict_quote_decimal_value(item.get("unit_price"))?,
            strict_quote_decimal_value(item.get("vat_rate"))?,
            crate::money::json_line_pass_through(&item),
            money::json_discount_percent(&Value::Object(item.clone())),
            tax_profile_id,
        ));
    }
    signatures.sort();
    Some((signatures, has_tax_profile))
}

fn quote_lines_match_persisted(value: &Value, persisted: &[QuoteLineItem]) -> bool {
    let Some((stored, compare_tax_profiles)) = stored_quote_line_signatures(value) else {
        return false;
    };
    // A quote stored before its lines named the tax profile states none: it
    // is compared without it, like a request that names none. Else every such
    // quote would read as outdated, since each order service has a profile.
    !stored.is_empty()
        && stored == normalized_quote_line_signatures(persisted, compare_tax_profiles)
}

fn line_source_order_leistung_id(item: &Value) -> Option<Uuid> {
    item.get("source_order_leistung_id")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
}

/// The quote lines with what invoices bill of them and what a final invoice
/// proposes, and the delivered services outside the quote (owner
/// 2026-11-17, `invoices::final_delivery`), from a quote row.
fn invoiceable_quote_lines(row: &sqlx::postgres::PgRow) -> (Value, Value) {
    let line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| json!([]));
    let facts = crate::routes::invoices::final_delivery::parse_facts(
        &row.try_get::<Value, _>("order_service_facts")
            .unwrap_or_else(|_| json!([])),
    );
    let closed = row
        .try_get::<Vec<i32>, _>("final_closed_lines")
        .unwrap_or_default();
    let cancelled_source_line_ids = row
        .try_get::<Vec<Uuid>, _>("cancelled_source_line_ids")
        .unwrap_or_default()
        .into_iter()
        .collect::<BTreeSet<_>>();
    build_invoiceable_quote_lines(
        line_items,
        &row.try_get::<Value, _>("invoiced_quantities")
            .unwrap_or_else(|_| json!({})),
        &row.try_get::<Value, _>("service_quantities")
            .unwrap_or_else(|_| json!({})),
        &row.try_get::<Value, _>("invoiced_amounts")
            .unwrap_or_else(|_| json!({})),
        &facts,
        &closed,
        &cancelled_source_line_ids,
    )
}

fn build_invoiceable_quote_lines(
    line_items: Value,
    invoiced_quantities: &Value,
    service_quantities: &Value,
    invoiced_amounts: &Value,
    facts: &[crate::routes::invoices::final_delivery::OrderServiceFact],
    closed: &[i32],
    cancelled_source_line_ids: &BTreeSet<Uuid>,
) -> (Value, Value) {
    let plan = crate::routes::invoices::final_delivery::delivery_plan(
        line_items.as_array().map(Vec::as_slice).unwrap_or_default(),
        facts,
        None,
    );
    let extras = plan
        .extras
        .iter()
        .map(crate::routes::invoices::final_delivery::extra_service_json)
        .collect::<Vec<_>>();
    let mut lines = add_remaining_quote_quantities(
        line_items,
        invoiced_quantities,
        service_quantities,
        invoiced_amounts,
        cancelled_source_line_ids,
    );
    for (index, item) in lines.as_array_mut().into_iter().flatten().enumerate() {
        let quoted = quote_decimal_value(item.get("quantity")).round_commercial(2);
        let invoiced = quote_decimal_value(item.get("invoiced_quantity"));
        let source_service_cancelled = line_source_order_leistung_id(item)
            .is_some_and(|service_id| cancelled_source_line_ids.contains(&service_id));
        let delivery = plan.lines.get(index).cloned().unwrap_or_default();
        let closed_by_final = i32::try_from(index).is_ok_and(|index| closed.contains(&index));
        let Some(map) = item.as_object_mut() else {
            continue;
        };
        complete_legacy_quote_line_amounts(map);
        map.insert(
            "service_cancelled".to_string(),
            json!(source_service_cancelled),
        );
        // What an interim invoice refuses (QA3 C S1-1, T1-26): a cancelled
        // linked service, the estimated outlays, and a pass-through cost not
        // incurred yet.
        let line_value = Value::Object(map.clone());
        let interim_blocked = if source_service_cancelled {
            Some("service_cancelled")
        } else if crate::routes::invoices::final_delivery::is_estimated_outlays_line(&line_value) {
            Some("estimated_outlays")
        } else if money::json_line_pass_through(&line_value)
            && delivery.linked_quantity.is_some()
            && delivery.linked_actual.is_none()
        {
            Some("pass_through_not_incurred")
        } else {
            None
        };
        map.insert("interim_blocked".to_string(), json!(interim_blocked));
        // The service's terms changed after the estimate: no invoice bills
        // the line before a new estimate version (QA3 D S2-2).
        map.insert("terms_outdated".to_string(), json!(delivery.terms_changed));
        // Beside an active final invoice only a line credited on it in full
        // is open again.
        if closed_by_final {
            map.insert("remaining_quantity".to_string(), json!("0"));
            map.insert("fully_invoiced".to_string(), json!(true));
        }
        map.insert(
            "delivery_basis".to_string(),
            json!(if source_service_cancelled || delivery.tracked() {
                "actual"
            } else {
                "estimate"
            }),
        );
        map.insert(
            "final_quantity".to_string(),
            Value::String(decimal_to_string(if source_service_cancelled {
                Decimal::ZERO
            } else {
                (delivery.final_total(quoted) - invoiced).max(Decimal::ZERO)
            })),
        );
        // What the final credits back when the line bills nothing more: a
        // quantity an interim billed and the order never delivered (QA3 C
        // S1-1, `final_delivery::not_delivered_credit_line`).
        let tracked = !source_service_cancelled
            && (delivery.linked_quantity.is_some() || delivery.tracked_by_siblings);
        let credit_quantity = if tracked {
            (invoiced - delivery.final_total(quoted)).max(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        if credit_quantity > Decimal::ZERO {
            let billed = money::LineAmounts {
                net: quote_decimal_value(map.get("invoiced_net")),
                vat: quote_decimal_value(map.get("invoiced_gross"))
                    - quote_decimal_value(map.get("invoiced_net")),
                gross: quote_decimal_value(map.get("invoiced_gross")),
            };
            if let Some((_, amounts)) =
                crate::routes::invoices::final_delivery::not_delivered_credit_line(
                    &Value::Object(map.clone()),
                    index,
                    invoiced,
                    credit_quantity,
                    billed,
                )
            {
                map.insert(
                    "not_delivered_credit_quantity".to_string(),
                    json!(decimal_to_string(credit_quantity)),
                );
                map.insert(
                    "not_delivered_credit_net".to_string(),
                    json!(decimal_to_string(-amounts.net)),
                );
                map.insert(
                    "not_delivered_credit_gross".to_string(),
                    json!(decimal_to_string(-amounts.gross)),
                );
            }
        }
    }
    (lines, Value::Array(extras))
}

/// A legacy/seed quote line stored without its VAT rate or line amounts
/// (QA verify2 D-O1): the rate and amounts an invoice bills it with — the
/// missing rate is 0 % as in `build_selected_invoice_snapshot`, the amounts
/// are quantity × unit price with that rate, as the invoice prices them.
fn complete_legacy_quote_line_amounts(map: &mut serde_json::Map<String, Value>) {
    let present = |map: &serde_json::Map<String, Value>, key: &str| {
        map.get(key)
            .is_some_and(|value| !value.is_null() && value.as_str() != Some(""))
    };
    if !present(map, "vat_rate") {
        map.insert("vat_rate".to_string(), json!("0"));
    }
    if present(map, "line_net") && present(map, "line_vat") && present(map, "line_gross") {
        return;
    }
    let quantity = quote_decimal_value(map.get("quantity"));
    let unit_price = quote_decimal_value(map.get("unit_price")).round_cents();
    let vat_rate = quote_decimal_value(map.get("vat_rate")).round_commercial(2);
    let discount = map
        .get("discount_percent")
        .map(|value| money::json_discount_percent(&json!({ "discount_percent": value })))
        .unwrap_or(Decimal::ZERO);
    let amounts = crate::money::line_amounts(quantity, unit_price, vat_rate, discount);
    for (key, value) in [
        ("line_net", amounts.net),
        ("line_vat", amounts.vat),
        ("line_gross", amounts.gross),
    ] {
        if !present(map, key) {
            map.insert(key.to_string(), json!(decimal_to_string(value)));
        }
    }
}

fn add_remaining_quote_quantities(
    mut line_items: Value,
    allocated_quantities: &Value,
    service_quantities: &Value,
    invoiced_amounts: &Value,
    cancelled_source_line_ids: &BTreeSet<Uuid>,
) -> Value {
    let Some(items) = line_items.as_array_mut() else {
        return line_items;
    };
    for (index, item) in items.iter_mut().enumerate() {
        let source_service_cancelled = line_source_order_leistung_id(item)
            .is_some_and(|service_id| cancelled_source_line_ids.contains(&service_id));
        let quoted = quote_decimal_value(item.get("quantity"));
        let allocated = quote_decimal_value(allocated_quantities.get(index.to_string().as_str()));
        // What a settlement invoice bills: the delivered quantity, never more
        // than quoted (`build_selected_invoice_snapshot`, QA 2026-10-31). A
        // cancelled order service is never billable (T1-26): do not fall back
        // to the original quoted quantity because `service_quantities` filters
        // out cancelled rows.
        let actual = if source_service_cancelled {
            Some(Decimal::ZERO)
        } else {
            item.get("source_order_leistung_id")
                .and_then(Value::as_str)
                .and_then(|service_id| service_quantities.get(service_id))
                .map(|quantity| quote_decimal_value(Some(quantity)))
        };
        let billable = if source_service_cancelled {
            Decimal::ZERO
        } else {
            actual.map_or(quoted, |quantity| quantity.min(quoted))
        };
        let remaining = (billable - allocated)
            .max(Decimal::ZERO)
            .round_commercial(2);
        if let Some(map) = item.as_object_mut() {
            if let Some(actual) = actual.filter(|quantity| *quantity != quoted) {
                map.insert(
                    "actual_quantity".to_string(),
                    Value::String(decimal_to_string(actual)),
                );
            }
            map.insert(
                "service_cancelled".to_string(),
                json!(source_service_cancelled),
            );
            map.insert(
                "invoiced_quantity".to_string(),
                Value::String(decimal_to_string(allocated)),
            );
            // What the invoices of this quote bill of the line: the dialog
            // prices the part completing it as its exact rest (QA
            // 2026-11-15, A-1, `money::line_part_amounts`).
            let billed = invoiced_amounts.get(index.to_string().as_str());
            for (field, key) in [("invoiced_net", "net"), ("invoiced_gross", "gross")] {
                map.insert(
                    field.to_string(),
                    Value::String(decimal_to_string(quote_decimal_value(
                        billed.and_then(|amounts| amounts.get(key)),
                    ))),
                );
            }
            map.insert(
                "remaining_quantity".to_string(),
                Value::String(decimal_to_string(remaining)),
            );
            map.insert(
                "fully_invoiced".to_string(),
                json!(remaining <= Decimal::ZERO),
            );
        }
    }
    line_items
}

fn normalize_agency_service_key(value: &str) -> Result<String, &'static str> {
    let trimmed = value.trim().to_lowercase();
    if trimmed.is_empty() {
        return Err("Service key is required");
    }
    if trimmed.len() > 80 {
        return Err("Service key cannot exceed 80 characters");
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
    {
        return Err("Service key may contain only lowercase letters, digits, '_' and '-'");
    }
    Ok(trimmed)
}

fn parse_agency_service_key_update(
    value: Option<&str>,
) -> Result<AgencyServiceKeyUpdate, &'static str> {
    match value {
        None => Ok(AgencyServiceKeyUpdate::Keep),
        Some(raw) if raw.trim().is_empty() => Ok(AgencyServiceKeyUpdate::ClearToGenerated),
        Some(raw) => normalize_agency_service_key(raw).map(AgencyServiceKeyUpdate::Set),
    }
}

fn normalize_agency_service_payload(
    body: UpsertAgencyServiceRequest,
) -> Result<NormalizedAgencyServicePayload, &'static str> {
    let service_name = body.service_name.trim();
    if service_name.is_empty() {
        return Err("Service name is required");
    }
    if service_name.len() > 160 {
        return Err("Service name cannot exceed 160 characters");
    }
    let service_key = parse_agency_service_key_update(body.service_key.as_deref())?;

    let description_items = body
        .description_items
        .map(crate::service_description::normalize_items)
        .transpose()?;
    let description = match description_items.as_ref() {
        Some(items) => crate::service_description::items_text(items),
        None => body
            .description
            .and_then(|value| (!value.trim().is_empty()).then(|| value.trim().to_string())),
    };
    let unit_label = body
        .unit_label
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unit".to_string());
    if unit_label.len() > 48 {
        return Err("Unit label cannot exceed 48 characters");
    }

    if !body.unit_price.is_finite() || body.unit_price < 0.0 {
        return Err("Unit price must be a valid non-negative number");
    }
    let unit_price =
        Decimal::try_from(body.unit_price).map_err(|_| "Unit price must be a valid number")?;

    let vat_input = body.vat_rate.unwrap_or(19.0);
    if !vat_input.is_finite() || !(0.0..=100.0).contains(&vat_input) {
        return Err("VAT rate must be between 0 and 100");
    }
    let vat_rate = Decimal::try_from(vat_input).map_err(|_| "VAT rate must be a valid number")?;

    let currency = body
        .currency
        .map(|value| value.trim().to_uppercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "EUR".to_string());
    if currency.len() > 8 {
        return Err("Currency cannot exceed 8 characters");
    }

    let valid_from =
        parse_optional_date(Some(body.valid_from.as_str()))?.ok_or("Valid-from is required")?;
    let valid_to = parse_optional_date(body.valid_to.as_deref())?;
    if let Some(valid_to) = valid_to
        && valid_to < valid_from
    {
        return Err("Valid-to cannot be earlier than valid-from");
    }

    let optional_text = |value: Option<String>, max: usize, message: &'static str| {
        value
            .map(|text| {
                let trimmed = text.trim().to_string();
                if trimmed.chars().count() > max {
                    Err(message)
                } else {
                    Ok((!trimmed.is_empty()).then_some(trimmed))
                }
            })
            .transpose()
    };
    let name_ru = optional_text(
        body.name_ru,
        160,
        "Russian service name cannot exceed 160 characters",
    )?;
    let description_ru = optional_text(
        body.description_ru,
        4000,
        "Russian description cannot exceed 4000 characters",
    )?;

    Ok(NormalizedAgencyServicePayload {
        description_items: description_items.map(|items| json!(items)),
        service_key,
        service_name: service_name.to_string(),
        description,
        unit_label,
        unit_price,
        currency,
        vat_rate,
        is_active: body.is_active.unwrap_or(true),
        valid_from,
        valid_to,
        due_in_full_on_termination: body.due_in_full_on_termination,
        name_ru,
        description_ru,
    })
}

fn normalize_agency_service_price_version(
    body: CreateAgencyServicePriceVersionRequest,
) -> Result<NormalizedAgencyServicePriceVersion, &'static str> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err("Price name is required");
    }
    if name.chars().count() > 160 {
        return Err("Price name cannot exceed 160 characters");
    }
    if body.unit_price < Decimal::ZERO {
        return Err("Unit price must be a valid non-negative number");
    }
    let vat_rate = body.vat_rate.unwrap_or(Decimal::new(19, 0));
    if vat_rate < Decimal::ZERO || vat_rate > Decimal::new(100, 0) {
        return Err("VAT rate must be between 0 and 100");
    }
    let currency = body
        .currency
        .map(|value| value.trim().to_uppercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "EUR".to_string());
    if currency.len() > 8 {
        return Err("Currency cannot exceed 8 characters");
    }
    let valid_from =
        parse_optional_date(Some(body.valid_from.as_str()))?.ok_or("Valid-from is required")?;
    let valid_to = parse_optional_date(body.valid_to.as_deref())?;
    if let Some(valid_to) = valid_to
        && valid_to < valid_from
    {
        return Err("Valid-to cannot be earlier than valid-from");
    }
    Ok(NormalizedAgencyServicePriceVersion {
        name,
        unit_price: body.unit_price.round_cents(),
        currency,
        vat_rate: vat_rate.round_commercial(2),
        valid_from,
        valid_to,
    })
}

fn generate_agency_service_key(service_name: &str) -> String {
    let mut base = service_name
        .trim()
        .to_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect::<String>();
    while base.contains("__") {
        base = base.replace("__", "_");
    }
    let base = base.trim_matches('_');
    let base = if base.is_empty() { "service" } else { base };
    let base = base.chars().take(56).collect::<String>();
    let suffix = Uuid::new_v4().simple().to_string();
    format!("{base}_{}", &suffix[..8])
}

async fn insert_quote_version_snapshot(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    snapshot: &QuoteVersionSnapshotInput,
) -> Result<i32, sqlx::Error> {
    sqlx::query("SELECT id FROM quotes WHERE id = $1 FOR UPDATE")
        .bind(snapshot.quote_id)
        .execute(&mut **tx)
        .await?;

    let version_number: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version_number), 0) + 1 FROM quote_versions WHERE quote_id = $1",
    )
    .bind(snapshot.quote_id)
    .fetch_one(&mut **tx)
    .await?;

    sqlx::query(
        r#"INSERT INTO quote_versions (
                quote_id, version_number, order_id, quote_number, status,
                total_net, total_vat, total_gross, valid_until, paid_amount, paid_at,
                line_items, notes, change_reason, created_by
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11,
                $12, $13, $14, $15
           )"#,
    )
    .bind(snapshot.quote_id)
    .bind(version_number)
    .bind(snapshot.order_id)
    .bind(snapshot.quote_number.as_str())
    .bind(snapshot.status.as_str())
    .bind(snapshot.total_net)
    .bind(snapshot.total_vat)
    .bind(snapshot.total_gross)
    .bind(snapshot.valid_until)
    .bind(snapshot.paid_amount)
    .bind(snapshot.paid_at)
    .bind(snapshot.line_items.clone())
    .bind(snapshot.notes.clone())
    .bind(snapshot.change_reason.clone())
    .bind(snapshot.created_by)
    .execute(&mut **tx)
    .await?;

    Ok(version_number)
}

/// An earlier quote of an order closed by a newer quote.
struct SupersededQuote {
    id: Uuid,
    quote_number: String,
    previous_status: String,
}

impl SupersededQuote {
    fn audit_json(&self) -> Value {
        json!({
            "id": self.id,
            "quote_number": self.quote_number,
            "previous_status": self.previous_status,
        })
    }
}

/// An open quote closed because its order was cancelled.
pub(crate) struct ClosedOrderQuote {
    pub id: Uuid,
    pub quote_number: String,
    pub previous_status: String,
}

/// Cancelling an order closes its open quotes (status `rejected`, a version
/// snapshot with change reason `order_cancelled`), so nothing more can be
/// invoiced from them; delivered services are billed from a new quote that
/// only lists them. The selection matches [`supersede_open_order_quotes_tx`]:
/// rejected, expired and superseded quotes and quotes settled by an active
/// final invoice stay as they are; invoices already issued remain valid.
/// Runs inside the order cancellation transaction after
/// [`lock_open_order_quotes_tx`].
pub(crate) async fn close_open_order_quotes_for_cancelled_order_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    actor_user_id: Uuid,
) -> Result<Vec<ClosedOrderQuote>, sqlx::Error> {
    let rows = sqlx::query(
        r#"UPDATE quotes quote
           SET status = 'rejected'
           FROM quotes previous
           WHERE previous.id = quote.id
             AND quote.order_id = $1
             AND quote.status NOT IN ('rejected', 'expired', 'superseded')
             AND NOT EXISTS (
                 SELECT 1 FROM invoices final_invoice
                 WHERE final_invoice.quote_id = quote.id
                   AND final_invoice.invoice_type = 'final'
                   AND final_invoice.status <> 'cancelled'
             )
           RETURNING quote.id, quote.quote_number, previous.status AS previous_status,
                     quote.total_net, quote.total_vat, quote.total_gross, quote.valid_until,
                     quote_recorded_cash_paid(quote.id) AS paid_amount,
                     quote_recorded_cash_received_at(quote.id) AS paid_at,
                     quote.line_items, quote.notes"#,
    )
    .bind(order_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut closed = Vec::with_capacity(rows.len());
    for row in rows {
        let quote_id = row.try_get::<Uuid, _>("id")?;
        let quote_number = row.try_get::<String, _>("quote_number")?;
        let snapshot = QuoteVersionSnapshotInput {
            quote_id,
            order_id,
            quote_number: quote_number.clone(),
            status: "rejected".to_string(),
            total_net: row.try_get::<Decimal, _>("total_net")?,
            total_vat: row.try_get::<Decimal, _>("total_vat")?,
            total_gross: row.try_get::<Decimal, _>("total_gross")?,
            valid_until: row.try_get::<Option<NaiveDate>, _>("valid_until")?,
            paid_amount: row
                .try_get::<Option<Decimal>, _>("paid_amount")?
                .unwrap_or(Decimal::ZERO),
            paid_at: row.try_get::<Option<DateTime<Utc>>, _>("paid_at")?,
            line_items: row.try_get::<Value, _>("line_items")?,
            notes: row.try_get::<Option<String>, _>("notes")?,
            change_reason: Some("order_cancelled".to_string()),
            created_by: Some(actor_user_id),
        };
        insert_quote_version_snapshot(tx, &snapshot).await?;
        closed.push(ClosedOrderQuote {
            id: quote_id,
            quote_number,
            previous_status: row.try_get::<String, _>("previous_status")?,
        });
    }
    closed.sort_by(|a, b| a.quote_number.cmp(&b.quote_number));
    Ok(closed)
}

/// The number of the quote the estimate `d` (alias of a `documents` row)
/// was generated for (`_quote_number` of its bindings; a signed version — the
/// scan of a paper signature, an electronically signed result — carries the
/// one of the PDF it replaced). `NULL` for an estimate made before the number
/// was kept.
const ESTIMATE_QUOTE_NUMBER: &str = r#"COALESCE(
    d.generated_bindings->>'_quote_number',
    (SELECT original.generated_bindings->>'_quote_number' FROM documents original
     WHERE original.id = d.replaces_document_id))"#;

/// Whether an estimate made for `printed` may accept the quote `number`.
fn estimate_names_quote(printed: Option<&str>, number: &str) -> bool {
    printed.is_none_or(|printed| printed == number)
}

/// The newest order_cost_estimate document of an order as the quote sees it:
/// whether it is signed, whether its terms are still the order's
/// (`document_terms_current`) and the quote number it was made for. `None`
/// without such a document.
async fn newest_estimate_document_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
) -> Result<Option<(bool, Option<bool>, Option<String>)>, sqlx::Error> {
    sqlx::query_as::<_, (bool, Option<bool>, Option<String>)>(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.signed_at IS NOT NULL, document_terms_current(d.id),
                  {ESTIMATE_QUOTE_NUMBER}
           FROM documents d
           WHERE d.order_id = $1
             AND d.generated_template_id = 'order_cost_estimate'
             AND d.status = 'active'
             AND d.file_deleted_at IS NULL
           ORDER BY d.created_at DESC, d.id DESC
           LIMIT 1"#
    )))
    .bind(order_id)
    .fetch_optional(&mut **tx)
    .await
}

/// The open quote of an order that the client's signature on the
/// Kostenvoranschlag accepts (owner decision 2026-11-11: an estimate is
/// confirmed by its signature — electronic, or on paper with the scan — and
/// no longer by a click).
struct QuoteToAccept {
    id: Uuid,
    previous_status: String,
}

/// `Ok(Ok(Some(_)))`: the order's current quote is open, matches the order
/// and is the one the estimate `document_id` was generated for;
/// `Ok(Ok(None))`: nothing to accept (no quote, or accepted already);
/// `Ok(Err(code))`: the signature cannot accept the quote as things stand —
/// the checks of the status route (`quote_outdated`), a quote that is closed
/// or past its validity (`quote_expired`, `quote_rejected`), and a document
/// that states other terms than the order or was made for an earlier quote
/// (`estimate_document_outdated`).
async fn quote_of_signed_estimate_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    document_id: Uuid,
) -> Result<Result<Option<QuoteToAccept>, &'static str>, sqlx::Error> {
    lock_open_order_quotes_tx(tx, order_id).await?;
    let Some(quote) = sqlx::query(
        r#"SELECT q.id, q.status, q.total_gross, q.line_items, q.valid_until, q.quote_number,
                  COALESCE(order_service_total_gross(o.id), o.total_estimated) AS total_estimated
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.order_id = $1 AND q.status <> 'superseded'
           ORDER BY q.created_at DESC, q.id DESC
           LIMIT 1
           FOR UPDATE OF q, o"#,
    )
    .bind(order_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(Ok(None));
    };
    let previous_status: String = quote.try_get("status")?;
    match previous_status.as_str() {
        "accepted" => return Ok(Ok(None)),
        "expired" => return Ok(Err("quote_expired")),
        "rejected" => return Ok(Err("quote_rejected")),
        _ => {}
    }
    if quote_validity_passed(
        quote.try_get::<Option<NaiveDate>, _>("valid_until")?,
        crate::app_time::today(),
    ) {
        return Ok(Err("quote_expired"));
    }
    let persisted =
        matching_order_quote_lines_tx(tx, order_id, &quote.try_get::<Value, _>("line_items")?)
            .await?;
    let current_total = compute_quote_totals(&persisted).total_gross;
    if persisted.is_empty()
        || !quote_lines_match_persisted(&quote.try_get::<Value, _>("line_items")?, &persisted)
        || quote.try_get::<Decimal, _>("total_gross")? != current_total
        || quote
            .try_get::<Option<Decimal>, _>("total_estimated")?
            .is_none_or(|total| total < current_total)
    {
        return Ok(Err("quote_outdated"));
    }
    // A version made before the order's services, period or prepayment terms
    // changed confirms terms the order no longer has; one made for another
    // quote prints another estimate number (release QA 2026-11-11: a new
    // quote was accepted on the signature given for the one it replaced).
    let (current, printed): (Option<bool>, Option<String>) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT document_terms_current(d.id), {ESTIMATE_QUOTE_NUMBER} FROM documents d WHERE d.id = $1"
    )))
    .bind(document_id)
    .fetch_one(&mut **tx)
    .await?;
    if current == Some(false)
        || !estimate_names_quote(
            printed.as_deref(),
            &quote.try_get::<String, _>("quote_number")?,
        )
    {
        return Ok(Err("estimate_document_outdated"));
    }
    Ok(Ok(Some(QuoteToAccept {
        id: quote.try_get("id")?,
        previous_status,
    })))
}

/// Why the signature of an order's Kostenvoranschlag could not accept the
/// order's quote right now, if at all: asked before a paper signature is
/// stored, so that staff recalculate the estimate first instead of holding a
/// signed document that confirms nothing.
pub(crate) async fn signed_estimate_quote_blocker_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    document_id: Uuid,
) -> Result<Option<&'static str>, sqlx::Error> {
    Ok(quote_of_signed_estimate_tx(tx, order_id, document_id)
        .await?
        .err())
}

/// The client signed the Kostenvoranschlag `document_id` of the order: the
/// order's open quote becomes accepted, with a version snapshot and an audit
/// row, in the transaction that records the signature. Returns the accepted
/// quote, or the reason nothing was accepted (`Err`), or `Ok(None)` when
/// there was nothing to accept.
pub(crate) async fn accept_quote_of_signed_estimate_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    document_id: Uuid,
    source: &str,
    actor: Option<Uuid>,
) -> Result<Result<Option<Uuid>, &'static str>, sqlx::Error> {
    let quote = match quote_of_signed_estimate_tx(tx, order_id, document_id).await? {
        Ok(Some(quote)) => quote,
        Ok(None) => return Ok(Ok(None)),
        Err(code) => return Ok(Err(code)),
    };
    let row = sqlx::query(
        r#"UPDATE quotes SET status = 'accepted' WHERE id = $1
           RETURNING quote_number, total_net, total_vat, total_gross, valid_until,
                     quote_recorded_cash_paid(id) AS paid_amount,
                     quote_recorded_cash_received_at(id) AS paid_at, line_items, notes"#,
    )
    .bind(quote.id)
    .fetch_one(&mut **tx)
    .await?;
    insert_quote_version_snapshot(
        tx,
        &QuoteVersionSnapshotInput {
            quote_id: quote.id,
            order_id,
            quote_number: row.try_get("quote_number")?,
            status: "accepted".to_string(),
            total_net: row.try_get("total_net")?,
            total_vat: row.try_get("total_vat")?,
            total_gross: row.try_get("total_gross")?,
            valid_until: row.try_get("valid_until")?,
            paid_amount: row
                .try_get::<Option<Decimal>, _>("paid_amount")?
                .unwrap_or(Decimal::ZERO),
            paid_at: row.try_get("paid_at")?,
            line_items: row.try_get("line_items")?,
            notes: row.try_get("notes")?,
            change_reason: Some("estimate_signed".to_string()),
            created_by: actor,
        },
    )
    .await?;
    crate::audit::write_in_transaction(
        tx,
        &crate::audit::domain_event(
            "update_quote_status",
            actor,
            "quote",
            Some(quote.id),
            serde_json::json!({
                "previous_status": quote.previous_status,
                "status": "accepted",
                "source": source,
                "signed_document_id": document_id,
                "order_id": order_id,
            }),
        ),
    )
    .await?;
    Ok(Ok(Some(quote.id)))
}

/// Lock the order's open quotes before the order services are read, in the
/// same order an invoice from a quote takes its locks (quote, then services).
/// An invoice racing the new quote then either commits first or finds its
/// quote closed.
pub(crate) async fn lock_open_order_quotes_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"SELECT id FROM quotes
           WHERE order_id = $1
             AND status NOT IN ('rejected', 'expired', 'superseded')
           ORDER BY id
           FOR UPDATE"#,
    )
    .bind(order_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(())
}

/// A new quote closes the order's older open quotes so nothing more can be
/// invoiced from them (the same service would otherwise be billable twice).
/// Quotes that are rejected, expired, already superseded or settled by an
/// active final invoice stay as they are; invoices already issued from a
/// closed quote remain valid. Every closed quote gets a version snapshot.
/// Runs inside the quote creation transaction after
/// [`lock_open_order_quotes_tx`].
async fn supersede_open_order_quotes_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    new_quote_id: Uuid,
    actor_user_id: Uuid,
) -> Result<Vec<SupersededQuote>, sqlx::Error> {
    // A statement of its own after the locks were taken, so it sees final
    // invoices committed while this transaction waited for them.
    let rows = sqlx::query(
        r#"UPDATE quotes quote
           SET status = 'superseded',
               superseded_by_quote_id = $2,
               superseded_at = now()
           FROM quotes previous
           WHERE previous.id = quote.id
             AND quote.order_id = $1
             AND quote.id <> $2
             AND quote.status NOT IN ('rejected', 'expired', 'superseded')
             AND NOT EXISTS (
                 SELECT 1 FROM invoices final_invoice
                 WHERE final_invoice.quote_id = quote.id
                   AND final_invoice.invoice_type = 'final'
                   AND final_invoice.status <> 'cancelled'
             )
           RETURNING quote.id, quote.quote_number, previous.status AS previous_status,
                     quote.total_net, quote.total_vat, quote.total_gross, quote.valid_until,
                     quote_recorded_cash_paid(quote.id) AS paid_amount,
                     quote_recorded_cash_received_at(quote.id) AS paid_at,
                     quote.line_items, quote.notes"#,
    )
    .bind(order_id)
    .bind(new_quote_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut superseded = Vec::with_capacity(rows.len());
    for row in rows {
        let quote_id = row.try_get::<Uuid, _>("id")?;
        let quote_number = row.try_get::<String, _>("quote_number")?;
        let snapshot = QuoteVersionSnapshotInput {
            quote_id,
            order_id,
            quote_number: quote_number.clone(),
            status: "superseded".to_string(),
            total_net: row.try_get::<Decimal, _>("total_net")?,
            total_vat: row.try_get::<Decimal, _>("total_vat")?,
            total_gross: row.try_get::<Decimal, _>("total_gross")?,
            valid_until: row.try_get::<Option<NaiveDate>, _>("valid_until")?,
            paid_amount: row
                .try_get::<Option<Decimal>, _>("paid_amount")?
                .unwrap_or(Decimal::ZERO),
            paid_at: row.try_get::<Option<DateTime<Utc>>, _>("paid_at")?,
            line_items: row.try_get::<Value, _>("line_items")?,
            notes: row.try_get::<Option<String>, _>("notes")?,
            change_reason: Some("superseded".to_string()),
            created_by: Some(actor_user_id),
        };
        insert_quote_version_snapshot(tx, &snapshot).await?;
        superseded.push(SupersededQuote {
            id: quote_id,
            quote_number,
            previous_status: row.try_get::<String, _>("previous_status")?,
        });
    }
    superseded.sort_by(|a, b| a.quote_number.cmp(&b.quote_number));
    Ok(superseded)
}

fn compute_quote_totals(items: &[QuoteLineItem]) -> QuoteTotals {
    let mut total_net = Decimal::ZERO;
    let mut total_vat = Decimal::ZERO;
    let mut total_gross = Decimal::ZERO;

    for item in items {
        total_net += Decimal::from_str_exact(&item.line_net).unwrap_or(Decimal::ZERO);
        total_vat += Decimal::from_str_exact(&item.line_vat).unwrap_or(Decimal::ZERO);
        total_gross += Decimal::from_str_exact(&item.line_gross).unwrap_or(Decimal::ZERO);
    }

    QuoteTotals {
        total_net: total_net.round_cents(),
        total_vat: total_vat.round_cents(),
        total_gross: total_gross.round_cents(),
    }
}

/// Kinds of documents GMED generates for a signature that count as signed only
/// with proof (owner decisions 2026-10-11): the scan of the signed copy
/// ("Подписано на бумаге", `POST /documents/{id}/paper-signature`) or a
/// qualified electronic signature — never a one-click confirmation. The
/// consents and the framework contract, the enhanced due diligence form and
/// the payer's cost coverage declaration (Kostenübernahmeerklärung). The
/// confirmation of an identity document is a check, not a signature, and stays
/// one click.
const PROOF_REQUIRED_SIGNATURE_KINDS: [&str; 5] = [
    "dsgvo",
    "confidentiality_release",
    "framework_contract",
    "enhanced_due_diligence",
    "cost_coverage_declaration",
];

/// Templates whose generated document counts as signed only with proof, under
/// whatever compliance kind staff confirm it (also `other`): the documents of
/// [`PROOF_REQUIRED_SIGNATURE_KINDS`] and the lead's patient form
/// (Patientenformular, `lead_self_disclosure`), which records no compliance
/// kind. The GwG identification sheet is GMED's own record and stays one
/// click. The single order (Einzelauftrag) since the owner decision of
/// 2026-10-12 (QA C2-14); the client's cost estimate and the payer's own
/// documents, which their parties sign like it (QA 2026-10-31).
const PROOF_REQUIRED_SIGNATURE_TEMPLATES: [&str; 14] = [
    "privacy_consents",
    "consent_data_release",
    "consent_data_release_child",
    "consent_data_release_single",
    "confidentiality_release",
    "framework_contract",
    "enhanced_due_diligence",
    "cost_coverage_declaration",
    "lead_self_disclosure",
    "single_order",
    "order_cost_estimate",
    "payer_self_disclosure",
    "patient_payer_statement",
    "payer_cost_estimate",
];

/// Whether `POST /documents/{id}/mark-signed` must refuse: the document is the
/// unsigned output of a template (`generated_template_id`) and the kind or the
/// template needs proof. An uploaded scan is the proof itself, and a version
/// that is already signed (paper scan, QES result) only receives its
/// compliance kind.
pub(crate) fn mark_signed_needs_proof(
    kind: &str,
    generated_template_id: Option<&str>,
    already_signed: bool,
) -> bool {
    let Some(template) = generated_template_id
        .map(str::trim)
        .filter(|template| !template.is_empty())
    else {
        return false;
    };
    !already_signed
        && (PROOF_REQUIRED_SIGNATURE_KINDS.contains(&kind)
            || PROOF_REQUIRED_SIGNATURE_TEMPLATES.contains(&template))
}

/// The refusal of [`mark_signed_needs_proof`].
pub(crate) fn signature_proof_required_response() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        "signature_evidence_required",
        "A generated document counts as signed only with the scan of the signed copy (paper signature) or an electronic signature",
    )
}

/// Whether a signed document of the framework contract exists (QES result or
/// the scan of the paper copy, created after the contract): the proof a
/// contract needs before staff may set it "signed" by hand.
async fn framework_contract_has_signed_document(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    contract_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM framework_contracts fc
               JOIN documents d
                 ON (fc.patient_id IS NOT NULL AND d.patient_id = fc.patient_id)
                 OR (fc.lead_id IS NOT NULL AND d.lead_id = fc.lead_id)
                 OR d.order_id IN (SELECT o.id FROM orders o WHERE o.contract_id = fc.id)
               WHERE fc.id = $1
                 AND d.signed_at IS NOT NULL
                 AND d.status <> 'archived'
                 AND d.file_deleted_at IS NULL
                 AND d.created_at >= fc.created_at
                 -- one naming a parent who no longer contracts proves nothing
                 AND document_terms_current(d.id) IS NOT FALSE
                 AND (d.generated_template_id = 'framework_contract'
                      OR d.art = 'framework_contract'
                      OR d.compliance_kind = 'framework_contract')
           )"#,
    )
    .bind(contract_id)
    .fetch_one(&mut **tx)
    .await
}

/// Whether a signed document or an active/completed electronic signature
/// request exists for this framework contract (created at or after the
/// contract), preventing deletion of a draft contract (T6-05).
async fn framework_contract_has_blocking_document(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    contract_id: Uuid,
) -> Result<bool, sqlx::Error> {
    if framework_contract_has_signed_document(tx, contract_id).await? {
        return Ok(true);
    }
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1
               FROM framework_contracts fc
               JOIN documents d
                 ON (fc.patient_id IS NOT NULL AND d.patient_id = fc.patient_id)
                 OR (fc.lead_id IS NOT NULL AND d.lead_id = fc.lead_id)
                 OR d.order_id IN (SELECT o.id FROM orders o WHERE o.contract_id = fc.id)
               JOIN document_signature_requests r
                 ON r.source_document_id = d.id
                 OR EXISTS (
                     SELECT 1
                     FROM document_signature_members m
                     WHERE m.request_id = r.id
                       AND m.document_id = d.id
                 )
               WHERE fc.id = $1
                 AND d.status <> 'archived'
                 AND d.file_deleted_at IS NULL
                 AND d.created_at >= fc.created_at
                 AND document_terms_current(d.id) IS NOT FALSE
                 AND (d.generated_template_id = 'framework_contract'
                      OR d.art = 'framework_contract'
                      OR d.compliance_kind = 'framework_contract')
                 AND r.status IN ('submitting', 'submission_unknown', 'pending', 'needs_review', 'completed')
           )"#,
    )
    .bind(contract_id)
    .fetch_one(&mut **tx)
    .await
}

/// Only CEO and Patient Manager may delete an unsigned draft framework contract
/// (`Capability::ContractsTerminate`, matching contract lifecycle ownership).
fn can_delete_framework_contract(role: Role) -> bool {
    role.can(Capability::ContractsTerminate)
}

/// Pure eligibility check for `DELETE /framework-contracts/{contract_id}`
/// (T6-05): returns `Some((code, message))` when deletion must be refused.
fn framework_contract_delete_blocker(
    status: &str,
    has_signed_at: bool,
    has_orders: bool,
    has_settlements: bool,
    has_blocking_document: bool,
) -> Option<(&'static str, &'static str)> {
    if status != "draft" || has_signed_at {
        return Some((
            "framework_contract_delete_status_blocked",
            "Only unsigned draft framework contracts can be deleted",
        ));
    }
    if has_orders {
        return Some((
            "framework_contract_has_linked_orders",
            "A framework contract linked to orders cannot be deleted",
        ));
    }
    if has_settlements {
        return Some((
            "framework_contract_has_linked_orders",
            "A framework contract linked to termination settlements cannot be deleted",
        ));
    }
    if has_blocking_document {
        return Some((
            "framework_contract_has_signed_document",
            "A framework contract with a signed or pending signature document cannot be deleted",
        ));
    }
    None
}

/// A signature is never dated ahead; five minutes cover a client clock that
/// runs ahead (QA T6-04).
pub(crate) fn future_signed_at_refusal(
    signed_at: DateTime<Utc>,
) -> Option<axum::response::Response> {
    (signed_at > Utc::now() + chrono::Duration::minutes(5)).then(|| {
        coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "signed_at_in_future",
            "The signature date cannot be in the future",
        )
    })
}

/// A refusal with a machine code the UI translates (no English server text
/// in the RU/DE UI, QA 2026-10-11).
pub(crate) fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message
        })),
    )
        .into_response()
}

async fn audit_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    action: &str,
    entity_type: &str,
    entity_id: Option<Uuid>,
    new_value: Option<serde_json::Value>,
) -> Result<(), sqlx::Error> {
    let context = match new_value {
        Some(value) => serde_json::json!({ "new_value": value }),
        None => serde_json::json!({}),
    };
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            action.to_string(),
            Some(user_id),
            entity_type.to_string(),
            entity_id,
            context,
        ),
    )
    .await
}

fn can_read_contracts(role: Role) -> bool {
    role.can(Capability::ContractsView)
}

fn can_manage_contracts(role: Role) -> bool {
    role.can(Capability::ContractsEdit)
}

/// The concierge reads GMED's own agency services without any price (owner
/// decision 4 of 2026-11-12): the list, never the amounts, VAT, price versions,
/// validity of a price or usage. Writes stay refused.
pub(crate) fn reads_agency_catalog_without_prices(role: Role) -> bool {
    role == Role::Concierge
}

/// The fields of an agency service the concierge may read: a whitelist, so a
/// price field added to the full answer later never leaks into this one.
const PRICELESS_AGENCY_SERVICE_FIELDS: &[&str] = &[
    "id",
    "service_key",
    "service_name",
    "description",
    "description_items",
    "name_ru",
    "description_ru",
    "unit_label",
    "sort_order",
    "is_active",
];

pub(crate) fn priceless_agency_service(item: &Value) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(fields) = item.as_object() {
        for key in PRICELESS_AGENCY_SERVICE_FIELDS {
            if let Some(value) = fields.get(*key) {
                out.insert((*key).to_string(), value.clone());
            }
        }
    }
    Value::Object(out)
}

async fn list_agency_services(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(mut query): Query<ListAgencyServicesQuery>,
) -> axum::response::Response {
    let priceless = !can_read_contracts(auth.role);
    if priceless && !reads_agency_catalog_without_prices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if priceless {
        // A retired service is no choice for the concierge.
        query.active_only = Some(true);
    }

    match sqlx::query(
        r#"SELECT catalog.id, catalog.service_key, catalog.service_name, catalog.description, catalog.description_items,
                  catalog.name_ru, catalog.description_ru,
                  catalog.unit_label, catalog.sort_order,
                  COALESCE(current_price.unit_price, catalog.unit_price) AS unit_price,
                  COALESCE(current_price.currency, catalog.currency) AS currency,
                  COALESCE(current_price.vat_rate, catalog.vat_rate) AS vat_rate,
                  catalog.is_active, catalog.due_in_full_on_termination,
                  COALESCE(current_price.valid_from, catalog.valid_from) AS valid_from,
                  CASE
                      WHEN current_price.id IS NOT NULL THEN current_price.valid_to
                      ELSE catalog.valid_to
                  END AS valid_to,
                  catalog.created_at, catalog.updated_at,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object(
                              'id', price.id,
                              'name', price.name,
                              'unit_price', price.unit_price::TEXT,
                              'currency', price.currency,
                              'vat_rate', price.vat_rate::TEXT,
                              'valid_from', price.valid_from,
                              'valid_to', price.valid_to,
                              'created_at', price.created_at
                          ) ORDER BY price.valid_from DESC, price.created_at DESC
                      )
                      FROM agency_service_price_versions price
                      WHERE price.agency_service_id = catalog.id
                  ), '[]'::jsonb) AS price_versions,
                  (
                      (SELECT COUNT(*) FROM order_leistungen line WHERE line.agency_service_id = catalog.id)
                    + (SELECT COUNT(*) FROM service_package_items item WHERE item.agency_service_id = catalog.id)
                    + (SELECT COUNT(*) FROM order_service_groups service_group WHERE service_group.agency_service_id = catalog.id)
                  )::BIGINT AS usage_count
           FROM agency_service_catalog catalog
           LEFT JOIN LATERAL (
               SELECT version.id, version.unit_price, version.currency, version.vat_rate,
                      version.valid_from, version.valid_to
               FROM agency_service_price_versions version
               WHERE version.agency_service_id = catalog.id
                 AND version.valid_from <= CURRENT_DATE
                 AND (version.valid_to IS NULL OR version.valid_to >= CURRENT_DATE)
               ORDER BY version.valid_from DESC, version.created_at DESC
               LIMIT 1
           ) current_price ON true
           WHERE (
                    $1::TEXT IS NULL
                    OR catalog.service_key ILIKE $1
                    OR catalog.service_name ILIKE $1
                    OR COALESCE(catalog.description, '') ILIKE $1
                 )
             AND ($2::BOOL IS NULL OR catalog.is_active = $2)
           ORDER BY catalog.sort_order ASC, catalog.service_name ASC, catalog.id ASC"#,
    )
    .bind(
        query
            .search
            .as_ref()
            .map(|value| format!("%{}%", value.trim()))
            .filter(|value| value != "%%"),
    )
    .bind(query.active_only)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let items: Vec<Value> = rows
                .into_iter()
                .map(|row| {
                    json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "service_key": row.try_get::<String, _>("service_key").unwrap_or_default(),
                        "service_name": row.try_get::<String, _>("service_name").unwrap_or_default(),
                        "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                        "description_items": row.try_get::<Value, _>("description_items").unwrap_or_else(|_| json!([])),
                        // Russian UI texts of the item; the base name and description are the
                        // German document texts (QA 2026-10-11).
                        "name_ru": row.try_get::<Option<String>, _>("name_ru").unwrap_or_default(),
                        "description_ru": row.try_get::<Option<String>, _>("description_ru").unwrap_or_default(),
                        "unit_label": row.try_get::<String, _>("unit_label").unwrap_or_else(|_| "unit".to_string()),
                        "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or_default(),
                        "unit_price": row.try_get::<Decimal, _>("unit_price").unwrap_or(Decimal::ZERO),
                        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                        "vat_rate": row.try_get::<Decimal, _>("vat_rate").unwrap_or(Decimal::ZERO),
                        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                        "due_in_full_on_termination": row.try_get::<bool, _>("due_in_full_on_termination").unwrap_or(false),
                        "valid_from": row.try_get::<NaiveDate, _>("valid_from").ok().map(|value| value.to_string()),
                        "valid_to": row.try_get::<Option<NaiveDate>, _>("valid_to").unwrap_or_default().map(|value| value.to_string()),
                        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").ok().map(|value| value.to_rfc3339()),
                        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").ok().map(|value| value.to_rfc3339()),
                        "usage_count": row.try_get::<i64, _>("usage_count").unwrap_or_default(),
                        "price_versions": row.try_get::<Value, _>("price_versions").unwrap_or_else(|_| json!([])),
                    })
                })
                .map(|item| {
                    if priceless {
                        priceless_agency_service(&item)
                    } else {
                        item
                    }
                })
                .collect();
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list agency services");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list agency services",
            )
        }
    }
}

async fn create_agency_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<UpsertAgencyServiceRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let payload = match normalize_agency_service_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let service_key = match payload.service_key {
        AgencyServiceKeyUpdate::Set(key) => key,
        AgencyServiceKeyUpdate::Keep | AgencyServiceKeyUpdate::ClearToGenerated => {
            generate_agency_service_key(&payload.service_name)
        }
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, "begin agency service creation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create agency service",
            );
        }
    };

    match sqlx::query(
        r#"WITH inserted AS (
             INSERT INTO agency_service_catalog (
                service_key, service_name, description, unit_label, unit_price,
                currency, vat_rate, is_active, valid_from, valid_to, created_by, updated_by, description_items,
                due_in_full_on_termination, name_ru, description_ru
             ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11, $11, $12,
                COALESCE($13, false), $14, $15
             )
             RETURNING id, created_at, updated_at
           )
           INSERT INTO agency_service_price_versions (
               agency_service_id, name, unit_price, currency, vat_rate,
               valid_from, valid_to, created_by
           )
           SELECT id, $2, $5, $6, $7, $9, $10, $11
           FROM inserted
           RETURNING agency_service_id AS id, created_at, created_at AS updated_at"#,
    )
    .bind(service_key)
    .bind(payload.service_name)
    .bind(payload.description)
    .bind(payload.unit_label)
    .bind(payload.unit_price)
    .bind(payload.currency)
    .bind(payload.vat_rate)
    .bind(payload.is_active)
    .bind(payload.valid_from)
    .bind(payload.valid_to)
    .bind(auth.user_id)
    .bind(payload.description_items)
    .bind(payload.due_in_full_on_termination)
    .bind(payload.name_ru.flatten())
    .bind(payload.description_ru.flatten())
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => {
            let service_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            if let Err(error) = audit_in_tx(
                &mut tx,
                auth.user_id,
                "create_agency_service",
                "agency_service_catalog",
                Some(service_id),
                Some(json!({ "service_id": service_id })),
            )
            .await
            {
                tracing::error!(%error, %service_id, "audit agency service creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create agency service",
                );
            }
            if let Err(error) = tx.commit().await {
                tracing::error!(%error, %service_id, "commit agency service creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create agency service",
                );
            }
            (
                StatusCode::CREATED,
                Json(json!({
                    "id": service_id,
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").ok().map(|value| value.to_rfc3339()),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").ok().map(|value| value.to_rfc3339()),
                })),
            )
                .into_response()
        }
        Err(e)
            if e.to_string()
                .contains("agency_service_catalog_service_key_key") =>
        {
            coded_err(StatusCode::CONFLICT, "agency_service_key_taken", "Agency service key already exists")
        }
        Err(e) => {
            tracing::error!(error = %e, "create agency service");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create agency service",
            )
        }
    }
}

async fn update_agency_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<UpsertAgencyServiceRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let payload = match normalize_agency_service_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %service_id, "begin agency service update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update agency service",
            );
        }
    };

    match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM agency_service_catalog WHERE id = $1 FOR UPDATE",
    )
    .bind(service_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Agency service not found"),
        Err(error) => {
            tracing::error!(%error, %service_id, "lock agency service for update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update agency service",
            );
        }
    }

    // GoBD: a price version already referenced by an order line, service group,
    // or package keeps its amount, VAT, and currency.
    let existing_version = match sqlx::query_as::<_, (Decimal, Decimal, String, bool)>(
        r#"SELECT price.unit_price, price.vat_rate, price.currency,
                  (EXISTS (SELECT 1 FROM order_leistungen WHERE agency_service_price_version_id = price.id)
                   OR EXISTS (SELECT 1 FROM order_service_groups WHERE agency_service_price_version_id = price.id)
                   OR EXISTS (SELECT 1 FROM service_package_items WHERE agency_service_price_version_id = price.id)
                   OR EXISTS (SELECT 1 FROM service_package_consumptions WHERE agency_service_price_version_id = price.id)) AS used
           FROM agency_service_price_versions price
           WHERE price.agency_service_id = $1 AND price.valid_from = $2
           FOR UPDATE OF price"#,
    )
    .bind(service_id)
    .bind(payload.valid_from)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %service_id, "check agency price version usage before catalog update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update agency service",
            );
        }
    };
    if let Some((current_price, current_vat, current_currency, is_used)) = existing_version
        && is_used
        && (current_price.round_cents() != payload.unit_price
            || current_vat.round_commercial(2) != payload.vat_rate
            || !current_currency.eq_ignore_ascii_case(&payload.currency))
    {
        return coded_err(
            StatusCode::CONFLICT,
            "price_version_used_locked",
            "This price version is already used; create a new price version instead",
        );
    }

    let next_service_key = match payload.service_key {
        AgencyServiceKeyUpdate::Keep => None,
        AgencyServiceKeyUpdate::ClearToGenerated => {
            Some(generate_agency_service_key(&payload.service_name))
        }
        AgencyServiceKeyUpdate::Set(key) => Some(key),
    };

    let updated = match sqlx::query(
        r#"WITH updated AS (
             UPDATE agency_service_catalog
           SET service_key = COALESCE($2, service_key),
               service_name = $3,
               description = $4,
               description_items = COALESCE($13, description_items),
               unit_label = $5,
               unit_price = $6,
               currency = $7,
               vat_rate = $8,
               is_active = $9,
               valid_from = $10,
               valid_to = $11,
               updated_by = $12,
               due_in_full_on_termination = COALESCE($14, due_in_full_on_termination),
               name_ru = CASE WHEN $15 THEN $16 ELSE name_ru END,
               description_ru = CASE WHEN $17 THEN $18 ELSE description_ru END,
               updated_at = now()
             WHERE id = $1
             RETURNING id
           )
           INSERT INTO agency_service_price_versions (
               agency_service_id, name, unit_price, currency, vat_rate,
               valid_from, valid_to, created_by
           )
           SELECT id, $3, $6, $7, $8, $10, $11, $12
           FROM updated
           ON CONFLICT (agency_service_id, valid_from) DO UPDATE
           SET unit_price = EXCLUDED.unit_price,
               currency = EXCLUDED.currency,
               vat_rate = EXCLUDED.vat_rate,
               valid_to = EXCLUDED.valid_to,
               created_by = EXCLUDED.created_by,
               created_at = now()
           RETURNING agency_service_id"#,
    )
    .bind(service_id)
    .bind(next_service_key)
    .bind(payload.service_name)
    .bind(payload.description)
    .bind(payload.unit_label)
    .bind(payload.unit_price)
    .bind(payload.currency)
    .bind(payload.vat_rate)
    .bind(payload.is_active)
    .bind(payload.valid_from)
    .bind(payload.valid_to)
    .bind(auth.user_id)
    .bind(payload.description_items)
    .bind(payload.due_in_full_on_termination)
    .bind(payload.name_ru.is_some())
    .bind(payload.name_ru.flatten())
    .bind(payload.description_ru.is_some())
    .bind(payload.description_ru.flatten())
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value.is_some(),
        Err(e)
            if e.to_string()
                .contains("agency_service_catalog_service_key_key") =>
        {
            return coded_err(
                StatusCode::CONFLICT,
                "agency_service_key_taken",
                "Agency service key already exists",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, "update agency service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update agency service",
            );
        }
    };
    if !updated {
        return err(StatusCode::NOT_FOUND, "Agency service not found");
    }

    if let Err(error) = sqlx::query(
        r#"WITH ordered AS (
               SELECT id, LEAD(valid_from) OVER (ORDER BY valid_from, created_at, id) AS next_from
               FROM agency_service_price_versions
               WHERE agency_service_id = $1
           )
           UPDATE agency_service_price_versions price
           SET valid_to = CASE
               WHEN ordered.next_from IS NOT NULL THEN ordered.next_from - 1
               ELSE price.valid_to
           END
           FROM ordered
           WHERE price.id = ordered.id"#,
    )
    .bind(service_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %service_id, "normalize agency service prices after service update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update agency service",
        );
    }

    if let Err(error) = sqlx::query(
        r#"WITH selected AS (
               SELECT unit_price, currency, vat_rate, valid_from, valid_to
               FROM agency_service_price_versions
               WHERE agency_service_id = $1
               ORDER BY
                   (valid_from <= CURRENT_DATE AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)) DESC,
                   valid_from DESC,
                   created_at DESC
               LIMIT 1
           )
           UPDATE agency_service_catalog catalog
           SET unit_price = selected.unit_price,
               currency = selected.currency,
               vat_rate = selected.vat_rate,
               valid_from = selected.valid_from,
               valid_to = selected.valid_to,
               updated_by = $2,
               updated_at = now()
           FROM selected
           WHERE catalog.id = $1"#,
    )
    .bind(service_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %service_id, "sync agency service price after service update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update agency service",
        );
    }

    if let Err(error) = audit_in_tx(
        &mut tx,
        auth.user_id,
        "update_agency_service",
        "agency_service_catalog",
        Some(service_id),
        Some(json!({ "service_id": service_id })),
    )
    .await
    {
        tracing::error!(%error, %service_id, "audit agency service update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update agency service",
        );
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %service_id, "commit agency service update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update agency service",
        );
    }

    Json(json!({ "ok": true })).into_response()
}

async fn save_agency_service_price_version(
    state: &AppState,
    auth: &AuthUser,
    service_id: Uuid,
    price_version_id: Option<Uuid>,
    body: CreateAgencyServicePriceVersionRequest,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let payload = match normalize_agency_service_price_version(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %service_id, "begin agency service price version save");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save price version",
            );
        }
    };
    let service_exists = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM agency_service_catalog WHERE id = $1 FOR UPDATE",
    )
    .bind(service_id)
    .fetch_optional(&mut *tx)
    .await;
    match service_exists {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Agency service not found"),
        Err(error) => {
            tracing::error!(%error, %service_id, "lock agency service for price version save");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save price version",
            );
        }
    }

    let saved_id = if let Some(price_version_id) = price_version_id {
        // GoBD (QA C-03, 2026-11-12): a price an order line, service group or
        // package was billed at keeps its amount, VAT and currency; a new
        // price is a new version. Name and dates of the version stay editable.
        let used = match sqlx::query_as::<_, (Decimal, Decimal, String, bool)>(
            r#"SELECT price.unit_price, price.vat_rate, price.currency,
                      (EXISTS (SELECT 1 FROM order_leistungen WHERE agency_service_price_version_id = price.id)
                       OR EXISTS (SELECT 1 FROM order_service_groups WHERE agency_service_price_version_id = price.id)
                       OR EXISTS (SELECT 1 FROM service_package_items WHERE agency_service_price_version_id = price.id)
                       OR EXISTS (SELECT 1 FROM service_package_consumptions WHERE agency_service_price_version_id = price.id)) AS used
               FROM agency_service_price_versions price
               WHERE price.id = $1 AND price.agency_service_id = $2
               FOR UPDATE OF price"#,
        )
        .bind(price_version_id)
        .bind(service_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Price version not found"),
            Err(error) => {
                tracing::error!(%error, %service_id, %price_version_id, "check agency price version usage before update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save price version",
                );
            }
        };
        let (current_price, current_vat, current_currency, is_used) = used;
        if is_used
            && (current_price.round_cents() != payload.unit_price
                || current_vat.round_commercial(2) != payload.vat_rate
                || !current_currency.eq_ignore_ascii_case(&payload.currency))
        {
            return coded_err(
                StatusCode::CONFLICT,
                "price_version_used_locked",
                "This price version is already used; create a new price version instead",
            );
        }
        match sqlx::query_scalar::<_, Uuid>(
            r#"UPDATE agency_service_price_versions
               SET name = $3,
                   unit_price = $4,
                   currency = $5,
                   vat_rate = $6,
                   valid_from = $7,
                   valid_to = $8,
                   created_by = $9,
                   created_at = now()
               WHERE id = $1 AND agency_service_id = $2
               RETURNING id"#,
        )
        .bind(price_version_id)
        .bind(service_id)
        .bind(&payload.name)
        .bind(payload.unit_price)
        .bind(&payload.currency)
        .bind(payload.vat_rate)
        .bind(payload.valid_from)
        .bind(payload.valid_to)
        .bind(auth.user_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(id)) => id,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Price version not found"),
            Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "price_version_date_taken",
                    "A price already starts on this date",
                );
            }
            Err(error) => {
                tracing::error!(%error, %service_id, %price_version_id, "update agency service price version");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save price version",
                );
            }
        }
    } else {
        match sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO agency_service_price_versions (
                   agency_service_id, name, unit_price, currency, vat_rate,
                   valid_from, valid_to, created_by
               ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
               RETURNING id"#,
        )
        .bind(service_id)
        .bind(&payload.name)
        .bind(payload.unit_price)
        .bind(&payload.currency)
        .bind(payload.vat_rate)
        .bind(payload.valid_from)
        .bind(payload.valid_to)
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(id) => id,
            Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "price_version_date_taken",
                    "A price already starts on this date",
                );
            }
            Err(error) => {
                tracing::error!(%error, %service_id, "create agency service price version");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save price version",
                );
            }
        }
    };

    if let Err(error) = sqlx::query(
        r#"WITH ordered AS (
               SELECT id, LEAD(valid_from) OVER (ORDER BY valid_from, created_at, id) AS next_from
               FROM agency_service_price_versions
               WHERE agency_service_id = $1
           )
           UPDATE agency_service_price_versions price
           SET valid_to = CASE
               WHEN ordered.next_from IS NOT NULL THEN ordered.next_from - 1
               WHEN price.id = $2 THEN $3
               ELSE price.valid_to
           END
           FROM ordered
           WHERE price.id = ordered.id"#,
    )
    .bind(service_id)
    .bind(saved_id)
    .bind(payload.valid_to)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %service_id, %saved_id, "normalize agency service price periods");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save price version",
        );
    }

    if let Err(error) = sqlx::query(
        r#"WITH selected AS (
               SELECT unit_price, currency, vat_rate, valid_from, valid_to
               FROM agency_service_price_versions
               WHERE agency_service_id = $1
               ORDER BY
                   (valid_from <= CURRENT_DATE AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)) DESC,
                   valid_from DESC,
                   created_at DESC
               LIMIT 1
           )
           UPDATE agency_service_catalog catalog
           SET unit_price = selected.unit_price,
               currency = selected.currency,
               vat_rate = selected.vat_rate,
               valid_from = selected.valid_from,
               valid_to = selected.valid_to,
               updated_by = $2,
               updated_at = now()
           FROM selected
           WHERE catalog.id = $1"#,
    )
    .bind(service_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %service_id, "sync agency service current price");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to save price version");
    }
    let action = if price_version_id.is_some() {
        "update_agency_service_price_version"
    } else {
        "create_agency_service_price_version"
    };
    if let Err(error) = audit_in_tx(
        &mut tx,
        auth.user_id,
        action,
        "agency_service_price_versions",
        Some(saved_id),
        Some(json!({ "service_id": service_id, "price_version_id": saved_id })),
    )
    .await
    {
        tracing::error!(%error, %service_id, "audit agency service price version save");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save price version",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %service_id, "commit agency service price version save");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save price version",
        );
    }
    Json(json!({ "id": saved_id, "ok": true })).into_response()
}

async fn create_agency_service_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<CreateAgencyServicePriceVersionRequest>,
) -> axum::response::Response {
    save_agency_service_price_version(&state, &auth, service_id, None, body).await
}

async fn update_agency_service_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, price_version_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreateAgencyServicePriceVersionRequest>,
) -> axum::response::Response {
    save_agency_service_price_version(&state, &auth, service_id, Some(price_version_id), body).await
}

async fn delete_agency_service_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, price_version_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %service_id, "begin agency service price version delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    };
    match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM agency_service_catalog WHERE id = $1 FOR UPDATE",
    )
    .bind(service_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Agency service not found"),
        Err(error) => {
            tracing::error!(%error, %service_id, "lock agency service for price version delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    }
    let count = match sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM agency_service_price_versions WHERE agency_service_id = $1",
    )
    .bind(service_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(count) => count,
        Err(error) => {
            tracing::error!(%error, %service_id, "count agency service price versions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    };
    if count <= 1 {
        return coded_err(
            StatusCode::CONFLICT,
            "price_version_last",
            "The only price version cannot be deleted",
        );
    }
    // GoBD: a price an order line, service group, package item or package
    // consumption was billed at stays in the history.
    match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (SELECT 1 FROM order_leistungen WHERE agency_service_price_version_id = $1)
               OR EXISTS (SELECT 1 FROM order_service_groups WHERE agency_service_price_version_id = $1)
               OR EXISTS (SELECT 1 FROM service_package_items WHERE agency_service_price_version_id = $1)
               OR EXISTS (SELECT 1 FROM service_package_consumptions WHERE agency_service_price_version_id = $1)"#,
    )
    .bind(price_version_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(false) => {}
        Ok(true) => {
            return coded_err(
                StatusCode::CONFLICT,
                "price_version_used",
                "This price version is already used and stays in the price history",
            );
        }
        Err(error) => {
            tracing::error!(%error, %service_id, %price_version_id, "check agency price version usage");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    }
    let deleted = match sqlx::query(
        "DELETE FROM agency_service_price_versions WHERE id = $1 AND agency_service_id = $2",
    )
    .bind(price_version_id)
    .bind(service_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected() > 0,
        Err(error) => {
            tracing::error!(%error, %service_id, %price_version_id, "delete agency service price version");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    };
    if !deleted {
        return err(StatusCode::NOT_FOUND, "Price version not found");
    }
    if let Err(error) = sqlx::query(
        r#"WITH ordered AS (
               SELECT id, LEAD(valid_from) OVER (ORDER BY valid_from, created_at, id) AS next_from
               FROM agency_service_price_versions
               WHERE agency_service_id = $1
           )
           UPDATE agency_service_price_versions price
           SET valid_to = CASE WHEN ordered.next_from IS NULL THEN NULL ELSE ordered.next_from - 1 END
           FROM ordered
           WHERE price.id = ordered.id"#,
    )
    .bind(service_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %service_id, "normalize agency service price periods after delete");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete price version");
    }
    if let Err(error) = sqlx::query(
        r#"WITH selected AS (
               SELECT unit_price, currency, vat_rate, valid_from, valid_to
               FROM agency_service_price_versions
               WHERE agency_service_id = $1
               ORDER BY
                   (valid_from <= CURRENT_DATE AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)) DESC,
                   valid_from DESC,
                   created_at DESC
               LIMIT 1
           )
           UPDATE agency_service_catalog catalog
           SET unit_price = selected.unit_price,
               currency = selected.currency,
               vat_rate = selected.vat_rate,
               valid_from = selected.valid_from,
               valid_to = selected.valid_to,
               updated_by = $2,
               updated_at = now()
           FROM selected
           WHERE catalog.id = $1"#,
    )
    .bind(service_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %service_id, "sync agency service current price after delete");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete price version");
    }
    if let Err(error) = audit_in_tx(
        &mut tx,
        auth.user_id,
        "delete_agency_service_price_version",
        "agency_service_price_versions",
        Some(price_version_id),
        Some(json!({ "service_id": service_id, "price_version_id": price_version_id })),
    )
    .await
    {
        tracing::error!(%error, %service_id, "audit agency service price version delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete price version",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %service_id, "commit agency service price version delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete price version",
        );
    }
    Json(json!({ "ok": true })).into_response()
}

/// Staff order the catalog by hand (owner 2026-11-18). The listed services
/// take the positions they hold now, in the given order: the full list reorders
/// the whole catalog, and a service created meanwhile keeps its place at the end.
async fn reorder_agency_services(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<ReorderAgencyServicesRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let service_ids = body.service_ids;
    if service_ids.is_empty() || service_ids.len() > MAX_REORDERED_AGENCY_SERVICES {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "service_ids must name between 1 and 2000 services",
        );
    }
    let unique: std::collections::HashSet<Uuid> = service_ids.iter().copied().collect();
    if unique.len() != service_ids.len() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "service_ids must not repeat a service",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, "begin agency service reorder");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reorder agency services",
            );
        }
    };

    let found = match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM agency_service_catalog WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&service_ids)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows.len(),
        Err(error) => {
            tracing::error!(%error, "lock agency services for reorder");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reorder agency services",
            );
        }
    };
    if found != service_ids.len() {
        return err(StatusCode::NOT_FOUND, "Agency service not found");
    }

    let changed = match sqlx::query(
        r#"WITH wanted AS (
               SELECT wanted.id, wanted.position
               FROM UNNEST($1::UUID[]) WITH ORDINALITY AS wanted(id, position)
           ),
           slots AS (
               SELECT catalog.sort_order,
                      ROW_NUMBER() OVER (
                          ORDER BY catalog.sort_order, catalog.service_name, catalog.id
                      ) AS position
               FROM agency_service_catalog catalog
               WHERE catalog.id = ANY($1)
           )
           UPDATE agency_service_catalog catalog
           SET sort_order = slots.sort_order
           FROM wanted
           JOIN slots ON slots.position = wanted.position
           WHERE catalog.id = wanted.id
             AND catalog.sort_order IS DISTINCT FROM slots.sort_order"#,
    )
    .bind(&service_ids)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(%error, "reorder agency services");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reorder agency services",
            );
        }
    };

    if changed > 0
        && let Err(error) = audit_in_tx(
            &mut tx,
            auth.user_id,
            "reorder_agency_services",
            "agency_service_catalog",
            None,
            Some(json!({ "service_ids": service_ids, "changed": changed })),
        )
        .await
    {
        tracing::error!(%error, "audit agency service reorder");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reorder agency services",
        );
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(%error, "commit agency service reorder");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reorder agency services",
        );
    }

    Json(json!({ "ok": true, "changed": changed })).into_response()
}

async fn delete_agency_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %service_id, "begin agency service removal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to remove agency service",
            );
        }
    };

    let exists = match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM agency_service_catalog WHERE id = $1 FOR UPDATE",
    )
    .bind(service_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value.is_some(),
        Err(error) => {
            tracing::error!(%error, %service_id, "lock agency service for removal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to remove agency service",
            );
        }
    };
    if !exists {
        return err(StatusCode::NOT_FOUND, "Agency service not found");
    }

    let usage_count = match sqlx::query_scalar::<_, i64>(
        r#"SELECT (
                (SELECT COUNT(*) FROM order_leistungen WHERE agency_service_id = $1)
              + (SELECT COUNT(*) FROM service_package_items WHERE agency_service_id = $1)
              + (SELECT COUNT(*) FROM order_service_groups WHERE agency_service_id = $1)
           )::BIGINT"#,
    )
    .bind(service_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %service_id, "count agency service usage");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to remove agency service",
            );
        }
    };

    let action = if usage_count > 0 {
        match sqlx::query(
            r#"UPDATE agency_service_catalog
               SET is_active = false,
                   valid_to = CASE
                       WHEN valid_to IS NULL OR valid_to > CURRENT_DATE THEN CURRENT_DATE
                       ELSE valid_to
                   END,
                   updated_by = $2,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(service_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        {
            Ok(_) => "archived",
            Err(error) => {
                tracing::error!(%error, %service_id, "archive used agency service");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to archive agency service",
                );
            }
        }
    } else {
        match sqlx::query("DELETE FROM agency_service_catalog WHERE id = $1")
            .bind(service_id)
            .execute(&mut *tx)
            .await
        {
            Ok(_) => "deleted",
            Err(error) => {
                tracing::error!(%error, %service_id, "delete unused agency service");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete agency service",
                );
            }
        }
    };

    if let Err(error) = audit_in_tx(
        &mut tx,
        auth.user_id,
        if action == "archived" {
            "archive_agency_service"
        } else {
            "delete_agency_service"
        },
        "agency_service_catalog",
        Some(service_id),
        Some(json!({
            "service_id": service_id,
            "action": action,
            "usage_count": usage_count,
        })),
    )
    .await
    {
        tracing::error!(%error, %service_id, "audit agency service removal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to remove agency service",
        );
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %service_id, "commit agency service removal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to remove agency service",
        );
    }

    Json(json!({
        "ok": true,
        "action": action,
        "usage_count": usage_count,
    }))
    .into_response()
}

async fn can_access_patient(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    super::patients::has_patient_access(state, auth, patient_id).await
}

async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    match can_access_patient(state, auth, patient_id).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

async fn ensure_lead_access(
    state: &AppState,
    auth: &AuthUser,
    lead_id: Uuid,
    write: bool,
) -> Result<(), axum::response::Response> {
    let required = if write {
        Capability::LeadsEdit
    } else {
        Capability::LeadsView
    };
    if !auth.can(required) {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    let converted_patient_id = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT converted_patient_id FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, lead_id = %lead_id, "validate lead access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate lead access",
        )
    })?;

    match converted_patient_id {
        None => Err(err(StatusCode::NOT_FOUND, "Lead not found")),
        Some(Some(_)) => Err(err(
            StatusCode::CONFLICT,
            "Converted lead must use its patient context",
        )),
        Some(None) => Ok(()),
    }
}

async fn ensure_subject_access(
    state: &AppState,
    auth: &AuthUser,
    subject: access::RecordSubject,
) -> Result<(), axum::response::Response> {
    match subject {
        access::RecordSubject::Patient(patient_id) => {
            ensure_patient_access(state, auth, patient_id).await
        }
        access::RecordSubject::Lead(lead_id) => {
            ensure_lead_access(state, auth, lead_id, false).await
        }
    }
}

async fn ensure_subject_write_access(
    state: &AppState,
    auth: &AuthUser,
    subject: access::RecordSubject,
) -> Result<(), axum::response::Response> {
    match subject {
        access::RecordSubject::Patient(patient_id) => {
            ensure_patient_access(state, auth, patient_id).await?;
            super::patients::ensure_patient_processing_not_restricted(state, patient_id).await
        }
        access::RecordSubject::Lead(lead_id) => {
            ensure_lead_access(state, auth, lead_id, true).await
        }
    }
}

async fn load_contract_subject(
    state: &AppState,
    contract_id: Uuid,
) -> Result<Option<access::RecordSubject>, axum::response::Response> {
    let row = sqlx::query("SELECT patient_id, lead_id FROM framework_contracts WHERE id = $1")
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, contract_id = %contract_id, "load contract patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate framework contract",
            )
        })?;

    let Some(row) = row else {
        return Ok(None);
    };
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = row
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default();
    access::RecordSubject::from_ids(patient_id, lead_id)
        .map(Some)
        .map_err(|error| {
            tracing::error!(?error, contract_id = %contract_id, "invalid framework contract subject");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Framework contract has invalid subject",
            )
        })
}

async fn load_contract_detail(
    state: &AppState,
    contract_id: Uuid,
    auth: &AuthUser,
) -> Result<Option<Value>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT fc.id, fc.patient_id, fc.lead_id, fc.contract_number, fc.status, fc.signed_at,
                  fc.valid_from, fc.valid_to, fc.conditions, fc.client_reference,
                  fc.created_at, fc.updated_at,
                  fc.terminated_at, fc.termination_reason,
                  terminator.name AS terminated_by_name,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS patient_pid
           FROM framework_contracts fc
           LEFT JOIN patients p ON p.id = fc.patient_id
           LEFT JOIN leads l ON l.id = fc.lead_id
           LEFT JOIN users terminator ON terminator.id = fc.terminated_by
           WHERE fc.id = $1"#,
    )
    .bind(contract_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, contract_id = %contract_id, "load contract detail");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load framework contract",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let subject = access::RecordSubject::from_ids(
        row.try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        row.try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default(),
    )
    .map_err(|error| {
        tracing::error!(?error, contract_id = %contract_id, "invalid framework contract subject");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Framework contract has invalid subject",
        )
    })?;
    ensure_subject_access(state, auth, subject).await?;

    Ok(Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "patient_id": subject.patient_id(),
        "lead_id": subject.lead_id(),
        "patient_name": format!(
            "{} {}",
            row.try_get::<String, _>("subject_first_name").unwrap_or_default(),
            row.try_get::<String, _>("subject_last_name").unwrap_or_default()
        ).trim().to_string(),
        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
        "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "signed_at": row.try_get::<Option<DateTime<Utc>>, _>("signed_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "valid_from": row.try_get::<Option<NaiveDate>, _>("valid_from").unwrap_or_default().map(|v| v.to_string()),
        "valid_to": row.try_get::<Option<NaiveDate>, _>("valid_to").unwrap_or_default().map(|v| v.to_string()),
        "conditions": row.try_get::<Option<Value>, _>("conditions").unwrap_or_default(),
        "client_reference": row.try_get::<Option<String>, _>("client_reference").unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "terminated_at": row.try_get::<Option<DateTime<Utc>>, _>("terminated_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "termination_reason": row.try_get::<Option<String>, _>("termination_reason").unwrap_or_default(),
        "terminated_by_name": row.try_get::<Option<String>, _>("terminated_by_name").unwrap_or_default(),
    })))
}

async fn list_framework_contracts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListFrameworkContractsQuery>,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if let Some(ref status) = query.status
        && !is_valid_contract_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());

    match sqlx::query(
        r#"SELECT fc.id, fc.patient_id, fc.lead_id, fc.contract_number, fc.status, fc.signed_at,
                  fc.valid_from, fc.valid_to, fc.conditions, fc.client_reference,
                  fc.created_at, fc.updated_at,
                  fc.terminated_at, fc.termination_reason,
                  terminator.name AS terminated_by_name,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS patient_pid
           FROM framework_contracts fc
           LEFT JOIN patients p ON p.id = fc.patient_id
           LEFT JOIN leads l ON l.id = fc.lead_id
           LEFT JOIN users terminator ON terminator.id = fc.terminated_by
           WHERE ($1::text = '%%'
                    OR de_normalize(concat_ws(' ',
                         fc.contract_number,
                         p.first_name, p.last_name, p.patient_id,
                         p.email, p.phone_primary, p.phone_secondary,
                         p.insurance_number, p.insurance_provider,
                         l.first_name, l.last_name, l.email, l.phone
                       )) LIKE de_normalize($1)
                    OR (length(regexp_replace($1, '\D', '', 'g')) >= 3
                        AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary, l.phone)) LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%'))
             AND ($2::uuid IS NULL OR fc.patient_id = $2)
             AND ($3::uuid IS NULL OR fc.lead_id = $3)
             AND ($4::text IS NULL OR fc.status = $4)
           ORDER BY fc.created_at DESC
           LIMIT 200"#,
    )
    .bind(search_pattern)
    .bind(query.patient_id)
    .bind(query.lead_id)
    .bind(query.status)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let subject = match access::RecordSubject::from_ids(
                    row.try_get::<Option<Uuid>, _>("patient_id")
                        .unwrap_or_default(),
                    row.try_get::<Option<Uuid>, _>("lead_id")
                        .unwrap_or_default(),
                ) {
                    Ok(subject) => subject,
                    Err(error) => {
                        tracing::error!(?error, "invalid framework contract subject in list");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Framework contract has invalid subject",
                        );
                    }
                };
                match subject {
                    access::RecordSubject::Patient(patient_id) => {
                        match can_access_patient(&state, &auth, patient_id).await {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(resp) => return resp,
                        }
                    }
                    access::RecordSubject::Lead(_) => {
                        if !auth.can(Capability::LeadsView) {
                            continue;
                        }
                    }
                }

                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "patient_id": subject.patient_id(),
                    "lead_id": subject.lead_id(),
                    "patient_name": format!(
                        "{} {}",
                        row.try_get::<String, _>("subject_first_name").unwrap_or_default(),
                        row.try_get::<String, _>("subject_last_name").unwrap_or_default()
                    ).trim().to_string(),
                    "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                    "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "signed_at": row.try_get::<Option<DateTime<Utc>>, _>("signed_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "valid_from": row.try_get::<Option<NaiveDate>, _>("valid_from").unwrap_or_default().map(|v| v.to_string()),
                    "valid_to": row.try_get::<Option<NaiveDate>, _>("valid_to").unwrap_or_default().map(|v| v.to_string()),
                    "conditions": row.try_get::<Option<Value>, _>("conditions").unwrap_or_default(),
                    "client_reference": row.try_get::<Option<String>, _>("client_reference").unwrap_or_default(),
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "terminated_at": row.try_get::<Option<DateTime<Utc>>, _>("terminated_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "termination_reason": row.try_get::<Option<String>, _>("termination_reason").unwrap_or_default(),
                    "terminated_by_name": row.try_get::<Option<String>, _>("terminated_by_name").unwrap_or_default(),
                }));
            }
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list framework contracts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list framework contracts",
            )
        }
    }
}

async fn create_framework_contract(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateFrameworkContractRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let patient_id =
        match parse_optional_subject_uuid(body.patient_id.as_deref(), "Invalid patient") {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
    let lead_id = match parse_optional_subject_uuid(body.lead_id.as_deref(), "Invalid lead") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let subject = match access::RecordSubject::from_ids(patient_id, lead_id) {
        Ok(subject) => subject,
        Err(access::RecordSubjectError::Missing) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Patient or lead is required",
            );
        }
        Err(access::RecordSubjectError::Ambiguous) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Contract cannot belong to patient and lead at the same time",
            );
        }
    };

    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject).await {
        return resp;
    }

    let status = body.status.unwrap_or_else(|| "draft".to_string());
    if !is_valid_contract_status(&status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    if status == "terminated" {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "framework_contract_cannot_start_terminated",
            "A new framework contract cannot start terminated",
        );
    }
    // Owner decision 2026-10-11: "signed" only with proof. A new contract has
    // no signed document yet; it becomes signed through the QES or the scan of
    // its document (see `document_signatures::effects`).
    if status == "signed" {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "framework_contract_signature_evidence_required",
            "A framework contract becomes signed only through its signed document (QES or signed scan); create it as draft or sent",
        );
    }

    let signed_at = match parse_optional_datetime(body.signed_at.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Some(refused) = signed_at.and_then(future_signed_at_refusal) {
        return refused;
    }
    // The contract has no validity period. valid_from only records when it
    // takes effect (printed in the PDF) and defaults to today; an end date is
    // never stored.
    let valid_from = match parse_optional_date(body.valid_from.as_deref()) {
        Ok(value) => Some(value.unwrap_or_else(crate::app_time::today)),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let valid_to: Option<NaiveDate> = None;
    let client_reference = body
        .client_reference
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let conditions = body.conditions.unwrap_or(Value::Null);

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin framework contract transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create contract",
            );
        }
    };

    match super::lead_representatives::contract_subject_details_missing(
        &mut tx,
        subject.lead_id(),
        subject.patient_id(),
        None,
    )
    .await
    {
        Ok(missing) if !missing.is_empty() => {
            return super::lead_representatives::contract_details_incomplete(&missing);
        }
        Ok(_) => {}
        Err(error) => {
            tracing::error!(error = %error, "validate contracting representatives");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to check representatives",
            );
        }
    }

    let seq: i64 = match sqlx::query_scalar("SELECT nextval('contract_number_seq')")
        .fetch_one(&mut *tx)
        .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "contract sequence");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create contract",
            );
        }
    };

    // A lead's contract cannot be created as already signed by GMED before
    // the client and the payer (see lead_payer.rs).
    if status == "signed"
        && let Some(lead_id) = subject.lead_id()
        && let Err(response) =
            super::lead_payer::check_contract_agency_signature(&mut tx, None, Some(lead_id)).await
    {
        return response;
    }
    let contract_number = gen_contract_number(seq);
    let signed_at = if status == "signed" && signed_at.is_none() {
        Some(Utc::now())
    } else {
        signed_at
    };

    match sqlx::query(
        r#"INSERT INTO framework_contracts (
                patient_id, lead_id, contract_number, signed_at, valid_from, valid_to,
                conditions, status, created_by, client_reference
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10
           )
           ON CONFLICT DO NOTHING
           RETURNING id, created_at, updated_at"#,
    )
    .bind(subject.patient_id())
    .bind(subject.lead_id())
    .bind(contract_number.clone())
    .bind(signed_at)
    .bind(valid_from)
    .bind(valid_to)
    .bind(conditions)
    .bind(status.clone())
    .bind(auth.user_id)
    .bind(client_reference.as_deref())
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => {
            let contract_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let patient_contract_status = if let Some(patient_id) = subject.patient_id() {
                match sync_patient_contract_status_tx(&mut tx, patient_id).await {
                    Ok(status) => status,
                    Err(e) => {
                        tracing::error!(error = %e, patient_id = %patient_id, contract_id = %contract_id, "sync patient contract status after contract creation");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to create contract",
                        );
                    }
                }
            } else {
                None
            };
            if let Err(e) = audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "create_framework_contract",
                    Some(auth.user_id),
                    "framework_contract",
                    Some(contract_id),
                    serde_json::json!({
                        "contract_number": contract_number,
                        "patient_id": subject.patient_id(),
                        "lead_id": subject.lead_id(),
                        "status": status,
                        "patient_contract_status": patient_contract_status,
                    }),
                ),
            )
            .await
            {
                tracing::error!(error = %e, contract_id = %contract_id, "audit framework contract creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create contract",
                );
            }
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, contract_id = %contract_id, "commit framework contract creation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create contract",
                );
            }
            crate::realtime::publish_contract_event(
                &state,
                Some(auth.user_id),
                "framework_contract.created",
                contract_id,
                serde_json::json!({
                    "contract_number": contract_number.clone(),
                    "patient_id": subject.patient_id(),
                    "lead_id": subject.lead_id(),
                    "status": status.clone(),
                }),
            )
            .await;

            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "id": contract_id,
                    "patient_id": subject.patient_id(),
                    "lead_id": subject.lead_id(),
                    "contract_number": contract_number,
                    "status": status,
                    "signed_at": signed_at.map(|v| v.to_rfc3339()),
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                })),
            )
                .into_response()
        }
        Ok(None) => {
            let Some(client_reference) = client_reference else {
                tracing::error!(patient_id = ?subject.patient_id(), lead_id = ?subject.lead_id(), "contract insert returned no row without a client reference");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create contract",
                );
            };
            match sqlx::query(
                r#"SELECT id, contract_number, status, signed_at, created_at, updated_at
                   FROM framework_contracts
                   WHERE patient_id IS NOT DISTINCT FROM $1
                     AND lead_id IS NOT DISTINCT FROM $2
                     AND client_reference = $3"#,
            )
            .bind(subject.patient_id())
            .bind(subject.lead_id())
            .bind(&client_reference)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(Some(row)) => {
                    let contract_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
                    if let Some(patient_id) = subject.patient_id()
                        && let Err(e) = sync_patient_contract_status_tx(&mut tx, patient_id).await
                    {
                        tracing::error!(error = %e, patient_id = %patient_id, contract_id = %contract_id, "sync patient contract status on idempotent replay");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to create contract",
                        );
                    }
                    if let Err(e) = tx.commit().await {
                        tracing::error!(error = %e, contract_id = %contract_id, "commit idempotent framework contract replay");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to create contract",
                        );
                    }
                    Json(serde_json::json!({
                        "id": contract_id,
                        "patient_id": subject.patient_id(),
                        "lead_id": subject.lead_id(),
                        "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "signed_at": row.try_get::<Option<DateTime<Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "client_reference": client_reference,
                        "idempotent_replay": true,
                    }))
                    .into_response()
                }
                Ok(None) => {
                    tracing::error!(patient_id = ?subject.patient_id(), lead_id = ?subject.lead_id(), client_reference = %client_reference, "idempotent contract missing after conflict");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to create contract",
                    )
                }
                Err(e) => {
                    tracing::error!(error = %e, patient_id = ?subject.patient_id(), lead_id = ?subject.lead_id(), client_reference = %client_reference, "load idempotent contract");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to create contract",
                    )
                }
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "create framework contract");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create contract",
            )
        }
    }
}

async fn get_framework_contract(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match load_contract_detail(&state, contract_id, &auth).await {
        Ok(Some(body)) => Json(body).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => resp,
    }
}

/// `DELETE /framework-contracts/{id}` (T6-05): deletes an unsigned `draft`
/// framework contract when no order, settlement, signed contract document or
/// active electronic signature request depends on it. Only CEO and Patient
/// Manager with write access to the patient/lead may delete one; writes a
/// transaction-coupled audit row.
async fn delete_framework_contract(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_delete_framework_contract(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_subject_write_access(&state, &auth, subject).await {
        return response;
    }

    let failed = |error: sqlx::Error, step: &'static str| {
        tracing::error!(%error, %contract_id, step, "delete framework contract");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete framework contract",
        )
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin transaction"),
    };

    let contract = match sqlx::query(
        r#"SELECT patient_id, lead_id, contract_number, status, signed_at, created_by
           FROM framework_contracts
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(contract_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(error) => return failed(error, "lock contract"),
    };

    let patient_id = contract
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = contract
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default();
    let contract_number = contract
        .try_get::<String, _>("contract_number")
        .unwrap_or_default();
    let status = contract.try_get::<String, _>("status").unwrap_or_default();
    let signed_at = contract
        .try_get::<Option<DateTime<Utc>>, _>("signed_at")
        .unwrap_or_default();
    let created_by = contract
        .try_get::<Option<Uuid>, _>("created_by")
        .unwrap_or_default();

    let has_orders = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM orders WHERE contract_id = $1)",
    )
    .bind(contract_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return failed(error, "check linked orders"),
    };
    let has_settlements = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM order_termination_settlements WHERE contract_id = $1)",
    )
    .bind(contract_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return failed(error, "check linked settlements"),
    };
    let has_blocking_document =
        match framework_contract_has_blocking_document(&mut tx, contract_id).await {
            Ok(value) => value,
            Err(error) => return failed(error, "check contract documents"),
        };

    if let Some((code, message)) = framework_contract_delete_blocker(
        &status,
        signed_at.is_some(),
        has_orders,
        has_settlements,
        has_blocking_document,
    ) {
        return coded_err(StatusCode::CONFLICT, code, message);
    }

    if let Err(error) = sqlx::query("DELETE FROM framework_contracts WHERE id = $1")
        .bind(contract_id)
        .execute(&mut *tx)
        .await
    {
        if error
            .as_database_error()
            .and_then(|database| database.code())
            .is_some_and(|code| code == "23503")
        {
            return coded_err(
                StatusCode::CONFLICT,
                "framework_contract_has_linked_orders",
                "A framework contract linked to orders cannot be deleted",
            );
        }
        return failed(error, "delete row");
    }

    if let Some(pid) = patient_id
        && let Err(error) = sync_patient_contract_status_tx(&mut tx, pid).await
    {
        return failed(error, "sync patient contract status");
    }

    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "delete_framework_contract",
            Some(auth.user_id),
            "framework_contract",
            Some(contract_id),
            json!({
                "contract_number": contract_number,
                "patient_id": patient_id,
                "lead_id": lead_id,
                "status": status,
            }),
        ),
    )
    .await
    {
        return failed(error, "write audit");
    }

    if let Err(error) = tx.commit().await {
        return failed(error, "commit transaction");
    }

    crate::realtime::publish_deleted_contract_event(
        &state,
        Some(auth.user_id),
        contract_id,
        patient_id,
        created_by,
        json!({ "contract_number": contract_number }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct SetFrameworkContractPartyRequest {
    contracting_party: Option<String>,
    #[serde(default)]
    contracting_relation_ids: Vec<Uuid>,
}

/// `POST /framework-contracts/{id}/contracting-party`: the Auftraggeber of the
/// framework contract — the patient, a minor represented by the guardians
/// (§ 1629 BGB), or the guardians in their own name for the benefit of the
/// child (§ 328 BGB, default for minors). Orders without their own choice
/// follow it. `null` derives it from the patient's age.
async fn set_framework_contract_party(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    Json(body): Json<SetFrameworkContractPartyRequest>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to set contracting party";
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Some(kind) = body.contracting_party.as_deref()
        && !crate::services::contracting_party::is_valid_party_kind(kind)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid contracting party",
        );
    }
    if body.contracting_relation_ids.len() > 4 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many legal representatives",
        );
    }
    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(subject)) => subject,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject).await {
        return resp;
    }
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %contract_id, "begin contracting party transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let current = match sqlx::query(
        r#"SELECT patient_id, status, contracting_party, contracting_relation_ids
           FROM framework_contracts WHERE id = $1 FOR UPDATE"#,
    )
    .bind(contract_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(error) => {
            tracing::error!(%error, %contract_id, "lock framework contract party");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let patient_id = current
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let status = current.try_get::<String, _>("status").unwrap_or_default();
    if status == "terminated" {
        return coded_err(
            StatusCode::CONFLICT,
            "framework_contract_terminated_locked",
            "A terminated framework contract cannot be changed",
        );
    }
    if status == "signed" {
        return coded_err(
            StatusCode::CONFLICT,
            "framework_contract_signed_locked",
            "A signed framework contract cannot change its contracting party",
        );
    }
    if !body.contracting_relation_ids.is_empty() {
        let Some(patient_id) = patient_id else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Legal representatives must be relations of the patient",
            );
        };
        match sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM patient_relations WHERE patient_id = $1 AND id = ANY($2)",
        )
        .bind(patient_id)
        .bind(&body.contracting_relation_ids)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(found) if found == body.contracting_relation_ids.len() as i64 => {}
            Ok(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Legal representatives must be relations of the patient",
                );
            }
            Err(error) => {
                tracing::error!(%error, %contract_id, "validate contracting relations");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE framework_contracts
           SET contracting_party = $2, contracting_relation_ids = $3
           WHERE id = $1"#,
    )
    .bind(contract_id)
    .bind(&body.contracting_party)
    .bind(&body.contracting_relation_ids)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %contract_id, "set framework contract party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let event = audit::domain_diff_event(
        "set_framework_contract_party",
        Some(auth.user_id),
        "framework_contract",
        Some(contract_id),
        json!({
            "contracting_party": current.try_get::<Option<String>, _>("contracting_party").unwrap_or_default(),
            "contracting_relation_ids": current.try_get::<Vec<Uuid>, _>("contracting_relation_ids").unwrap_or_default(),
        }),
        json!({
            "contracting_party": body.contracting_party,
            "contracting_relation_ids": body.contracting_relation_ids,
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %contract_id, "audit framework contract party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let party_json = if let Some(patient_id) = patient_id {
        match crate::services::contracting_party::resolve(
            &mut transaction,
            patient_id,
            None,
            Some(contract_id),
            crate::app_time::today(),
        )
        .await
        {
            Ok(party) => party.to_json(),
            Err(error) => {
                tracing::error!(%error, %contract_id, "resolve framework contract party");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else {
        json!({
            "kind": body.contracting_party,
            "explicit": body.contracting_party.is_some(),
            "representatives": [],
        })
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %contract_id, "commit framework contract party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    Json(json!({ "contract_id": contract_id, "contracting_party": party_json })).into_response()
}

async fn update_framework_contract_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    Json(body): Json<UpdateFrameworkContractStatusRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if !is_valid_contract_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    // The contract runs for an unlimited term: it never expires, and ending it
    // goes through the terminate action (reason, open-order check, audit).
    if body.status == "terminated" {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "framework_contract_use_terminate",
            "Use the terminate action to end a framework contract",
        );
    }

    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(subject)) => subject,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject).await {
        return resp;
    }

    match sqlx::query_scalar::<_, String>("SELECT status FROM framework_contracts WHERE id = $1")
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(current)) if current == "terminated" => {
            return coded_err(
                StatusCode::CONFLICT,
                "framework_contract_terminated_locked",
                "A terminated framework contract cannot be changed",
            );
        }
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(e) => {
            tracing::error!(error = %e, contract_id = %contract_id, "load framework contract status");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update framework contract",
            );
        }
    }

    let requested_signed_at = match parse_optional_datetime(body.signed_at.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Some(refused) = requested_signed_at.and_then(future_signed_at_refusal) {
        return refused;
    }
    let requested_valid_from = match parse_optional_date(body.valid_from.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let requested_valid_to = match parse_optional_date(body.valid_to.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, contract_id = %contract_id, "begin framework contract status transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update framework contract",
            );
        }
    };

    let locked = match sqlx::query(
        r#"SELECT contract.status, contract.signed_at, contract.valid_from,
                  contract.valid_to, contract.conditions,
                  (SELECT COUNT(*) FROM orders o
                    WHERE o.contract_id = contract.id
                      AND o.status IN ('active', 'paused', 'completed')) AS running_orders
           FROM framework_contracts contract
           WHERE contract.id = $1
           FOR UPDATE OF contract"#,
    )
    .bind(contract_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(e) => {
            tracing::error!(error = %e, contract_id = %contract_id, "lock framework contract status");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update framework contract",
            );
        }
    };
    let previous_status: String = locked.try_get("status").unwrap_or_default();
    let running_orders: i64 = locked.try_get("running_orders").unwrap_or(0);
    let stored_terms = FrameworkContractTerms {
        signed_at: locked.try_get("signed_at").unwrap_or_default(),
        valid_from: locked.try_get("valid_from").unwrap_or_default(),
        valid_to: locked.try_get("valid_to").unwrap_or_default(),
        conditions: locked.try_get("conditions").unwrap_or_default(),
    };
    let requested_terms = FrameworkContractTerms {
        signed_at: requested_signed_at,
        valid_from: requested_valid_from,
        valid_to: requested_valid_to,
        conditions: body.conditions,
    };
    // A signed contract keeps what it was signed with: no silent rewrite of
    // the signing time, dates or conditions on a `signed → signed` call.
    let already_signed = previous_status == "signed" && body.status == "signed";
    if already_signed {
        let changed = changed_signed_contract_fields(&stored_terms, &requested_terms);
        if !changed.is_empty() {
            return coded_err(
                StatusCode::CONFLICT,
                "framework_contract_signed_locked",
                &format!(
                    "A signed framework contract cannot be changed ({})",
                    changed.join(", ")
                ),
            );
        }
    }
    // What the update writes: nothing for an already signed contract, else
    // the requested values (signing now when no time was given).
    let written_terms = if already_signed {
        FrameworkContractTerms {
            signed_at: None,
            valid_from: None,
            valid_to: None,
            conditions: None,
        }
    } else {
        FrameworkContractTerms {
            signed_at: requested_terms
                .signed_at
                .or_else(|| (body.status == "signed").then(Utc::now)),
            ..requested_terms
        }
    };
    let signed_at = if already_signed {
        stored_terms.signed_at
    } else {
        written_terms.signed_at
    };
    // The update keeps a stored value where the request gives none.
    let terms_after = FrameworkContractTerms {
        signed_at: written_terms.signed_at.or(stored_terms.signed_at),
        valid_from: written_terms.valid_from.or(stored_terms.valid_from),
        valid_to: written_terms.valid_to.or(stored_terms.valid_to),
        conditions: written_terms
            .conditions
            .clone()
            .or_else(|| stored_terms.conditions.clone()),
    };
    if contract_status_rollback_blocked(&previous_status, &body.status, running_orders) {
        return coded_err(
            StatusCode::CONFLICT,
            "framework_contract_signed_locked",
            "A signed framework contract cannot go back to draft or sent; terminate it and create a new contract instead",
        );
    }
    // A lead's contract: GMED countersigns only after the client and the payer.
    if body.status == "signed"
        && previous_status != "signed"
        && let Err(response) =
            super::lead_payer::check_contract_agency_signature(&mut tx, Some(contract_id), None)
                .await
    {
        return response;
    }
    // Owner decision 2026-10-11: "signed" only with proof — a signed document
    // of this contract (QES result or the scan of the paper copy).
    if body.status == "signed" && previous_status != "signed" {
        match framework_contract_has_signed_document(&mut tx, contract_id).await {
            Ok(true) => {}
            Ok(false) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "framework_contract_signature_evidence_required",
                    "A framework contract becomes signed only through its signed document (QES or signed scan)",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, contract_id = %contract_id, "check signed framework contract document");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update framework contract",
                );
            }
        }
    }

    match sqlx::query(
        r#"UPDATE framework_contracts
           SET status = $2,
               signed_at = COALESCE($3, signed_at),
               valid_from = COALESCE($4, valid_from),
               valid_to = COALESCE($5, valid_to),
               conditions = COALESCE($6, conditions)
           WHERE id = $1 AND status <> 'terminated'"#,
    )
    .bind(contract_id)
    .bind(body.status.clone())
    .bind(written_terms.signed_at)
    .bind(written_terms.valid_from)
    .bind(written_terms.valid_to)
    .bind(written_terms.conditions)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let patient_contract_status = if let Some(patient_id) = subject.patient_id() {
                match sync_patient_contract_status_tx(&mut tx, patient_id).await {
                    Ok(status) => status,
                    Err(e) => {
                        tracing::error!(error = %e, patient_id = %patient_id, contract_id = %contract_id, "sync patient contract status after contract update");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to update framework contract",
                        );
                    }
                }
            } else {
                None
            };
            let realtime_payload = serde_json::json!({
                "status": body.status,
                "signed_at": signed_at.map(|v| v.to_rfc3339()),
                "patient_contract_status": patient_contract_status,
            });
            let mut audit_context = realtime_payload.clone();
            audit_context["previous_status"] = serde_json::json!(previous_status);
            // Old and new signing time, dates and conditions of the change.
            audit_context["terms_before"] = stored_terms.to_json();
            audit_context["terms_after"] = terms_after.to_json();
            if let Err(e) = audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "update_framework_contract_status",
                    Some(auth.user_id),
                    "framework_contract",
                    Some(contract_id),
                    audit_context,
                ),
            )
            .await
            {
                tracing::error!(error = %e, contract_id = %contract_id, "audit framework contract status update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update framework contract",
                );
            }
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, contract_id = %contract_id, "commit framework contract status update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update framework contract",
                );
            }
            crate::realtime::publish_contract_event(
                &state,
                Some(auth.user_id),
                "framework_contract.status_changed",
                contract_id,
                realtime_payload,
            )
            .await;

            match load_contract_detail(&state, contract_id, &auth).await {
                Ok(Some(value)) => Json(value).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Framework contract not found"),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(e) => {
            tracing::error!(error = %e, "update framework contract");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update framework contract",
            )
        }
    }
}

/// End a framework contract. The contract runs for an unlimited term (§ 6 of
/// the client template) and is terminated only by CEO or patient manager. The
/// patient may terminate at any time, also during a running order: orders
/// still open under the contract stop (planned services are cancelled, flat
/// fees due in full are kept) and each gets a final settlement for billing. No
/// termination document is generated: the status, reason and audit entry are
/// the record. Afterwards a new contract has to be created and signed.
async fn terminate_framework_contract(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
    Json(body): Json<TerminateFrameworkContractRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ContractsTerminate) {
        return resp;
    }
    let reason = body.reason.as_deref().map(str::trim).unwrap_or_default();
    let reason_len = reason.chars().count();
    if !(3..=1000).contains(&reason_len) {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "termination_reason_length",
            "A termination reason of 3 to 1000 characters is required",
        );
    }

    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(subject)) => subject,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject).await {
        return resp;
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, contract_id = %contract_id, "terminate framework contract");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to terminate framework contract",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };
    let status = match sqlx::query_scalar::<_, String>(
        "SELECT status FROM framework_contracts WHERE id = $1 FOR UPDATE",
    )
    .bind(contract_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(status)) => status,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(e) => return failed(e),
    };
    if !matches!(status.as_str(), "signed" | "sent") {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "framework_contract_not_terminable",
            "Only a signed or sent framework contract can be terminated",
        );
    }

    // Termination is possible during a running order: every open order stops
    // and receives its final settlement in the same transaction. Completed
    // orders (final follow-up phase) keep their status and are not settled.
    let mut terminated_orders =
        match termination_settlements::terminate_open_orders_tx(&mut tx, contract_id, auth.user_id)
            .await
        {
            Ok(value) => value,
            Err(e) => return failed(e),
        };
    // A stopped order releases what was still scheduled for it, as a manual
    // cancellation does: upcoming appointments and past ones nothing shows to
    // have taken place (QA T2-06), with their interpreter bookings, reminders
    // and concierge work, are cancelled and pending amount amendments are
    // rejected. Its quotes stay open: they anchor the final settlement invoice.
    let mut checklist_changes = Vec::new();
    for order in &mut terminated_orders {
        let order_id = order.order_id();
        // Open checklist work of the stopped order no longer applies.
        match crate::routes::workflow_checklists::resolve_items_of_cancelled_order_in_tx(
            &mut tx,
            order_id,
            auth.user_id,
        )
        .await
        {
            Ok(changes) => checklist_changes.extend(changes),
            Err(e) => return failed(e),
        }
        order.cancelled_appointment_ids =
            match crate::routes::appointments::cancel_open_order_appointments_in_tx(
                &mut tx,
                order_id,
                auth.user_id,
            )
            .await
            {
                Ok(appointments) => appointments.cancelled,
                Err(resp) => return resp,
            };
        order.rejected_amendment_ids = match sqlx::query_scalar::<_, Uuid>(
            r#"UPDATE order_amendments
               SET status = 'rejected', decided_by = $2, decided_at = now(), decision_note = $3
               WHERE order_id = $1 AND status = 'pending'
               RETURNING id"#,
        )
        .bind(order_id)
        .bind(auth.user_id)
        .bind(format!("Rahmenvertrag gekündigt: {reason}"))
        .fetch_all(&mut *tx)
        .await
        {
            Ok(ids) => ids,
            Err(e) => return failed(e),
        };
    }
    // Unconfirmed intake drafts (e.g. a repeat intake) are neither stopped nor
    // settled: they lose the contract link and need a new contract later.
    let detached_drafts =
        match termination_settlements::detach_draft_orders_tx(&mut tx, contract_id).await {
            Ok(value) => value,
            Err(e) => return failed(e),
        };
    // Stopped orders, their settlements and detached drafts are audited in
    // the termination transaction.
    if let Err(e) = termination_settlements::audit_termination_tx(
        &mut tx,
        auth.user_id,
        contract_id,
        &terminated_orders,
        &detached_drafts,
    )
    .await
    {
        return failed(e);
    }

    if let Err(e) = sqlx::query(
        r#"UPDATE framework_contracts
           SET status = 'terminated',
               terminated_at = now(),
               terminated_by = $2,
               termination_reason = $3
           WHERE id = $1"#,
    )
    .bind(contract_id)
    .bind(auth.user_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    {
        return failed(e);
    }
    let patient_contract_status = match subject.patient_id() {
        Some(patient_id) => match sync_patient_contract_status_tx(&mut tx, patient_id).await {
            Ok(status) => status,
            Err(e) => return failed(e),
        },
        None => None,
    };

    let payload = json!({
        "status": "terminated",
        "previous_status": status,
        "reason": reason,
        "patient_contract_status": patient_contract_status,
    });
    // The contract status and the amount changes rejected with its orders are
    // audited in the termination transaction.
    let mut audit_events = vec![audit::domain_event(
        "terminate_framework_contract",
        Some(auth.user_id),
        "framework_contract",
        Some(contract_id),
        payload.clone(),
    )];
    for order in &terminated_orders {
        audit_events.extend(order.rejected_amendment_ids.iter().map(|amendment_id| {
            audit::domain_event(
                "reject_order_amendment",
                Some(auth.user_id),
                "order_amendment",
                Some(*amendment_id),
                json!({
                    "order_id": order.order_id(),
                    "previous_status": "pending",
                    "status": "rejected",
                    "cause": "contract_terminated",
                    "contract_id": contract_id,
                }),
            )
        }));
    }
    for event in &audit_events {
        if let Err(e) = audit::write_in_transaction(&mut tx, event).await {
            return failed(e);
        }
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }
    crate::routes::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;

    crate::realtime::publish_contract_event(
        &state,
        Some(auth.user_id),
        "framework_contract.status_changed",
        contract_id,
        payload,
    )
    .await;
    termination_settlements::publish_terminated_orders(
        &state,
        auth.user_id,
        contract_id,
        &terminated_orders,
    )
    .await;
    termination_settlements::publish_detached_draft_orders(
        &state,
        auth.user_id,
        contract_id,
        &detached_drafts,
    )
    .await;

    match load_contract_detail(&state, contract_id, &auth).await {
        Ok(Some(mut value)) => {
            value["settlements"] = Value::Array(
                terminated_orders
                    .iter()
                    .map(termination_settlements::TerminatedOrder::summary_json)
                    .collect(),
            );
            value["detached_draft_orders"] = Value::Array(
                detached_drafts
                    .iter()
                    .map(termination_settlements::DetachedDraftOrder::summary_json)
                    .collect(),
            );
            Json(value).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => resp,
    }
}

/// What terminating the contract would do to the orders still open under it:
/// accrued, invoiced and paid amounts per order and the services that would be
/// cancelled. Completed orders are not listed; termination leaves them alone.
/// Nothing is written.
async fn preview_framework_contract_termination(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(contract_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ContractsTerminate) {
        return resp;
    }
    let subject = match load_contract_subject(&state, contract_id).await {
        Ok(Some(subject)) => subject,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Framework contract not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_subject_access(&state, &auth, subject).await {
        return resp;
    }
    match termination_settlements::preview_open_orders(&state, contract_id).await {
        Ok(open_orders) => Json(json!({
            "contract_id": contract_id,
            "open_orders": open_orders,
        }))
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, contract_id = %contract_id, "preview framework contract termination");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to preview framework contract termination",
            )
        }
    }
}

async fn load_order_access_context(
    state: &AppState,
    order_id: Uuid,
) -> Result<Option<OrderAccessContext>, axum::response::Response> {
    let row = sqlx::query(
        "SELECT patient_id, source_lead_id, contract_id, order_number FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "load order access context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order access",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(OrderAccessContext {
        patient_id: row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        lead_id: row
            .try_get::<Option<Uuid>, _>("source_lead_id")
            .unwrap_or_default(),
        contract_id: row
            .try_get::<Option<Uuid>, _>("contract_id")
            .unwrap_or_default(),
        order_number: row.try_get::<String, _>("order_number").unwrap_or_default(),
    }))
}

fn normalize_custom_line_items(
    items: &[QuoteLineItemInput],
) -> Result<Vec<QuoteLineItem>, &'static str> {
    let mut normalized = Vec::with_capacity(items.len());
    for item in items {
        if item.description.trim().is_empty() {
            return Err("Line item description is required");
        }
        if item.quantity <= 0.0 {
            return Err("Line item quantity must be greater than zero");
        }
        if item.unit_price < 0.0 {
            return Err("Line item unit_price must be non-negative");
        }

        let quantity = Decimal::try_from(item.quantity)
            .map_err(|_| "Invalid line item quantity")?
            .round_commercial(4);
        if quantity <= Decimal::ZERO {
            return Err("Line item quantity is below the supported precision");
        }
        let unit_price =
            Decimal::try_from(item.unit_price).map_err(|_| "Invalid line item unit_price")?;
        let is_cost_passthrough = item.is_cost_passthrough.unwrap_or(false);
        let vat_rate = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            Decimal::try_from(item.vat_rate.unwrap_or(19.0))
                .map_err(|_| "Invalid line item vat_rate")?
        };
        if vat_rate < Decimal::ZERO || vat_rate > Decimal::new(100, 0) {
            return Err("Line item vat_rate must be between 0 and 100");
        }
        let discount_percent = money::discount_percent_input(item.discount_percent.as_ref())?;
        if is_cost_passthrough && discount_percent > Decimal::ZERO {
            return Err("A pass-through cost cannot have a discount");
        }
        let money::LineAmounts {
            net: line_net,
            vat: line_vat,
            gross: line_gross,
        } = money::line_amounts(quantity, unit_price, vat_rate, discount_percent);
        let (discount_percent, discount_amount) =
            line_discount_fields(quantity, unit_price, discount_percent);

        normalized.push(QuoteLineItem {
            description_items: item
                .description_items
                .clone()
                .map(crate::service_description::normalize_items)
                .transpose()?
                .map(|items| json!(items)),
            description: item.description.trim().to_string(),
            quantity: quantity_to_string(quantity),
            unit_price: decimal_to_string(unit_price),
            vat_rate: decimal_to_string(vat_rate),
            is_cost_passthrough,
            discount_percent,
            discount_amount,
            line_net: decimal_to_string(line_net),
            line_vat: decimal_to_string(line_vat),
            line_gross: decimal_to_string(line_gross),
            source_order_leistung_id: item.source_order_leistung_id,
            external_document_id: item.external_document_id,
            provider_id: item.provider_id,
            doctor_id: item.doctor_id,
            notes: item.notes.clone(),
            tax_profile_id: item.tax_profile_id,
            vat_category: None,
        });
    }

    Ok(normalized)
}

fn quote_line_items_from_order_rows(rows: Vec<sqlx::postgres::PgRow>) -> Vec<QuoteLineItem> {
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let quantity = row
            .try_get::<Decimal, _>("quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(4);
        let unit_price = row
            .try_get::<Decimal, _>("unit_price")
            .unwrap_or(Decimal::ZERO);
        // The position's tax profile decides rate and category (owner
        // 2026-11-19); a line without one keeps its stored rate.
        let tax_profile_id = row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .unwrap_or_default();
        let vat_category = row
            .try_get::<Option<String>, _>("tax_profile_category")
            .unwrap_or_default()
            .filter(|_| tax_profile_id.is_some());
        let is_cost_passthrough = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false)
            || vat_category.as_deref() == Some("pass_through");
        let profile_rate = row
            .try_get::<Option<Decimal>, _>("tax_profile_vat_rate")
            .unwrap_or_default()
            .filter(|_| tax_profile_id.is_some());
        let vat_rate = if is_cost_passthrough {
            Decimal::ZERO
        } else if let Some(rate) = profile_rate {
            rate
        } else {
            row.try_get::<Decimal, _>("vat_rate")
                .unwrap_or(Decimal::ZERO)
        };
        let discount_percent = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            row.try_get::<Decimal, _>("discount_percent")
                .unwrap_or(Decimal::ZERO)
        };
        let money::LineAmounts {
            net: line_net,
            vat: line_vat,
            gross: line_gross,
        } = money::line_amounts(quantity, unit_price, vat_rate, discount_percent);
        let (discount_percent, discount_amount) =
            line_discount_fields(quantity, unit_price, discount_percent);

        let catalog_description = row
            .try_get::<Option<String>, _>("agency_service_description_snapshot")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let operator_notes = row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let notes = match (catalog_description, operator_notes) {
            (Some(description), Some(notes)) if description != notes => {
                Some(format!("{description}\n{notes}"))
            }
            (Some(description), _) => Some(description),
            (_, notes) => notes,
        };

        items.push(QuoteLineItem {
            description_items: row
                .try_get::<Option<Value>, _>("agency_service_description_items_snapshot")
                .unwrap_or_default(),
            description: row.try_get::<String, _>("description").unwrap_or_default(),
            quantity: quantity_to_string(quantity),
            unit_price: decimal_to_string(unit_price),
            vat_rate: decimal_to_string(vat_rate),
            is_cost_passthrough,
            discount_percent,
            discount_amount,
            line_net: decimal_to_string(line_net),
            line_vat: decimal_to_string(line_vat),
            line_gross: decimal_to_string(line_gross),
            source_order_leistung_id: Some(row.try_get::<Uuid, _>("id").unwrap_or_default()),
            external_document_id: row
                .try_get::<Option<Uuid>, _>("external_document_id")
                .unwrap_or_default(),
            provider_id: row
                .try_get::<Option<Uuid>, _>("provider_id")
                .unwrap_or_default(),
            doctor_id: row
                .try_get::<Option<Uuid>, _>("doctor_id")
                .unwrap_or_default(),
            notes,
            tax_profile_id,
            vat_category,
        });
    }

    items
}

/// The order services a stored quote is checked against: the services not
/// invoiced yet, or — for the quote of an order document of an order billed
/// in part — the whole order (`load_order_quote_lines_tx`).
async fn matching_order_quote_lines_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    stored: &Value,
) -> Result<Vec<QuoteLineItem>, sqlx::Error> {
    let open = load_order_quote_lines_tx(tx, order_id, false).await?;
    if quote_lines_match_persisted(stored, &open) {
        return Ok(open);
    }
    let whole = load_order_quote_lines_tx(tx, order_id, true).await?;
    if quote_lines_match_persisted(stored, &whole) {
        return Ok(whole);
    }
    Ok(open)
}

/// The order services a quote lists. A follow-up quote covers the services
/// not invoiced yet; the quote an order document prints (`include_invoiced`)
/// covers the whole order, invoiced services included: a new KV/EA version of
/// an order billed in part prints the order of now and its quote supersedes
/// the old one, while what invoices billed is counted per order service
/// across the quotes (QA3 A S2-1, B S1-1).
async fn load_order_quote_lines_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    include_invoiced: bool,
) -> Result<Vec<QuoteLineItem>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT line.id, line.description, line.agency_service_description_snapshot,
                  line.agency_service_description_items_snapshot,
                  line.quantity, line.unit_price_snapshot AS unit_price,
                  line.vat_rate_snapshot AS vat_rate, line.is_cost_passthrough, line.discount_percent,
                  line.external_document_id, line.provider_id, line.doctor_id, line.notes,
                  line.tax_profile_id, profile.vat_category AS tax_profile_category,
                  profile.vat_rate AS tax_profile_vat_rate
           FROM order_leistungen line
           LEFT JOIN tax_profiles profile ON profile.id = line.tax_profile_id
           WHERE line.order_id = $1
             AND line.status <> 'cancelled'
             AND ($2 OR line.status <> 'invoiced')
             -- «Erfasst, nicht berechnen» (order basket): work the patient is
             -- never billed for is no part of an estimate. The order total
             -- leaves it out as well, so a quote listing it could not be
             -- accepted (`quote_outdated`).
             AND line.patient_billable
             -- Basket items are delivered actuals billed at the end, not terms
             -- the client signs (client 2026-12-01, owner 2026-12-03): an
             -- estimate version leaves them out and invoices bill them beside
             -- the estimate. An order holding nothing but basket items keeps
             -- listing them: its invoices are made from a quote.
             AND (line.basket_added_at IS NULL
                  OR NOT EXISTS (
                      SELECT 1 FROM order_leistungen planned
                      WHERE planned.order_id = line.order_id
                        AND planned.basket_added_at IS NULL
                        AND planned.status <> 'cancelled'
                        AND planned.patient_billable))
           ORDER BY (line.is_cost_passthrough AND line.description = 'Voraussichtliche Auslagen'),
                    line.created_at, line.id
           FOR SHARE OF line"#,
    )
    .bind(order_id)
    .bind(include_invoiced)
    .fetch_all(&mut **tx)
    .await?;

    Ok(quote_line_items_from_order_rows(rows))
}

async fn load_quote_subject(
    state: &AppState,
    quote_id: Uuid,
) -> Result<Option<access::RecordSubject>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT o.patient_id, o.source_lead_id
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.id = $1"#,
    )
    .bind(quote_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "load quote patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate quote access",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = row
        .try_get::<Option<Uuid>, _>("source_lead_id")
        .unwrap_or_default();
    if let Some(patient_id) = patient_id {
        Ok(Some(access::RecordSubject::Patient(patient_id)))
    } else {
        access::RecordSubject::from_ids(None, lead_id)
            .map(Some)
            .map_err(|error| {
                tracing::error!(?error, quote_id = %quote_id, "invalid quote subject");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Quote has invalid subject",
                )
            })
    }
}

async fn load_quote_detail(
    state: &AppState,
    quote_id: Uuid,
    auth: &AuthUser,
) -> Result<Option<Value>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT q.id, q.order_id, q.quote_number, q.total_net, q.total_vat, q.total_gross,
                  q.status, q.valid_until, quote_recorded_cash_paid(q.id) AS paid_amount, quote_recorded_cash_received_at(q.id) AS paid_at, q.line_items, q.notes,
                  q.internal_note,
                  COALESCE((
                      SELECT jsonb_object_agg(allocated.quote_line_index::text, allocated.quantity)
                      FROM quote_line_invoiced_quantities(q.id) allocated
                      WHERE allocated.quantity > 0
                  ), '{}'::jsonb) AS invoiced_quantities,
                  COALESCE((
                      SELECT jsonb_object_agg(
                                 billed.quote_line_index::text,
                                 jsonb_build_object('net', billed.net, 'gross', billed.gross)
                             )
                      FROM (
                          SELECT allocation.quote_line_index,
                                 SUM(allocation.amount_net_snapshot) AS net,
                                 SUM(allocation.amount_gross_snapshot) AS gross
                          FROM invoice_order_line_allocations allocation
                          JOIN invoices invoice ON invoice.id = allocation.invoice_id
                          WHERE allocation.quote_id = q.id
                            AND invoice.status <> 'cancelled'
                            AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
                          GROUP BY allocation.quote_line_index
                      ) billed
                  ), '{}'::jsonb) AS invoiced_amounts,
                  COALESCE((
                      SELECT jsonb_object_agg(service.id::text, service.quantity)
                      FROM order_leistungen service
                      WHERE service.order_id = q.order_id AND service.status <> 'cancelled'
                  ), '{}'::jsonb) AS service_quantities,
                  ARRAY(SELECT service.id FROM order_leistungen service
                        WHERE service.order_id = q.order_id AND service.status = 'cancelled')
                      AS cancelled_source_line_ids,
                  ARRAY(SELECT DISTINCT invoice.invoice_type FROM invoices invoice
                        WHERE invoice.quote_id = q.id AND invoice.status <> 'cancelled'
                          AND (invoice.invoice_type <> 'final' OR invoice.total_gross <= 0
                               OR invoice.credited_amount < invoice.total_gross)) AS active_invoice_types,
                  -- Unreleased drafts that reserve quantities of this quote: the
                  -- billing dialogs name them instead of dropping the quote
                  -- without a word (owner 2026-11-28).
                  COALESCE((
                      SELECT jsonb_agg(
                                 jsonb_build_object('id', draft.id,
                                                    'invoice_type', draft.invoice_type,
                                                    'line_indexes', held.line_indexes)
                                 ORDER BY draft.created_at, draft.id)
                      FROM invoices draft
                      CROSS JOIN LATERAL (
                          SELECT jsonb_agg(DISTINCT allocation.quote_line_index) AS line_indexes
                          FROM invoice_order_line_allocations allocation
                          WHERE allocation.invoice_id = draft.id
                            AND allocation.quote_id = q.id
                            AND allocation.quote_line_index IS NOT NULL
                      ) held
                      WHERE draft.quote_id = q.id
                        AND draft.status = 'draft'
                        AND held.line_indexes IS NOT NULL
                  ), '[]'::jsonb) AS draft_invoices,
                  -- An active final invoice with a credit note: why the quote
                  -- is gone from the /invoices dialog (QA 2026-11-01, X3 NEW-3).
                  EXISTS(SELECT 1 FROM invoices invoice
                         WHERE invoice.quote_id = q.id AND invoice.status <> 'cancelled'
                           AND invoice.invoice_type = 'final' AND invoice.credited_amount > 0
                           AND invoice.credited_amount < invoice.total_gross) AS final_invoice_credited,
                  -- Delivered work no line of this quote bills: a final invoice
                  -- leaves it out (QA 2026-11-01, R3 BUG-3).
                  COALESCE((
                      SELECT jsonb_agg(
                                 COALESCE(NULLIF(BTRIM(service.agency_service_name_snapshot), ''), service.description)
                                 ORDER BY service.created_at, service.id)
                      FROM order_leistungen service
                      WHERE service.order_id = q.order_id
                        AND service.status IN ('delivered', 'approved')
                        AND service.patient_billable
                        AND NOT EXISTS (
                            SELECT 1
                            FROM jsonb_array_elements(
                                CASE WHEN jsonb_typeof(q.line_items) = 'array'
                                     THEN q.line_items ELSE '[]'::jsonb END
                            ) AS quoted(value)
                            WHERE quoted.value ->> 'source_order_leistung_id' = service.id::text
                               OR (COALESCE(quoted.value ->> 'source_order_leistung_id', '') = ''
                                   AND LOWER(BTRIM(quoted.value ->> 'description'))
                                       = LOWER(BTRIM(service.description)))
                        )
                  ), '[]'::jsonb) AS services_outside_quote,
                  order_service_delivery_facts(q.order_id) AS order_service_facts,
                  quote_final_closed_lines(q.id) AS final_closed_lines,
                  -- What a settlement invoice adds on top of the quote lines
                  -- (QA 2026-11-01, T3-7): the dialog total left it out.
                  open_overage.net AS open_package_overage_net,
                  open_overage.gross AS open_package_overage_gross,
                  q.created_at, q.updated_at,
                  COALESCE((SELECT count(*)::bigint FROM quote_versions qv WHERE qv.quote_id = q.id), 0) AS version_count,
                  COALESCE((SELECT max(version_number) FROM quote_versions qv WHERE qv.quote_id = q.id), 0) AS current_version_number,
                  q.superseded_by_quote_id, q.superseded_at,
                  successor.quote_number AS superseded_by_quote_number,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object('id', replaced.id, 'quote_number', replaced.quote_number)
                          ORDER BY replaced.quote_number
                      )
                      FROM quotes replaced
                      WHERE replaced.superseded_by_quote_id = q.id
                  ), '[]'::jsonb) AS superseded_quotes,
                  o.patient_id, o.source_lead_id, o.order_number, o.currency, o.contract_id,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS patient_pid
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           LEFT JOIN quotes successor ON successor.id = q.superseded_by_quote_id
           CROSS JOIN LATERAL (
               SELECT COALESCE(SUM(line.net), 0) AS net,
                      COALESCE(SUM(line.net + ROUND(line.net * line.vat_rate / 100, 2)), 0) AS gross
               FROM (
                   SELECT ROUND(consumption.overage_quantity * consumption.unit_price_net_snapshot, 2) AS net,
                          consumption.vat_rate_snapshot AS vat_rate
                   FROM service_package_consumptions consumption
                   JOIN patient_service_packages patient_package
                     ON patient_package.id = consumption.patient_service_package_id
                   WHERE COALESCE(consumption.order_id, patient_package.order_id) = q.order_id
                     AND consumption.invoice_id IS NULL
                     AND consumption.overage_quantity > 0
                     AND consumption.approval_status = 'approved'
               ) line
           ) open_overage
           LEFT JOIN patients p ON p.id = o.patient_id
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE q.id = $1"#,
    )
    .bind(quote_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, quote_id = %quote_id, "load quote detail");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load quote")
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = row
        .try_get::<Option<Uuid>, _>("source_lead_id")
        .unwrap_or_default();
    let subject = if let Some(patient_id) = patient_id {
        access::RecordSubject::Patient(patient_id)
    } else {
        access::RecordSubject::from_ids(None, lead_id).map_err(|error| {
            tracing::error!(?error, quote_id = %quote_id, "invalid quote subject");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Quote has invalid subject",
            )
        })?
    };
    ensure_subject_access(state, auth, subject).await?;
    let invoiceable = invoiceable_quote_lines(&row);

    let mut quote = serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
        "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
        "contract_id": row.try_get::<Option<Uuid>, _>("contract_id").unwrap_or_default(),
        "patient_id": subject.patient_id(),
        "lead_id": subject.lead_id(),
        "patient_name": format!(
            "{} {}",
            row.try_get::<String, _>("subject_first_name").unwrap_or_default(),
            row.try_get::<String, _>("subject_last_name").unwrap_or_default()
        ).trim().to_string(),
        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
        "quote_number": row.try_get::<String, _>("quote_number").unwrap_or_default(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
        "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
        "total_gross": decimal_to_string(row.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
        "valid_until": row.try_get::<Option<NaiveDate>, _>("valid_until").unwrap_or_default().map(|v| v.to_string()),
        "paid_amount": decimal_to_string(row.try_get::<Decimal, _>("paid_amount").unwrap_or(Decimal::ZERO)),
        "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "active_invoice_types": row.try_get::<Vec<String>, _>("active_invoice_types").unwrap_or_default(),
        "final_invoice_credited": row.try_get::<bool, _>("final_invoice_credited").unwrap_or(false),
        "draft_invoices": row.try_get::<Value, _>("draft_invoices").unwrap_or_else(|_| json!([])),
        "services_outside_quote": row.try_get::<Value, _>("services_outside_quote").unwrap_or_else(|_| serde_json::json!([])),
        "open_package_overage_net": decimal_to_string(row.try_get::<Decimal, _>("open_package_overage_net").unwrap_or(Decimal::ZERO)),
        "open_package_overage_gross": decimal_to_string(row.try_get::<Decimal, _>("open_package_overage_gross").unwrap_or(Decimal::ZERO)),
        "line_items": invoiceable.0,
        "delivered_services_outside_quote": invoiceable.1,
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        // Staff only: quotes are never served to the patient portal or a payer.
        "internal_note": row.try_get::<Option<String>, _>("internal_note").unwrap_or_default(),
        "version_count": row.try_get::<i64, _>("version_count").unwrap_or(0),
        "current_version_number": row.try_get::<i32, _>("current_version_number").unwrap_or(0),
        "superseded_by_quote_id": row.try_get::<Option<Uuid>, _>("superseded_by_quote_id").unwrap_or_default(),
        "superseded_by_quote_number": row.try_get::<Option<String>, _>("superseded_by_quote_number").unwrap_or_default(),
        "superseded_at": row.try_get::<Option<DateTime<Utc>>, _>("superseded_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "superseded_quotes": row.try_get::<Value, _>("superseded_quotes").unwrap_or_else(|_| json!([])),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
    });
    attach_quote_service_days(state, std::slice::from_mut(&mut quote)).await;
    Ok(Some(quote))
}

/// The day each delivered service was rendered, beside the quote lines and
/// the services outside the estimate (the create dialog shows it; the
/// printed invoice dates its positions the same way).
async fn attach_quote_service_days(state: &AppState, quotes: &mut [Value]) {
    if let Err(e) =
        crate::routes::invoices::line_dates::attach_quote_service_days(&state.db, quotes).await
    {
        tracing::error!(error = %e, "load the service days of quote lines");
    }
}

async fn list_quotes(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListQuotesQuery>,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if let Some(ref status) = query.status
        && !is_valid_quote_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());

    match sqlx::query(
        r#"SELECT q.id, q.order_id, q.quote_number, q.total_net, q.total_vat, q.total_gross,
                  q.status, q.valid_until, quote_recorded_cash_paid(q.id) AS paid_amount, quote_recorded_cash_received_at(q.id) AS paid_at, q.line_items, q.notes,
                  q.internal_note,
                  COALESCE((
                      SELECT jsonb_object_agg(allocated.quote_line_index::text, allocated.quantity)
                      FROM quote_line_invoiced_quantities(q.id) allocated
                      WHERE allocated.quantity > 0
                  ), '{}'::jsonb) AS invoiced_quantities,
                  COALESCE((
                      SELECT jsonb_object_agg(
                                 billed.quote_line_index::text,
                                 jsonb_build_object('net', billed.net, 'gross', billed.gross)
                             )
                      FROM (
                          SELECT allocation.quote_line_index,
                                 SUM(allocation.amount_net_snapshot) AS net,
                                 SUM(allocation.amount_gross_snapshot) AS gross
                          FROM invoice_order_line_allocations allocation
                          JOIN invoices invoice ON invoice.id = allocation.invoice_id
                          WHERE allocation.quote_id = q.id
                            AND invoice.status <> 'cancelled'
                            AND NOT invoice_quote_line_credited(invoice.id, allocation.quote_line_index)
                          GROUP BY allocation.quote_line_index
                      ) billed
                  ), '{}'::jsonb) AS invoiced_amounts,
                  COALESCE((
                      SELECT jsonb_object_agg(service.id::text, service.quantity)
                      FROM order_leistungen service
                      WHERE service.order_id = q.order_id AND service.status <> 'cancelled'
                  ), '{}'::jsonb) AS service_quantities,
                  ARRAY(SELECT service.id FROM order_leistungen service
                        WHERE service.order_id = q.order_id AND service.status = 'cancelled')
                      AS cancelled_source_line_ids,
                  ARRAY(SELECT DISTINCT invoice.invoice_type FROM invoices invoice
                        WHERE invoice.quote_id = q.id AND invoice.status <> 'cancelled'
                          AND (invoice.invoice_type <> 'final' OR invoice.total_gross <= 0
                               OR invoice.credited_amount < invoice.total_gross)) AS active_invoice_types,
                  -- Unreleased drafts that reserve quantities of this quote: the
                  -- billing dialogs name them instead of dropping the quote
                  -- without a word (owner 2026-11-28).
                  COALESCE((
                      SELECT jsonb_agg(
                                 jsonb_build_object('id', draft.id,
                                                    'invoice_type', draft.invoice_type,
                                                    'line_indexes', held.line_indexes)
                                 ORDER BY draft.created_at, draft.id)
                      FROM invoices draft
                      CROSS JOIN LATERAL (
                          SELECT jsonb_agg(DISTINCT allocation.quote_line_index) AS line_indexes
                          FROM invoice_order_line_allocations allocation
                          WHERE allocation.invoice_id = draft.id
                            AND allocation.quote_id = q.id
                            AND allocation.quote_line_index IS NOT NULL
                      ) held
                      WHERE draft.quote_id = q.id
                        AND draft.status = 'draft'
                        AND held.line_indexes IS NOT NULL
                  ), '[]'::jsonb) AS draft_invoices,
                  -- An active final invoice with a credit note: why the quote
                  -- is gone from the /invoices dialog (QA 2026-11-01, X3 NEW-3).
                  EXISTS(SELECT 1 FROM invoices invoice
                         WHERE invoice.quote_id = q.id AND invoice.status <> 'cancelled'
                           AND invoice.invoice_type = 'final' AND invoice.credited_amount > 0
                           AND invoice.credited_amount < invoice.total_gross) AS final_invoice_credited,
                  -- Delivered work no line of this quote bills: a final invoice
                  -- leaves it out (QA 2026-11-01, R3 BUG-3).
                  COALESCE((
                      SELECT jsonb_agg(
                                 COALESCE(NULLIF(BTRIM(service.agency_service_name_snapshot), ''), service.description)
                                 ORDER BY service.created_at, service.id)
                      FROM order_leistungen service
                      WHERE service.order_id = q.order_id
                        AND service.status IN ('delivered', 'approved')
                        AND service.patient_billable
                        AND NOT EXISTS (
                            SELECT 1
                            FROM jsonb_array_elements(
                                CASE WHEN jsonb_typeof(q.line_items) = 'array'
                                     THEN q.line_items ELSE '[]'::jsonb END
                            ) AS quoted(value)
                            WHERE quoted.value ->> 'source_order_leistung_id' = service.id::text
                               OR (COALESCE(quoted.value ->> 'source_order_leistung_id', '') = ''
                                   AND LOWER(BTRIM(quoted.value ->> 'description'))
                                       = LOWER(BTRIM(service.description)))
                        )
                  ), '[]'::jsonb) AS services_outside_quote,
                  order_service_delivery_facts(q.order_id) AS order_service_facts,
                  quote_final_closed_lines(q.id) AS final_closed_lines,
                  -- What a settlement invoice adds on top of the quote lines
                  -- (QA 2026-11-01, T3-7): the dialog total left it out.
                  open_overage.net AS open_package_overage_net,
                  open_overage.gross AS open_package_overage_gross,
                  quote_open_advance_rest(q.id) AS open_advance_rest,
                  -- Advances already billed for the order, and whether a
                  -- raised prepayment can be billed on this quote as the
                  -- difference (money QA 2026-11-15, S2-2).
                  COALESCE((
                      SELECT SUM(advance.total_gross - advance.credited_amount)
                      FROM invoices advance
                      WHERE advance.order_id = q.order_id
                        AND advance.invoice_type = 'advance'
                        AND advance.status <> 'cancelled'
                  ), 0) AS order_advances_billed,
                  EXISTS (
                      SELECT 1 FROM invoices invoice
                      WHERE invoice.quote_id = q.id
                        AND invoice.status <> 'cancelled'
                        AND ((invoice.invoice_type = 'final'
                              AND (invoice.total_gross <= 0
                                   OR invoice.credited_amount < invoice.total_gross))
                             OR (invoice.invoice_type = 'advance'
                                 AND (invoice.released_at IS NULL
                                      OR jsonb_typeof(invoice.line_items) <> 'array'
                                      OR jsonb_array_length(invoice.line_items) = 0
                                      OR EXISTS (
                                          SELECT 1
                                          FROM jsonb_array_elements(invoice.line_items) AS line
                                          WHERE line ->> 'source' IS DISTINCT FROM 'advance_prepayment'
                                      ))))
                  ) AS supplementary_advance_blocked,
                  q.created_at, q.updated_at,
                  q.superseded_by_quote_id, q.superseded_at,
                  successor.quote_number AS superseded_by_quote_number,
                  o.patient_id, o.source_lead_id, o.order_number, o.currency, o.contract_id,
                  o.prepayment_required, NULLIF(o.prepayment_amount, 0) AS order_prepayment_amount,
                  -- The order's planned period, as an invoice states it
                  -- (`document::ORDER_PLANNED_PERIOD_SQL`).
                  COALESCE(
                      (SELECT min(appointment.date) FROM appointments appointment
                        WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'),
                      CASE WHEN o.date_to IS NOT NULL THEN o.date_from END
                  ) AS order_period_from,
                  COALESCE(
                      (SELECT max(appointment.date) FROM appointments appointment
                        WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'),
                      CASE WHEN o.date_from IS NOT NULL THEN o.date_to END
                  ) AS order_period_to,
                  -- «Новый счёт» offers the programme and the visits as
                  -- separate pills (QA 2026-11-19 S2).
                  o.date_from AS order_programme_from,
                  o.date_to AS order_programme_to,
                  (SELECT min(appointment.date) FROM appointments appointment
                    WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'
                  ) AS order_visits_from,
                  (SELECT max(appointment.date) FROM appointments appointment
                    WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'
                  ) AS order_visits_to,
                  (SELECT value #>> '{}' FROM system_settings
                    WHERE key = 'invoice_payment_term_days') AS payment_term_days_setting,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS patient_pid
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           LEFT JOIN quotes successor ON successor.id = q.superseded_by_quote_id
           CROSS JOIN LATERAL (
               SELECT COALESCE(SUM(line.net), 0) AS net,
                      COALESCE(SUM(line.net + ROUND(line.net * line.vat_rate / 100, 2)), 0) AS gross
               FROM (
                   SELECT ROUND(consumption.overage_quantity * consumption.unit_price_net_snapshot, 2) AS net,
                          consumption.vat_rate_snapshot AS vat_rate
                   FROM service_package_consumptions consumption
                   JOIN patient_service_packages patient_package
                     ON patient_package.id = consumption.patient_service_package_id
                   WHERE COALESCE(consumption.order_id, patient_package.order_id) = q.order_id
                     AND consumption.invoice_id IS NULL
                     AND consumption.overage_quantity > 0
                     AND consumption.approval_status = 'approved'
               ) line
           ) open_overage
           LEFT JOIN patients p ON p.id = o.patient_id
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE ($1::text = '%%'
                    OR de_normalize(concat_ws(' ',
                         q.quote_number, o.order_number, q.notes,
                         p.first_name, p.last_name, p.patient_id,
                         l.first_name, l.last_name, l.email, l.phone
                       )) LIKE de_normalize($1))
             AND ($2::uuid IS NULL OR q.order_id = $2)
             AND ($3::uuid IS NULL OR o.patient_id = $3)
             AND ($4::uuid IS NULL OR o.source_lead_id = $4)
             AND ($5::text IS NULL OR q.status = $5)
             AND (
                NOT $6::boolean
                OR (
                    o.patient_id IS NOT NULL
                    AND q.status NOT IN ('rejected', 'expired', 'superseded')
                    AND NOT EXISTS (
                        SELECT 1 FROM invoices final_invoice
                        WHERE final_invoice.quote_id = q.id
                          AND final_invoice.invoice_type = 'final'
                          AND final_invoice.status <> 'cancelled'
                          AND (final_invoice.total_gross <= 0
                               OR final_invoice.credited_amount < final_invoice.total_gross)
                          -- Overage approved after the final invoice still
                          -- goes on an interim invoice of this quote.
                          AND open_overage.gross <= 0
                    )
                )
             )
           ORDER BY q.created_at DESC, q.id DESC
           LIMIT 200"#,
    )
    .bind(search_pattern)
    .bind(query.order_id)
    .bind(query.patient_id)
    .bind(query.lead_id)
    .bind(query.status)
    .bind(query.invoiceable)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let patient_id = row
                    .try_get::<Option<Uuid>, _>("patient_id")
                    .unwrap_or_default();
                let lead_id = row
                    .try_get::<Option<Uuid>, _>("source_lead_id")
                    .unwrap_or_default();
                let subject = if let Some(patient_id) = patient_id {
                    match can_access_patient(&state, &auth, patient_id).await {
                        Ok(true) => access::RecordSubject::Patient(patient_id),
                        Ok(false) => continue,
                        Err(resp) => return resp,
                    }
                } else {
                    if !auth.can(Capability::LeadsView) {
                        continue;
                    }
                    match access::RecordSubject::from_ids(None, lead_id) {
                        Ok(subject) => subject,
                        Err(error) => {
                            tracing::error!(?error, "invalid quote subject in list");
                            return err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Quote has invalid subject",
                            );
                        }
                    }
                };
                let invoiceable = invoiceable_quote_lines(&row);

                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "contract_id": row.try_get::<Option<Uuid>, _>("contract_id").unwrap_or_default(),
                    "patient_id": subject.patient_id(),
                    "lead_id": subject.lead_id(),
                    "patient_name": format!(
                        "{} {}",
                        row.try_get::<String, _>("subject_first_name").unwrap_or_default(),
                        row.try_get::<String, _>("subject_last_name").unwrap_or_default()
                    ).trim().to_string(),
                    "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                    "quote_number": row.try_get::<String, _>("quote_number").unwrap_or_default(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
                    "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
                    "total_gross": decimal_to_string(row.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
                    "valid_until": row.try_get::<Option<NaiveDate>, _>("valid_until").unwrap_or_default().map(|v| v.to_string()),
                    "paid_amount": decimal_to_string(row.try_get::<Decimal, _>("paid_amount").unwrap_or(Decimal::ZERO)),
                    "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "active_invoice_types": row.try_get::<Vec<String>, _>("active_invoice_types").unwrap_or_default(),
                    "final_invoice_credited": row.try_get::<bool, _>("final_invoice_credited").unwrap_or(false),
                    "draft_invoices": row.try_get::<Value, _>("draft_invoices").unwrap_or_else(|_| json!([])),
                    "services_outside_quote": row.try_get::<Value, _>("services_outside_quote").unwrap_or_else(|_| serde_json::json!([])),
                    "open_package_overage_net": decimal_to_string(row.try_get::<Decimal, _>("open_package_overage_net").unwrap_or(Decimal::ZERO)),
                    "open_package_overage_gross": decimal_to_string(row.try_get::<Decimal, _>("open_package_overage_gross").unwrap_or(Decimal::ZERO)),
                    // What released advances still ask for: an interim invoice
                    // leaves this much of the quote (QA 2026-11-01, Z1 N1).
                    "open_advance_rest": decimal_to_string(row.try_get::<Decimal, _>("open_advance_rest").unwrap_or(Decimal::ZERO)),
                    "order_advances_billed": decimal_to_string(row.try_get::<Decimal, _>("order_advances_billed").unwrap_or(Decimal::ZERO)),
                    "supplementary_advance_blocked": row.try_get::<bool, _>("supplementary_advance_blocked").unwrap_or(true),
                    // The order's required prepayment: the default amount of
                    // an advance invoice from this quote.
                    "order_prepayment_required": row.try_get::<bool, _>("prepayment_required").unwrap_or(false),
                    "order_prepayment_amount": row
                        .try_get::<Option<Decimal>, _>("order_prepayment_amount")
                        .unwrap_or_default()
                        .map(decimal_to_string),
                    "order_period_from": row.try_get::<Option<NaiveDate>, _>("order_period_from").unwrap_or_default().map(|v| v.to_string()),
                    "order_period_to": row.try_get::<Option<NaiveDate>, _>("order_period_to").unwrap_or_default().map(|v| v.to_string()),
                    "order_programme_from": row.try_get::<Option<NaiveDate>, _>("order_programme_from").unwrap_or_default().map(|v| v.to_string()),
                    "order_programme_to": row.try_get::<Option<NaiveDate>, _>("order_programme_to").unwrap_or_default().map(|v| v.to_string()),
                    "order_visits_from": row.try_get::<Option<NaiveDate>, _>("order_visits_from").unwrap_or_default().map(|v| v.to_string()),
                    "order_visits_to": row.try_get::<Option<NaiveDate>, _>("order_visits_to").unwrap_or_default().map(|v| v.to_string()),
                    // Due date of a release without one: invoice date + term.
                    "payment_term_days": crate::routes::invoices::payment_term_days_from(
                        row.try_get::<Option<String>, _>("payment_term_days_setting").unwrap_or_default().as_deref(),
                    ),
                    "line_items": invoiceable.0,
                    "delivered_services_outside_quote": invoiceable.1,
                    "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    "internal_note": row.try_get::<Option<String>, _>("internal_note").unwrap_or_default(),
                    "superseded_by_quote_id": row.try_get::<Option<Uuid>, _>("superseded_by_quote_id").unwrap_or_default(),
                    "superseded_by_quote_number": row.try_get::<Option<String>, _>("superseded_by_quote_number").unwrap_or_default(),
                    "superseded_at": row.try_get::<Option<DateTime<Utc>>, _>("superseded_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                }));
            }
            attach_quote_service_days(&state, &mut items).await;
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list quotes");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list quotes")
        }
    }
}

async fn list_order_quotes(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    // The order's quotes answer like the order itself: a caller without
    // access to the order's patient or lead is refused, not served an empty
    // list (QA final-C S3-C3 2026-11-13).
    let order_ctx = match load_order_access_context(&state, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(resp) => return resp,
    };
    let order_subject = match order_ctx.subject() {
        Ok(subject) => subject,
        Err(error) => {
            tracing::error!(?error, order_id = %order_id, "invalid quote order subject");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Order has invalid subject",
            );
        }
    };
    if let Err(resp) = ensure_subject_access(&state, &auth, order_subject).await {
        return resp;
    }

    list_quotes(
        State(state),
        Extension(auth),
        Query(ListQuotesQuery {
            search: None,
            order_id: Some(order_id),
            patient_id: None,
            lead_id: None,
            status: None,
            invoiceable: false,
        }),
    )
    .await
}

async fn create_quote(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<CreateQuoteRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let order_ctx = match load_order_access_context(&state, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(resp) => return resp,
    };

    let order_subject = match order_ctx.subject() {
        Ok(subject) => subject,
        Err(error) => {
            tracing::error!(?error, order_id = %order_id, "invalid quote order subject");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Order has invalid subject",
            );
        }
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, order_subject).await {
        return resp;
    }

    let valid_until = match parse_optional_date(body.valid_until.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if quote_validity_passed(valid_until, crate::app_time::today()) {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "quote_valid_until_past",
            "The quote validity date cannot be in the past",
        );
    }
    let internal_note =
        match crate::routes::invoices::normalize_internal_note(body.internal_note.as_deref()) {
            Ok(value) => value,
            Err(_) => return crate::routes::invoices::internal_note_too_long(),
        };

    create_order_quote(
        &state,
        auth.user_id,
        order_id,
        &order_ctx,
        QuoteCreation {
            valid_until,
            notes: body.notes,
            internal_note,
            requested_line_items: body.line_items,
            only_when_lines_changed: false,
        },
    )
    .await
}

/// What a new quote of an order is made with (`create_quote`, or an order
/// document that prints the quote, [`refresh_order_quote_for_document`]).
struct QuoteCreation {
    valid_until: Option<NaiveDate>,
    notes: Option<String>,
    internal_note: Option<String>,
    requested_line_items: Option<Vec<QuoteLineItemInput>>,
    /// The newest open quote is kept when it already holds the current order
    /// services (204 without a body); a new one takes over its validity date
    /// (when not passed) and its remarks. An order without open services
    /// answers 204 as well: its documents print what they printed before.
    only_when_lines_changed: bool,
}

/// Before an Einzelauftrag or a Kostenvoranschlag of an order prints the
/// order's quote: the newest open quote must hold the order services of now.
/// A new version of an outdated estimate re-printed the old quote and the
/// «Устарел» mark went away although the printed amounts were those of
/// before (QA 2026-11-19 S1: V02 printed 954,25 € for an order of
/// 1.044,69 €, new discount lines missing). A changed order gets a new
/// quote here, as the lead wizard asks for one before its documents.
pub(crate) async fn refresh_order_quote_for_document(
    state: &AppState,
    user_id: Uuid,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    let Some(order_ctx) = load_order_access_context(state, order_id).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };
    let response = create_order_quote(
        state,
        user_id,
        order_id,
        &order_ctx,
        QuoteCreation {
            valid_until: None,
            notes: None,
            internal_note: None,
            requested_line_items: None,
            only_when_lines_changed: true,
        },
    )
    .await;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(response)
    }
}

async fn create_order_quote(
    state: &AppState,
    user_id: Uuid,
    order_id: Uuid,
    order_ctx: &OrderAccessContext,
    request: QuoteCreation,
) -> axum::response::Response {
    let QuoteCreation {
        mut valid_until,
        mut notes,
        mut internal_note,
        requested_line_items,
        only_when_lines_changed,
    } = request;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin quote create transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    };
    // Serialize quote creation and quote validity reopening on the order row
    // itself: `lock_open_order_quotes_tx` locks zero rows when no open quote
    // exists yet (first quote on a lead order, or after expiry/rejection).
    match sqlx::query_scalar::<_, Uuid>("SELECT id FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order for quote creation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    }
    let intake = match sqlx::query_scalar::<_, Uuid>(
        "SELECT order_id FROM order_intakes WHERE order_id=$1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value.is_some(),
        Err(e) => {
            tracing::error!(%e,"lock order intake quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    };
    let repeat_intake = match sqlx::query_scalar::<_, Uuid>(
        "SELECT o.id FROM orders o JOIN leads l ON l.id=o.source_lead_id
         WHERE o.id=$1 AND o.intake_state='draft' AND o.status='active'
           AND l.repeat_patient_id=o.patient_id AND l.converted_patient_id IS NULL
           AND l.failed_outcome_status='none' FOR UPDATE OF o",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value.is_some(),
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to prepare repeat quote",
            );
        }
    };
    // The order of a lead that is no patient yet: the lead wizard asks for a
    // quote before each order document. An unchanged order keeps its quote
    // and its number — a second quote made the Einzelauftrag name
    // KV-…-0001 as its Anlage 1 while the Kostenvoranschlag printed
    // KV-…-0002 (DEV, 2026-11-10).
    let lead_order = match sqlx::query_scalar::<_, Uuid>(
        "SELECT o.id FROM orders o JOIN leads l ON l.id=o.source_lead_id
         WHERE o.id=$1 AND l.converted_patient_id IS NULL",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value.is_some(),
        Err(error) => {
            tracing::error!(%error, %order_id, "load lead order for quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    };
    let intake = intake || repeat_intake || lead_order;
    if let Err(error) = lock_open_order_quotes_tx(&mut tx, order_id).await {
        tracing::error!(%error, %order_id, "lock open order quotes");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
    }
    let persisted_line_items =
        match load_order_quote_lines_tx(&mut tx, order_id, only_when_lines_changed).await {
            Ok(items) if !items.is_empty() => items,
            Ok(_) if only_when_lines_changed => return StatusCode::NO_CONTENT.into_response(),
            Ok(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "No order services available for quote",
                );
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "load canonical order services for quote");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
            }
        };
    if only_when_lines_changed {
        // Read after the open quotes were locked: a concurrent document
        // waits here and then finds the quote the first one made.
        // An order billed in part gets a new quote as well (QA3 A S2-1): it
        // lists the whole order, invoiced services included, and what the
        // invoices of the old quote billed counts per order service.
        let latest = sqlx::query(
            r#"SELECT q.line_items, q.valid_until, q.notes, q.internal_note
               FROM quotes q
               WHERE q.order_id = $1 AND q.status <> 'superseded'
               ORDER BY q.created_at DESC, q.id DESC
               LIMIT 1"#,
        )
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await;
        match latest {
            Ok(Some(latest)) => {
                if latest
                    .try_get::<Value, _>("line_items")
                    .is_ok_and(|stored| quote_lines_match_persisted(&stored, &persisted_line_items))
                {
                    return StatusCode::NO_CONTENT.into_response();
                }
                valid_until = latest
                    .try_get::<Option<NaiveDate>, _>("valid_until")
                    .ok()
                    .flatten()
                    .filter(|date| !quote_validity_passed(Some(*date), crate::app_time::today()));
                notes = latest.try_get::<Option<String>, _>("notes").ok().flatten();
                internal_note = latest
                    .try_get::<Option<String>, _>("internal_note")
                    .ok()
                    .flatten();
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %order_id, "load the order quote a document prints");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
            }
        }
    } else if valid_until.is_none() && notes.is_none() && internal_note.is_none() {
        // A new quote made without remarks — «Создать смету» in the order
        // workspace sends none — keeps the validity date (when not passed)
        // and the remarks of the quote it replaces, as a new version made
        // for an order document does (QA 2026-12-08, T1-16).
        let latest = sqlx::query(
            r#"SELECT q.valid_until, q.notes, q.internal_note
               FROM quotes q
               WHERE q.order_id = $1 AND q.status <> 'superseded'
               ORDER BY q.created_at DESC, q.id DESC
               LIMIT 1"#,
        )
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await;
        match latest {
            Ok(Some(latest)) => {
                valid_until = latest
                    .try_get::<Option<NaiveDate>, _>("valid_until")
                    .ok()
                    .flatten()
                    .filter(|date| !quote_validity_passed(Some(*date), crate::app_time::today()));
                notes = latest.try_get::<Option<String>, _>("notes").ok().flatten();
                internal_note = latest
                    .try_get::<Option<String>, _>("internal_note")
                    .ok()
                    .flatten();
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %order_id, "load the remarks of the replaced quote");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
            }
        }
    }
    if let Some(items) = requested_line_items
        .as_ref()
        .filter(|items| !items.is_empty())
    {
        let requested = match normalize_custom_line_items(items) {
            Ok(items) => items,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
        let compare_tax_profiles = requested.iter().any(|item| item.tax_profile_id.is_some());
        if normalized_quote_line_signatures(&requested, compare_tax_profiles)
            != normalized_quote_line_signatures(&persisted_line_items, compare_tax_profiles)
        {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_outdated",
                "Quote lines do not match the current order services",
            );
        }
    };
    // Persist only the canonical order snapshot. Client-supplied lines are a
    // concurrency guard, not a second commercial source of truth.
    let line_items = persisted_line_items;

    // The newest quote already says the same: it is returned (200) instead
    // of a new number with identical content. Any open quote of a lead
    // order; else a draft no invoice refers to, with the same internal note
    // as well — repeated «Создать смету» made identical versions, two clicks
    // 60 ms apart two quotes (QA 2026-12-08, T1-19).
    let replay = sqlx::query_scalar::<_,Value>("SELECT to_jsonb(q) FROM quotes q WHERE order_id=$1 AND line_items=$2
        AND valid_until IS NOT DISTINCT FROM $3 AND notes IS NOT DISTINCT FROM $4
        AND q.id=(SELECT latest.id FROM quotes latest WHERE latest.order_id=$1 AND latest.status<>'superseded' ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
        AND status NOT IN ('rejected','expired','superseded')
        AND ($5 OR (q.status='draft' AND q.internal_note IS NOT DISTINCT FROM $6
                    AND NOT EXISTS (SELECT 1 FROM invoices i WHERE i.quote_id=q.id)))
        ORDER BY created_at DESC,id DESC LIMIT 1")
        .bind(order_id).bind(serde_json::to_value(&line_items).unwrap_or_default()).bind(valid_until).bind(&notes)
        .bind(intake).bind(&internal_note)
        .fetch_optional(&mut *tx).await;
    match replay {
        Ok(Some(value)) => return Json(value).into_response(),
        Ok(None) => {}
        Err(e) => {
            tracing::error!(%e,"find prepared quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    }

    // The estimate the client accepted by signature still says what the order
    // holds: a new, unaccepted quote must not close it (release QA
    // 2026-11-11: «Новое предложение» replaced the estimate signed by scan).
    // The accepted quote is returned instead; to replace it on purpose, staff
    // reject it first. Changed services make a new quote as before.
    match sqlx::query(
        r#"SELECT to_jsonb(q) AS quote, q.status, q.line_items
           FROM quotes q
           WHERE q.order_id = $1 AND q.status <> 'superseded'
           ORDER BY q.created_at DESC, q.id DESC
           LIMIT 1"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(current))
            if current
                .try_get::<String, _>("status")
                .is_ok_and(|status| status == "accepted")
                && current
                    .try_get::<Value, _>("line_items")
                    .is_ok_and(|stored| quote_lines_match_persisted(&stored, &line_items)) =>
        {
            return match current.try_get::<Value, _>("quote") {
                Ok(value) => Json(value).into_response(),
                Err(error) => {
                    tracing::error!(%error, %order_id, "read accepted quote");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote")
                }
            };
        }
        Ok(_) => {}
        Err(error) => {
            tracing::error!(%error, %order_id, "find accepted quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    }

    let totals = compute_quote_totals(&line_items);
    // Cash belongs to the quote whose invoices received it (read from the
    // journals by `quote_recorded_cash_paid`); a new quote has none yet. The
    // order's cash on a new quote made it look paid while the invoiced
    // quote looked unpaid (QA D-23).
    let (carried_paid_amount, carried_paid_at): (Decimal, Option<DateTime<Utc>>) =
        (Decimal::ZERO, None);
    let seq: i64 = match sqlx::query_scalar("SELECT nextval('quote_number_seq')")
        .fetch_one(&mut *tx)
        .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "quote sequence");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    };

    let quote_number = gen_quote_number(seq);
    let line_items_value = match serde_json::to_value(&line_items) {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "serialize quote line items");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    };

    let row = match sqlx::query(
        r#"INSERT INTO quotes (
                order_id, quote_number, total_net, total_vat, total_gross,
                valid_until, paid_amount, paid_at, line_items, notes, created_by,
                internal_note
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12
           )
           RETURNING id, created_at, updated_at"#,
    )
    .bind(order_id)
    .bind(quote_number.clone())
    .bind(totals.total_net)
    .bind(totals.total_vat)
    .bind(totals.total_gross)
    .bind(valid_until)
    .bind(carried_paid_amount)
    .bind(carried_paid_at)
    .bind(line_items_value.clone())
    .bind(notes.clone())
    .bind(user_id)
    .bind(&internal_note)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, "create quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    };

    let quote_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
    let snapshot = QuoteVersionSnapshotInput {
        quote_id,
        order_id,
        quote_number: quote_number.clone(),
        status: "draft".to_string(),
        total_net: totals.total_net,
        total_vat: totals.total_vat,
        total_gross: totals.total_gross,
        valid_until,
        paid_amount: carried_paid_amount,
        paid_at: carried_paid_at,
        line_items: line_items_value,
        notes: notes.clone(),
        change_reason: Some("initial_snapshot".to_string()),
        created_by: Some(user_id),
    };

    if let Err(e) = insert_quote_version_snapshot(&mut tx, &snapshot).await {
        tracing::error!(error = %e, quote_id = %quote_id, "insert initial quote version snapshot");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist quote version",
        );
    }

    // A quote covers the services not invoiced yet; a follow-up quote for an
    // extra service therefore covers only that service. The order estimate
    // is the whole order (every service that is not cancelled, invoiced ones
    // included), and the required prepayment is checked against it — never
    // against a follow-up quote alone (QA D3-06: a 226,10 € extra service was
    // refused next to a 300 € prepayment, and the order estimate was
    // overwritten with the follow-up quote's total).
    let updated_order = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE orders
           SET total_estimated = COALESCE(order_service_total_gross(id), $2)
           WHERE id = $1
             AND (prepayment_amount IS NULL
                  OR prepayment_amount <= COALESCE(order_service_total_gross(id), $2))
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(totals.total_gross)
    .fetch_optional(&mut *tx)
    .await;
    match updated_order {
        Ok(Some(_)) => {}
        Ok(None) => {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "prepayment_exceeds_quote_total",
                "prepayment_amount cannot exceed the order total",
            );
        }
        Err(error) => {
            tracing::error!(%error, %order_id, "update order total_estimated from quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    }

    let superseded =
        match supersede_open_order_quotes_tx(&mut tx, order_id, quote_id, user_id).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(%error, %quote_id, %order_id, "supersede older order quotes");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
            }
        };

    // TODO(audit-migrate): transactional — coupled to quote creation and to
    // closing the order's older quotes via `.execute(&mut *tx)`. Migration
    // would break rollback semantics. One statement writes the creation row
    // and one `supersede_quote` row per closed quote.
    if let Err(e) = sqlx::query(
        r#"INSERT INTO audit_log (user_id, action, entity_type, entity_id, old_value, new_value, context)
           SELECT $1, 'create_quote', 'quote', $2, NULL::jsonb, NULL::jsonb, $3
           UNION ALL
           SELECT $1, 'supersede_quote', 'quote', superseded.id,
                  jsonb_build_object('status', superseded.previous_status),
                  jsonb_build_object('status', 'superseded', 'superseded_by_quote_id', $2::uuid),
                  jsonb_build_object(
                      'quote_number', superseded.quote_number,
                      'superseded_by_quote_number', $4::text,
                      'order_id', $5::uuid,
                      'order_number', $6::text
                  )
           FROM jsonb_to_recordset($7::jsonb)
                AS superseded(id uuid, quote_number text, previous_status text)"#,
    )
    .bind(user_id)
    .bind(quote_id)
    .bind(serde_json::json!({
        "quote_number": quote_number,
        "order_id": order_id,
        "order_number": order_ctx.order_number,
        "total_gross": decimal_to_string(totals.total_gross),
        "superseded_quote_ids": superseded.iter().map(|quote| quote.id).collect::<Vec<_>>(),
    }))
    .bind(&quote_number)
    .bind(order_id)
    .bind(&order_ctx.order_number)
    .bind(Value::Array(
        superseded.iter().map(SupersededQuote::audit_json).collect(),
    ))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, quote_id = %quote_id, "audit quote creation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, quote_id = %quote_id, "commit quote create transaction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
    }

    crate::realtime::publish_quote_event(
        state,
        Some(user_id),
        "quote.created",
        quote_id,
        serde_json::json!({
            "quote_number": quote_number.clone(),
            "order_id": order_id,
            "order_number": order_ctx.order_number.clone(),
            "patient_id": order_ctx.patient_id,
            "lead_id": order_ctx.lead_id,
            "status": "draft",
            "total_gross": decimal_to_string(totals.total_gross),
            "paid_amount": decimal_to_string(carried_paid_amount),
            "superseded_quote_ids": superseded.iter().map(|quote| quote.id).collect::<Vec<_>>(),
        }),
    )
    .await;
    for closed in &superseded {
        crate::realtime::publish_quote_event(
            state,
            Some(user_id),
            "quote.status_changed",
            closed.id,
            serde_json::json!({
                "status": "superseded",
                "previous_status": closed.previous_status,
                "order_id": order_id,
                "superseded_by_quote_id": quote_id,
                "superseded_by_quote_number": quote_number.clone(),
            }),
        )
        .await;
    }

    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": quote_id,
            "quote_number": quote_number,
            "order_id": order_id,
            "contract_id": order_ctx.contract_id,
            "patient_id": order_ctx.patient_id,
            "lead_id": order_ctx.lead_id,
            "status": "draft",
            "total_net": decimal_to_string(totals.total_net),
            "total_vat": decimal_to_string(totals.total_vat),
            "total_gross": decimal_to_string(totals.total_gross),
            "valid_until": valid_until.map(|v| v.to_string()),
            "paid_amount": decimal_to_string(carried_paid_amount),
            "paid_at": carried_paid_at.map(|value| value.to_rfc3339()),
            "line_items": line_items,
            "notes": notes,
            "internal_note": internal_note,
            "version_count": 1,
            "current_version_number": 1,
            "superseded_by_quote_id": Value::Null,
            "superseded_by_quote_number": Value::Null,
            "superseded_at": Value::Null,
            "superseded_quotes": superseded
                .iter()
                .map(|quote| json!({ "id": quote.id, "quote_number": quote.quote_number }))
                .collect::<Vec<_>>(),
            "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        })),
    )
        .into_response()
}

async fn get_quote(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match load_quote_detail(&state, quote_id, &auth).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => resp,
    }
}

async fn delete_quote(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let subject = match load_quote_subject(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_subject_write_access(&state, &auth, subject).await {
        return response;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %quote_id, "begin quote deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    let quote = match sqlx::query(
        r#"SELECT q.order_id, q.quote_number, q.status, q.created_by, o.patient_id
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.id = $1
           FOR UPDATE OF q"#,
    )
    .bind(quote_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(error) => {
            tracing::error!(%error, %quote_id, "lock quote for deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    let status = quote.try_get::<String, _>("status").unwrap_or_default();
    if !matches!(status.as_str(), "draft" | "rejected" | "expired") {
        return err(
            StatusCode::CONFLICT,
            "Only draft, rejected, or expired quotes can be deleted",
        );
    }
    let was_ever_accepted = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM quote_versions WHERE quote_id = $1 AND status = 'accepted')",
    )
    .bind(quote_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %quote_id, "check accepted quote versions before deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    if was_ever_accepted {
        return err(
            StatusCode::CONFLICT,
            "A quote that was accepted cannot be deleted",
        );
    }
    let has_invoices = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM invoices WHERE quote_id = $1)",
    )
    .bind(quote_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %quote_id, "check quote invoices before deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    if has_invoices {
        return err(
            StatusCode::CONFLICT,
            "A quote with linked invoices cannot be deleted",
        );
    }
    // The quote that closed earlier quotes is part of their history.
    let replaced_quotes = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM quotes WHERE superseded_by_quote_id = $1)",
    )
    .bind(quote_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %quote_id, "check superseded quotes before deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    if replaced_quotes {
        return err(
            StatusCode::CONFLICT,
            "A quote that replaced earlier quotes cannot be deleted; reject it instead",
        );
    }

    let order_id = quote.try_get::<Uuid, _>("order_id").unwrap_or_default();
    let quote_number = quote
        .try_get::<String, _>("quote_number")
        .unwrap_or_default();
    let quote_created_by = quote
        .try_get::<Option<Uuid>, _>("created_by")
        .unwrap_or_default();
    let quote_patient_id = quote
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();

    if let Err(error) = sqlx::query("DELETE FROM quotes WHERE id = $1")
        .bind(quote_id)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(%error, %quote_id, "delete quote");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "delete_quote",
            Some(auth.user_id),
            "quote",
            Some(quote_id),
            json!({
                "order_id": order_id,
                "quote_number": quote_number,
                "status": status,
            }),
        ),
    )
    .await
    {
        tracing::error!(%error, %quote_id, "audit quote deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %quote_id, "commit quote deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
    }

    crate::realtime::publish_deleted_quote_event(
        &state,
        Some(auth.user_id),
        quote_id,
        quote_patient_id,
        quote_created_by,
        json!({ "order_id": order_id }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

async fn list_quote_versions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let subject = match load_quote_subject(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_subject_access(&state, &auth, subject).await {
        return resp;
    }

    match sqlx::query(
        r#"SELECT qv.id, qv.version_number, qv.order_id, qv.quote_number, qv.status,
                  qv.total_net, qv.total_vat, qv.total_gross, qv.valid_until, qv.paid_amount,
                  qv.paid_at, qv.line_items, qv.notes, qv.change_reason, qv.created_at,
                  COALESCE(u.name, 'System') AS created_by_name,
                  COALESCE(u.role, 'system') AS created_by_role
           FROM quote_versions qv
           LEFT JOIN users u ON u.id = qv.created_by
           WHERE qv.quote_id = $1
           ORDER BY qv.version_number DESC, qv.created_at DESC"#,
    )
    .bind(quote_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    let line_items = row
                        .try_get::<Value, _>("line_items")
                        .unwrap_or_else(|_| serde_json::json!([]));
                    let line_item_count = line_items.as_array().map(|items| items.len()).unwrap_or(0);
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "quote_id": quote_id,
                        "version_number": row.try_get::<i32, _>("version_number").unwrap_or(0),
                        "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                        "quote_number": row.try_get::<String, _>("quote_number").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
                        "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
                        "total_gross": decimal_to_string(row.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
                        "valid_until": row.try_get::<Option<NaiveDate>, _>("valid_until").unwrap_or_default().map(|v| v.to_string()),
                        "paid_amount": decimal_to_string(row.try_get::<Decimal, _>("paid_amount").unwrap_or(Decimal::ZERO)),
                        "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                        "change_reason": row.try_get::<Option<String>, _>("change_reason").unwrap_or_default(),
                        "line_items": line_items,
                        "line_item_count": line_item_count,
                        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                        "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
                        "created_by_role": row.try_get::<String, _>("created_by_role").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, quote_id = %quote_id, "list quote versions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list quote versions",
            )
        }
    }
}

async fn update_quote_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    Json(body): Json<UpdateQuoteStatusRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    // `superseded` is set only when a newer quote of the order is created.
    if !is_valid_quote_status(&body.status) || body.status == "superseded" {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    if body.paid_amount.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Record payments through the released invoice payment journal",
        );
    }

    let subject = match load_quote_subject(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin quote status update transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };

    let quote_context = match sqlx::query(
        r#"SELECT q.order_id, q.status, q.total_gross, q.paid_amount, q.line_items,
                  COALESCE(order_service_total_gross(o.id), o.total_estimated) AS total_estimated,
                  q.valid_until, q.quote_number,
                  o.status AS order_status,
                  EXISTS (
                      SELECT 1 FROM quotes other
                      WHERE other.order_id = q.order_id
                        AND other.id <> q.id
                        AND other.status IN ('draft', 'sent', 'accepted')
                  ) AS other_quote_open
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.id = $1
           FOR UPDATE OF q, o"#,
    )
    .bind(quote_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(error) => {
            tracing::error!(%error, %quote_id, "lock quote commercial context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let previous_status = quote_context
        .try_get::<String, _>("status")
        .unwrap_or_default();
    if previous_status == "superseded" {
        return coded_err(
            StatusCode::CONFLICT,
            "quote_superseded",
            "A superseded quote is closed; use the quote that replaced it",
        );
    }
    if previous_status == "accepted" && body.status != "accepted" {
        return coded_err(
            StatusCode::CONFLICT,
            "quote_accepted_locked",
            "An accepted quote is binding and cannot be reverted; create a new quote version instead",
        );
    }
    // An expired quote is no longer an offer: it cannot be accepted, and a
    // quote whose validity date has passed cannot be accepted or reopened
    // (the expiry scheduler would close it again). A new quote is created.
    let valid_until = quote_context
        .try_get::<Option<NaiveDate>, _>("valid_until")
        .unwrap_or_default();
    let validity_passed = quote_validity_passed(valid_until, crate::app_time::today());
    let expired_on = valid_until
        .map(|date| date.format("%d.%m.%Y").to_string())
        .unwrap_or_default();
    if body.status == "accepted" && previous_status == "expired" {
        return err(
            StatusCode::CONFLICT,
            "The quote has expired and cannot be accepted; create a new quote",
        );
    }
    if validity_passed
        && body.status != previous_status
        && matches!(body.status.as_str(), "draft" | "sent" | "accepted")
    {
        return err(
            StatusCode::CONFLICT,
            &format!("The quote was valid until {expired_on}; create a new quote"),
        );
    }
    // Reopening a closed (rejected or expired) quote must not undo what closed
    // it: a cancelled order bills nothing more from its quotes, and an order
    // keeps one open quote (a new quote closes the older ones).
    let reopens = matches!(previous_status.as_str(), "rejected" | "expired")
        && matches!(body.status.as_str(), "draft" | "sent" | "accepted");
    if reopens {
        if quote_context
            .try_get::<String, _>("order_status")
            .is_ok_and(|status| status == "cancelled")
        {
            return err(
                StatusCode::CONFLICT,
                "The order is cancelled; its closed quotes cannot be reopened",
            );
        }
        if quote_context
            .try_get::<bool, _>("other_quote_open")
            .unwrap_or(false)
        {
            return err(
                StatusCode::CONFLICT,
                "Another quote of this order is open; reopen is not possible",
            );
        }
    }
    let order_id = quote_context
        .try_get::<Uuid, _>("order_id")
        .unwrap_or_default();
    let quote_total = quote_context
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    if body.status == "accepted" {
        let stored_for_match = quote_context
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| json!([]));
        let persisted_line_items = match matching_order_quote_lines_tx(
            &mut tx,
            order_id,
            &stored_for_match,
        )
        .await
        {
            Ok(items) if !items.is_empty() => items,
            Ok(_) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "quote_without_services",
                    "Quote cannot be accepted without current order services",
                );
            }
            Err(error) => {
                tracing::error!(%error, %quote_id, %order_id, "load current order services before quote acceptance");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
            }
        };
        let stored_line_items = quote_context
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| json!([]));
        let current_total = compute_quote_totals(&persisted_line_items).total_gross;
        // The quote covers the services not invoiced yet; the order total
        // also holds the invoiced ones, so a follow-up quote is part of it
        // (QA D3-06), never equal to it.
        let order_total = quote_context
            .try_get::<Option<Decimal>, _>("total_estimated")
            .unwrap_or_default();
        if !quote_lines_match_persisted(&stored_line_items, &persisted_line_items)
            || quote_total != current_total
            || order_total.is_none_or(|total| total < current_total)
        {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_outdated",
                "Quote no longer matches the current order services",
            );
        }
        // QA 2026-10-25: the estimate the client confirms is the generated
        // Kostenvoranschlag; one made before the last change of the order's
        // services, period or prepayment terms shows terms the order no
        // longer has (`document_terms_current`, the rule of the paper
        // signature).
        let newest_estimate = match newest_estimate_document_tx(&mut tx, order_id).await {
            Ok(document) => document,
            Err(error) => {
                tracing::error!(%error, %quote_id, %order_id, "check estimate document before quote acceptance");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
            }
        };
        if matches!(newest_estimate, Some((_, Some(false), _))) {
            return coded_err(
                StatusCode::CONFLICT,
                "estimate_document_outdated",
                "The cost estimate document is outdated; generate a new version first",
            );
        }
        // Owner decision 2026-11-11: an estimate is confirmed by the client's
        // signature on it — electronic, or on paper with the scan — never by
        // a click alone. The signature accepts the quote by itself
        // (`accept_quote_of_signed_estimate_tx`); this route stays for a
        // quote made anew for a signed, still current estimate.
        // The signed document must be the one generated for this quote: a
        // quote made after it carries another number and is signed anew
        // (release QA 2026-11-11).
        let quote_number = quote_context
            .try_get::<String, _>("quote_number")
            .unwrap_or_default();
        if !matches!(&newest_estimate, Some((true, _, printed)) if estimate_names_quote(printed.as_deref(), &quote_number))
        {
            return coded_err(
                StatusCode::CONFLICT,
                "estimate_signature_required",
                "The cost estimate is accepted by its signature: sign it electronically or upload the scan of the signed copy",
            );
        }
    }

    let updated_row = match sqlx::query(
        r#"UPDATE quotes
           SET status = $2,
               notes = COALESCE($3, notes)
           WHERE id = $1
           RETURNING order_id, quote_number, status, total_net, total_vat, total_gross,
                     valid_until, quote_recorded_cash_paid(id) AS paid_amount, quote_recorded_cash_received_at(id) AS paid_at, line_items, notes"#,
    )
    .bind(quote_id)
    .bind(body.status.clone())
    .bind(body.notes.clone())
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(e) => {
            tracing::error!(error = %e, quote_id = %quote_id, "update quote status");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };

    let snapshot = QuoteVersionSnapshotInput {
        quote_id,
        order_id: updated_row
            .try_get::<Uuid, _>("order_id")
            .unwrap_or_default(),
        quote_number: updated_row
            .try_get::<String, _>("quote_number")
            .unwrap_or_default(),
        status: updated_row
            .try_get::<String, _>("status")
            .unwrap_or_default(),
        total_net: updated_row
            .try_get::<Decimal, _>("total_net")
            .unwrap_or(Decimal::ZERO),
        total_vat: updated_row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: updated_row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        valid_until: updated_row
            .try_get::<Option<NaiveDate>, _>("valid_until")
            .unwrap_or_default(),
        paid_amount: updated_row
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO),
        paid_at: updated_row
            .try_get::<Option<DateTime<Utc>>, _>("paid_at")
            .unwrap_or_default(),
        line_items: updated_row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
        notes: updated_row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default(),
        change_reason: Some("status_update".to_string()),
        created_by: Some(auth.user_id),
    };

    if let Err(e) = insert_quote_version_snapshot(&mut tx, &snapshot).await {
        tracing::error!(error = %e, quote_id = %quote_id, "insert quote version snapshot");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist quote version",
        );
    }

    // TODO(audit-migrate): transactional — coupled to quote status update.
    if let Err(e) = sqlx::query(
        "INSERT INTO audit_log (user_id, action, entity_type, entity_id, context) VALUES ($1, $2, 'quote', $3, $4)",
    )
    .bind(auth.user_id)
    .bind("update_quote_status")
    .bind(quote_id)
    .bind(serde_json::json!({
        "previous_status": previous_status,
        "status": body.status,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, quote_id = %quote_id, "audit quote status update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, quote_id = %quote_id, "commit quote status update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }

    crate::realtime::publish_quote_event(
        &state,
        Some(auth.user_id),
        "quote.status_changed",
        quote_id,
        serde_json::json!({
        "status": body.status,
        }),
    )
    .await;

    match load_quote_detail(&state, quote_id, &auth).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => resp,
    }
}

/// Staff-only internal note of a quote (`POST /quotes/{id}/internal-note`).
/// It is not part of the cost estimate the patient receives, so it is
/// editable in every status (also superseded, expired or accepted quotes) and
/// writes no quote version; the old and new text are audited in the same
/// transaction.
async fn update_quote_internal_note(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    Json(body): Json<UpdateQuoteInternalNoteRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let internal_note =
        match crate::routes::invoices::normalize_internal_note(body.internal_note.as_deref()) {
            Ok(value) => value,
            Err(_) => return crate::routes::invoices::internal_note_too_long(),
        };
    let subject = match load_quote_subject(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %quote_id, "begin quote internal note update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let current = match sqlx::query(
        "SELECT quote_number, order_id, internal_note FROM quotes WHERE id = $1 FOR UPDATE",
    )
    .bind(quote_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(error) => {
            tracing::error!(%error, %quote_id, "lock quote for internal note");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let previous = current
        .try_get::<Option<String>, _>("internal_note")
        .unwrap_or_default();
    if previous != internal_note {
        if let Err(error) = sqlx::query("UPDATE quotes SET internal_note = $2 WHERE id = $1")
            .bind(quote_id)
            .bind(&internal_note)
            .execute(&mut *tx)
            .await
        {
            tracing::error!(%error, %quote_id, "update quote internal note");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
        let event = audit::AuditEvent {
            user_id: Some(auth.user_id),
            action: "update_quote_internal_note".to_string(),
            entity_type: "quote".to_string(),
            entity_id: Some(quote_id),
            context: json!({
                "quote_number": current.try_get::<String, _>("quote_number").unwrap_or_default(),
                "order_id": current.try_get::<Uuid, _>("order_id").unwrap_or_default(),
            }),
            old_value: Some(json!({ "internal_note": previous })),
            new_value: Some(json!({ "internal_note": internal_note })),
            ip_hash: None,
        };
        if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
            tracing::error!(%error, %quote_id, "audit quote internal note");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %quote_id, "commit quote internal note");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }

    match load_quote_detail(&state, quote_id, &auth).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => resp,
    }
}

#[derive(Deserialize)]
struct ExtendEstimateQuoteValidityRequest {
    valid_until: Option<String>,
}

/// «Продлить срок до …» of a Kostenvoranschlag whose validity is its quote's
/// (QA 2026-11-16 S2-1): the quote the estimate prints (order + printed
/// number, the rule of the validity prefill) gets the new `valid_until` with
/// a version snapshot and an audit row in one transaction, like every other
/// quote change; an expired quote is open again with the status it had.
/// Staff then make the estimate's new version, which takes the new date.
/// The same date again changes nothing and answers 200, so a failed second
/// step can be retried.
async fn extend_estimate_quote_validity(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(document_id): Path<Uuid>,
    Json(body): Json<ExtendEstimateQuoteValidityRequest>,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let valid_until = match parse_optional_date(body.valid_until.as_deref()) {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "valid_until is required"),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if quote_validity_passed(Some(valid_until), crate::app_time::today()) {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "quote_valid_until_past",
            "The quote validity date cannot be in the past",
        );
    }
    let document = match sqlx::query_as::<
        _,
        (Option<Uuid>, Option<String>, Option<String>, String, bool),
    >(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.order_id, d.generated_template_id, {ESTIMATE_QUOTE_NUMBER}, d.status,
                      EXISTS (SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id)
               FROM documents d
               WHERE d.id = $1"#
    )))
    .bind(document_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(error) => {
            tracing::error!(%error, %document_id, "load estimate for quote validity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let (order_id, template_id, quote_number, document_status, replaced) = document;
    let (Some(order_id), Some("order_cost_estimate"), Some(quote_number)) =
        (order_id, template_id.as_deref(), quote_number)
    else {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "estimate_without_quote",
            "Only a cost estimate made for a quote takes its validity from the quote",
        );
    };
    if replaced || document_status == "archived" {
        return coded_err(
            StatusCode::CONFLICT,
            "document_not_current",
            "The document is no longer the current version",
        );
    }
    let order_ctx = match load_order_access_context(&state, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(resp) => return resp,
    };
    let subject = match order_ctx.subject() {
        Ok(subject) => subject,
        Err(error) => {
            tracing::error!(?error, %order_id, "invalid quote order subject");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Order has invalid subject",
            );
        }
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %document_id, "begin quote validity update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    // Serialize against concurrent quote creation on the same order before
    // locking open quotes (an expired quote is not locked by
    // `lock_open_order_quotes_tx`).
    match sqlx::query_scalar::<_, Uuid>("SELECT id FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order for quote validity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    }
    // Only the order's current quote (the one a new version of the estimate
    // prints) is redated: an older one stays closed, and the new version of
    // the estimate simply takes the current quote and its date.
    if let Err(error) = lock_open_order_quotes_tx(&mut tx, order_id).await {
        tracing::error!(%error, %order_id, "lock order quotes for validity");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }
    let quote = match sqlx::query(
        r#"SELECT q.id, q.status, q.valid_until, q.quote_number, o.status AS order_status
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.order_id = $1 AND q.status <> 'superseded'
           ORDER BY q.created_at DESC, q.id DESC
           LIMIT 1
           FOR UPDATE OF q"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock quote for validity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    if quote
        .try_get::<String, _>("order_status")
        .unwrap_or_default()
        == "cancelled"
    {
        return coded_err(
            StatusCode::CONFLICT,
            "order_cancelled",
            "Cannot extend quote validity on a cancelled order",
        );
    }
    if quote
        .try_get::<String, _>("quote_number")
        .unwrap_or_default()
        != quote_number
    {
        return coded_err(
            StatusCode::CONFLICT,
            "estimate_quote_not_current",
            "The estimate prints an earlier quote; its new version takes the current one",
        );
    }
    let quote_id = quote.try_get::<Uuid, _>("id").unwrap_or_default();
    let previous_status = quote.try_get::<String, _>("status").unwrap_or_default();
    let previous_valid_until = quote
        .try_get::<Option<NaiveDate>, _>("valid_until")
        .unwrap_or_default();
    match previous_status.as_str() {
        "superseded" => {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_superseded",
                "A superseded quote is closed; use the quote that replaced it",
            );
        }
        "rejected" => {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_rejected",
                "A rejected quote is closed; create a new quote",
            );
        }
        "accepted" => {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_accepted_locked",
                "An accepted quote's validity cannot be changed",
            );
        }
        _ => {}
    }
    if previous_valid_until == Some(valid_until) && previous_status != "expired" {
        drop(tx);
        return match load_quote_detail(&state, quote_id, &auth).await {
            Ok(Some(value)) => Json(value).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
            Err(resp) => resp,
        };
    }
    // An expired offer is open again with the status it had before.
    let status = if previous_status == "expired" {
        match sqlx::query_scalar::<_, String>(
            r#"SELECT status FROM quote_versions
               WHERE quote_id = $1 AND status IN ('draft', 'sent')
               ORDER BY version_number DESC
               LIMIT 1"#,
        )
        .bind(quote_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(value) => value.unwrap_or_else(|| "sent".to_string()),
            Err(error) => {
                tracing::error!(%error, %quote_id, "load status before expiry");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
            }
        }
    } else {
        previous_status.clone()
    };
    let row = match sqlx::query(
        r#"UPDATE quotes SET valid_until = $2, status = $3
           WHERE id = $1
           RETURNING order_id, quote_number, total_net, total_vat, total_gross,
                     quote_recorded_cash_paid(id) AS paid_amount,
                     quote_recorded_cash_received_at(id) AS paid_at,
                     line_items, notes"#,
    )
    .bind(quote_id)
    .bind(valid_until)
    .bind(&status)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(%error, %quote_id, "update quote validity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let snapshot = QuoteVersionSnapshotInput {
        quote_id,
        order_id,
        quote_number: quote_number.clone(),
        status: status.clone(),
        total_net: row.try_get::<Decimal, _>("total_net").unwrap_or_default(),
        total_vat: row.try_get::<Decimal, _>("total_vat").unwrap_or_default(),
        total_gross: row.try_get::<Decimal, _>("total_gross").unwrap_or_default(),
        valid_until: Some(valid_until),
        paid_amount: row
            .try_get::<Option<Decimal>, _>("paid_amount")
            .unwrap_or_default()
            .unwrap_or(Decimal::ZERO),
        paid_at: row
            .try_get::<Option<DateTime<Utc>>, _>("paid_at")
            .unwrap_or_default(),
        line_items: row.try_get::<Value, _>("line_items").unwrap_or_default(),
        notes: row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default(),
        change_reason: Some("valid_until_extended".to_string()),
        created_by: Some(auth.user_id),
    };
    if let Err(error) = insert_quote_version_snapshot(&mut tx, &snapshot).await {
        tracing::error!(%error, %quote_id, "snapshot quote validity");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist quote version",
        );
    }
    let event = audit::AuditEvent {
        user_id: Some(auth.user_id),
        action: "update_quote_valid_until".to_string(),
        entity_type: "quote".to_string(),
        entity_id: Some(quote_id),
        context: json!({
            "quote_number": quote_number,
            "order_id": order_id,
            "order_number": order_ctx.order_number,
            "document_id": document_id,
        }),
        old_value: Some(json!({
            "valid_until": previous_valid_until.map(|date| date.to_string()),
            "status": previous_status,
        })),
        new_value: Some(json!({
            "valid_until": valid_until.to_string(),
            "status": status,
        })),
        ip_hash: None,
    };
    if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
        tracing::error!(%error, %quote_id, "audit quote validity");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %quote_id, "commit quote validity");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }
    if status != previous_status {
        crate::realtime::publish_quote_event(
            &state,
            Some(auth.user_id),
            "quote.status_changed",
            quote_id,
            json!({
                "status": status,
                "previous_status": previous_status,
                "order_id": order_id,
                "reason": "valid_until_extended",
            }),
        )
        .await;
    }

    match load_quote_detail(&state, quote_id, &auth).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => resp,
    }
}

#[cfg(test)]
mod priceless_catalog_tests {
    use super::{priceless_agency_service, reads_agency_catalog_without_prices};
    use gmed_domain::role::Role;
    use serde_json::json;

    #[test]
    fn the_concierge_reads_agency_services_without_any_price() {
        assert!(reads_agency_catalog_without_prices(Role::Concierge));
        assert!(!reads_agency_catalog_without_prices(Role::Interpreter));
        let full = json!({
            "id": "a",
            "service_key": "transfer",
            "service_name": "Transfer",
            "name_ru": "Трансфер",
            "unit_label": "trip",
            "is_active": true,
            "unit_price": "89.5",
            "currency": "EUR",
            "vat_rate": "19",
            "valid_from": "2026-01-01",
            "valid_to": null,
            "usage_count": 3,
            "due_in_full_on_termination": true,
            "price_versions": [{ "unit_price": "80" }],
        });
        let view = priceless_agency_service(&full);
        let keys = view.as_object().unwrap();
        assert_eq!(view["service_name"], "Transfer");
        assert_eq!(view["name_ru"], "Трансфер");
        assert_eq!(view["unit_label"], "trip");
        for hidden in [
            "unit_price",
            "currency",
            "vat_rate",
            "valid_from",
            "valid_to",
            "usage_count",
            "due_in_full_on_termination",
            "price_versions",
        ] {
            assert!(!keys.contains_key(hidden), "{hidden}");
        }
    }

    #[test]
    fn agency_service_key_update_distinguishes_keep_clear_and_set() {
        use super::{AgencyServiceKeyUpdate, parse_agency_service_key_update};

        assert_eq!(
            parse_agency_service_key_update(None),
            Ok(AgencyServiceKeyUpdate::Keep)
        );
        assert_eq!(
            parse_agency_service_key_update(Some("   ")),
            Ok(AgencyServiceKeyUpdate::ClearToGenerated)
        );
        assert_eq!(
            parse_agency_service_key_update(Some(" Interpreter_Hours ")),
            Ok(AgencyServiceKeyUpdate::Set("interpreter_hours".to_string()))
        );
        assert!(parse_agency_service_key_update(Some("bad key!")).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::{
        QuoteLineItemInput, compute_quote_totals, contract_number_on, normalize_custom_line_items,
        patient_contract_status, quote_lines_match_persisted, quote_number_on,
    };
    use chrono::{TimeZone, Utc};
    use rust_decimal::Decimal;
    use serde_json::json;

    #[test]
    fn contract_and_quote_numbers_carry_the_german_date() {
        // 22:30 UTC on 27.09. is 00:30 on 28.09. in Berlin (summer time).
        let late_evening_utc = Utc.with_ymd_and_hms(2026, 9, 27, 22, 30, 0).unwrap();
        let berlin = crate::app_time::date_of(late_evening_utc);
        assert_eq!(contract_number_on(berlin, 7), "FC-20260928-0007");
        assert_eq!(quote_number_on(berlin, 12), "KV-20260928-0012");
        // Winter time: 23:30 UTC on 31.12. is New Year in Berlin.
        let new_year =
            crate::app_time::date_of(Utc.with_ymd_and_hms(2026, 12, 31, 23, 30, 0).unwrap());
        assert_eq!(contract_number_on(new_year, 1), "FC-20270101-0001");
    }

    #[test]
    fn a_signed_contract_keeps_its_signing_time_dates_and_conditions() {
        use super::{FrameworkContractTerms, changed_signed_contract_fields};
        use chrono::NaiveDate;
        use serde_json::json;

        let stored = FrameworkContractTerms {
            signed_at: Some(Utc.with_ymd_and_hms(2026, 10, 11, 9, 30, 42).unwrap()),
            valid_from: None,
            valid_to: None,
            conditions: Some(json!({ "discount": 5 })),
        };
        let nothing = FrameworkContractTerms {
            signed_at: None,
            valid_from: None,
            valid_to: None,
            conditions: None,
        };
        // A field the request leaves out is kept.
        assert!(changed_signed_contract_fields(&stored, &nothing).is_empty());
        // The same values (signing time to the minute) are no change.
        let same = FrameworkContractTerms {
            signed_at: Some(Utc.with_ymd_and_hms(2026, 10, 11, 9, 30, 0).unwrap()),
            conditions: Some(json!({ "discount": 5 })),
            ..nothing.clone()
        };
        assert!(changed_signed_contract_fields(&stored, &same).is_empty());
        let rewritten = FrameworkContractTerms {
            signed_at: Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()),
            valid_from: NaiveDate::from_ymd_opt(2026, 1, 1),
            valid_to: NaiveDate::from_ymd_opt(2026, 12, 31),
            conditions: Some(json!({ "discount": 50 })),
        };
        assert_eq!(
            changed_signed_contract_fields(&stored, &rewritten),
            vec!["signed_at", "valid_from", "valid_to", "conditions"]
        );
        // A contract signed without a stored time cannot get one afterwards.
        let untimed = FrameworkContractTerms {
            signed_at: None,
            ..stored.clone()
        };
        assert_eq!(
            changed_signed_contract_fields(&untimed, &same),
            vec!["signed_at"]
        );
    }

    #[test]
    fn framework_contract_status_maps_to_patient_profile_domain() {
        assert_eq!(patient_contract_status("draft"), "not_started");
        for status in ["sent", "signed", "terminated"] {
            assert_eq!(patient_contract_status(status), status);
        }
    }

    /// Owner decisions 2026-10-11: a generated consent, contract, EDD form,
    /// cost coverage declaration or patient form is signed only with a scan or
    /// a QES; the identity check and GMED's GwG sheet stay one click.
    #[test]
    fn generated_signature_documents_need_proof_to_count_as_signed() {
        use super::mark_signed_needs_proof as needs_proof;
        for (kind, template) in [
            ("dsgvo", "privacy_consents"),
            ("confidentiality_release", "confidentiality_release"),
            ("framework_contract", "framework_contract"),
            ("enhanced_due_diligence", "enhanced_due_diligence"),
            ("cost_coverage_declaration", "cost_coverage_declaration"),
            // The patient form records no compliance kind.
            ("other", "lead_self_disclosure"),
            // Nor does "other" open the one click for the others.
            ("other", "enhanced_due_diligence"),
            ("other", "cost_coverage_declaration"),
            // The single order since 2026-10-12 (QA C2-14).
            ("other", "single_order"),
        ] {
            assert!(
                needs_proof(kind, Some(template), false),
                "{kind} {template}"
            );
            // A signed version (scan or QES result) only gets its kind.
            assert!(
                !needs_proof(kind, Some(template), true),
                "{kind} {template}"
            );
        }
        // An uploaded scan is the proof itself.
        assert!(!needs_proof("enhanced_due_diligence", None, false));
        assert!(!needs_proof("cost_coverage_declaration", Some("  "), false));
        // An identity document is checked, not signed; GMED signs its GwG sheet.
        assert!(!needs_proof("identity", Some("passport"), false));
        assert!(!needs_proof("other", Some("gwg_identification"), false));
    }

    #[test]
    fn contracts_have_no_expired_status() {
        assert!(!super::is_valid_contract_status("expired"));
        for status in ["draft", "sent", "signed", "terminated"] {
            assert!(super::is_valid_contract_status(status));
        }
    }

    #[test]
    fn a_signed_contract_with_running_orders_stays_signed() {
        use super::contract_status_rollback_blocked as blocked;
        assert!(blocked("signed", "draft", 1));
        assert!(blocked("signed", "sent", 2));
        assert!(blocked("signed", "sent", 0));
        assert!(!blocked("signed", "signed", 3));
        assert!(!blocked("sent", "draft", 3));
    }

    #[test]
    fn quotes_expire_after_their_valid_until_day() {
        use super::quote_validity_passed as passed;
        let today = chrono::NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
        assert!(!passed(None, today));
        assert!(!passed(Some(today), today));
        assert!(passed(today.pred_opt(), today));
    }

    fn quote_line(quantity: f64, unit_price: f64, vat_rate: f64) -> QuoteLineItemInput {
        QuoteLineItemInput {
            description_items: None,
            description: "Dolmetscherleistung".to_string(),
            quantity,
            unit_price,
            vat_rate: Some(vat_rate),
            is_cost_passthrough: None,
            discount_percent: None,
            source_order_leistung_id: None,
            external_document_id: None,
            provider_id: None,
            doctor_id: None,
            notes: None,
            tax_profile_id: None,
        }
    }

    #[test]
    fn a_discounted_quote_line_takes_the_vat_from_the_discounted_net() {
        // 2 × 180,00 at 10 %: 360,00 − 36,00 = 324,00 net, 61,56 VAT.
        let mut line = quote_line(2.0, 180.0, 19.0);
        line.discount_percent = Some(json!("10"));
        let items = normalize_custom_line_items(&[line]).expect("valid quote line");
        assert_eq!(items[0].discount_percent.as_deref(), Some("10"));
        assert_eq!(items[0].discount_amount.as_deref(), Some("36"));
        assert_eq!(items[0].line_net, "324");
        assert_eq!(items[0].line_vat, "61.56");
        assert_eq!(items[0].line_gross, "385.56");
        let stored = serde_json::to_value(&items).expect("stored lines");
        assert!(quote_lines_match_persisted(&stored, &items));
        // A line without a discount keeps its stored shape.
        let plain = normalize_custom_line_items(&[quote_line(2.0, 180.0, 19.0)]).expect("valid");
        let plain_json = serde_json::to_value(&plain[0]).expect("json");
        assert!(plain_json.get("discount_percent").is_none());
        // The discount is part of the line: a changed discount is another line.
        assert!(!quote_lines_match_persisted(&stored, &plain));
        let mut invalid = quote_line(1.0, 10.0, 19.0);
        invalid.discount_percent = Some(json!(100.5));
        assert!(normalize_custom_line_items(&[invalid]).is_err());
    }

    #[test]
    fn quote_rounds_vat_midpoints_half_up_like_the_lead_wizard() {
        // 2.5 h x 95 EUR = 237.50 net; 19 % VAT = 45.125 -> 45.13 (not 45.12).
        let items =
            normalize_custom_line_items(&[quote_line(2.5, 95.0, 19.0)]).expect("valid quote line");
        assert_eq!(items[0].line_net, "237.5");
        assert_eq!(items[0].line_vat, "45.13");
        assert_eq!(items[0].line_gross, "282.63");

        let totals = compute_quote_totals(&items);
        assert_eq!(totals.total_net, Decimal::new(23750, 2));
        assert_eq!(totals.total_vat, Decimal::new(4513, 2));
        assert_eq!(totals.total_gross, Decimal::new(28263, 2));
    }

    #[test]
    fn quote_totals_sum_commercially_rounded_lines() {
        // 0.5 h and 4.5 h at 95 EUR hit the same VAT midpoint (9.025, 81.225).
        let items = normalize_custom_line_items(&[
            quote_line(0.5, 95.0, 19.0),
            quote_line(4.5, 95.0, 19.0),
        ])
        .expect("valid quote lines");
        assert_eq!(items[0].line_gross, "56.53");
        assert_eq!(items[1].line_gross, "508.73");

        let totals = compute_quote_totals(&items);
        assert_eq!(totals.total_net, Decimal::new(47500, 2));
        assert_eq!(totals.total_vat, Decimal::new(9026, 2));
        assert_eq!(totals.total_gross, Decimal::new(56526, 2));
    }

    #[test]
    fn quote_line_matching_distinguishes_zero_vat_tax_profiles() {
        let profile_a = uuid::Uuid::new_v4();
        let profile_b = uuid::Uuid::new_v4();
        let mut line_a = quote_line(1.0, 200.0, 0.0);
        line_a.tax_profile_id = Some(profile_a);
        let mut line_b = quote_line(1.0, 200.0, 0.0);
        line_b.tax_profile_id = Some(profile_b);

        let items_a = normalize_custom_line_items(&[line_a]).expect("valid");
        let items_b = normalize_custom_line_items(&[line_b]).expect("valid");
        let stored_a = serde_json::to_value(&items_a).expect("json");
        assert!(quote_lines_match_persisted(&stored_a, &items_a));
        assert!(
            !quote_lines_match_persisted(&stored_a, &items_b),
            "changing between 0% tax profiles must mark the quote line as changed"
        );
        // Legacy / seeded stored JSON without the `tax_profile_id` key still
        // matches persisted order lines that carry a tax profile.
        let mut legacy = stored_a.clone();
        legacy.as_array_mut().unwrap().iter_mut().for_each(|item| {
            item.as_object_mut().unwrap().remove("tax_profile_id");
        });
        assert!(quote_lines_match_persisted(&legacy, &items_a));
        assert!(quote_lines_match_persisted(&legacy, &items_b));

        // A quote stored without tax profiles still matches the same services.
        let items_plain =
            normalize_custom_line_items(&[quote_line(1.0, 200.0, 0.0)]).expect("valid");
        let stored_plain = serde_json::to_value(&items_plain).expect("json");
        assert!(quote_lines_match_persisted(&stored_plain, &items_a));
        assert!(quote_lines_match_persisted(&stored_plain, &items_b));
    }

    #[test]
    fn cancelled_linked_service_is_blocked_and_zeroed_for_interim_and_final_billing() {
        use super::build_invoiceable_quote_lines;
        use std::collections::BTreeSet;
        use uuid::Uuid;

        let cancelled_id = Uuid::new_v4();
        let active_id = Uuid::new_v4();
        let line_items = json!([
            {
                "description": "Cancelled consultation",
                "quantity": "2",
                "unit_price": "100",
                "vat_rate": "19",
                "is_cost_passthrough": false,
                "line_net": "200",
                "line_vat": "38",
                "line_gross": "238",
                "source_order_leistung_id": cancelled_id.to_string()
            },
            {
                "description": "Active interpreter hours",
                "quantity": "3",
                "unit_price": "95",
                "vat_rate": "19",
                "is_cost_passthrough": false,
                "line_net": "285",
                "line_vat": "54.15",
                "line_gross": "339.15",
                "source_order_leistung_id": active_id.to_string()
            }
        ]);
        // `service_quantities` excludes cancelled services (just like SQL),
        // while `cancelled_source_line_ids` tracks them explicitly.
        let service_quantities = json!({ active_id.to_string(): 3 });
        let cancelled_ids = BTreeSet::from([cancelled_id]);

        let (enriched, _) = build_invoiceable_quote_lines(
            line_items,
            &json!({}),
            &service_quantities,
            &json!({}),
            &[],
            &[],
            &cancelled_ids,
        );
        let lines = enriched.as_array().expect("enriched array");
        assert_eq!(lines[0]["service_cancelled"], json!(true));
        assert_eq!(lines[0]["interim_blocked"], json!("service_cancelled"));
        assert_eq!(lines[0]["remaining_quantity"], json!("0"));
        assert_eq!(lines[0]["final_quantity"], json!("0"));
        assert_eq!(lines[0]["fully_invoiced"], json!(true));
        assert_eq!(lines[0]["delivery_basis"], json!("actual"));

        // The active sibling line stays billable for its full quantity.
        assert_eq!(lines[1]["service_cancelled"], json!(false));
        assert_eq!(lines[1]["interim_blocked"], json!(null));
        assert_eq!(lines[1]["remaining_quantity"], json!("3"));
        assert_eq!(lines[1]["fully_invoiced"], json!(false));
    }

    #[test]
    fn framework_contract_deletion_rbac_and_guards() {
        use super::{can_delete_framework_contract, framework_contract_delete_blocker};
        use gmed_domain::role::Role;

        assert!(can_delete_framework_contract(Role::Ceo));
        assert!(can_delete_framework_contract(Role::PatientManager));
        for forbidden in [
            Role::Billing,
            Role::CeoAssistant,
            Role::Sales,
            Role::Concierge,
            Role::Interpreter,
            Role::TeamleadInterpreter,
            Role::ItAdmin,
            Role::Patient,
        ] {
            assert!(
                !can_delete_framework_contract(forbidden),
                "{forbidden:?} must not delete framework contracts"
            );
        }

        // Unsigned draft with no orders, settlements or signed/pending docs is deletable.
        assert_eq!(
            framework_contract_delete_blocker("draft", false, false, false, false),
            None
        );

        // Non-draft or signed contracts are refused.
        for status in ["sent", "signed", "terminated"] {
            let (code, _) = framework_contract_delete_blocker(status, false, false, false, false)
                .expect("non-draft blocked");
            assert_eq!(code, "framework_contract_delete_status_blocked");
        }
        assert_eq!(
            framework_contract_delete_blocker("draft", true, false, false, false).map(|(c, _)| c),
            Some("framework_contract_delete_status_blocked")
        );

        // Linked orders, settlements, or signed/pending signature documents block deletion.
        assert_eq!(
            framework_contract_delete_blocker("draft", false, true, false, false).map(|(c, _)| c),
            Some("framework_contract_has_linked_orders")
        );
        assert_eq!(
            framework_contract_delete_blocker("draft", false, false, true, false).map(|(c, _)| c),
            Some("framework_contract_has_linked_orders")
        );
        assert_eq!(
            framework_contract_delete_blocker("draft", false, false, false, true).map(|(c, _)| c),
            Some("framework_contract_has_signed_document")
        );
    }
}
