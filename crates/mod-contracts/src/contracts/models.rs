use super::*;

#[derive(Deserialize)]
pub(super) struct ListFrameworkContractsQuery {
    pub(super) search: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
    pub(super) status: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ListAgencyServicesQuery {
    pub(super) search: Option<String>,
    pub(super) active_only: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct ReorderAgencyServicesRequest {
    pub(super) service_ids: Vec<Uuid>,
}

pub(super) const MAX_REORDERED_AGENCY_SERVICES: usize = 2000;

#[derive(Deserialize)]
pub(super) struct CreateFrameworkContractRequest {
    pub(super) patient_id: Option<String>,
    pub(super) lead_id: Option<String>,
    pub(super) signed_at: Option<String>,
    pub(super) valid_from: Option<String>,
    pub(super) conditions: Option<Value>,
    pub(super) status: Option<String>,
    pub(super) client_reference: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct TerminateFrameworkContractRequest {
    pub(super) reason: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateFrameworkContractStatusRequest {
    pub(super) status: String,
    pub(super) signed_at: Option<String>,
    pub(super) valid_from: Option<String>,
    pub(super) valid_to: Option<String>,
    pub(super) conditions: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct ListQuotesQuery {
    pub(super) search: Option<String>,
    pub(super) order_id: Option<Uuid>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) invoiceable: bool,
}

#[derive(Deserialize, Clone)]
pub(super) struct QuoteLineItemInput {
    pub(super) description_items:
        Option<Vec<gmed_doc_engine::service_description::ServiceDescriptionItem>>,
    pub(super) description: String,
    pub(super) quantity: f64,
    pub(super) unit_price: f64,
    pub(super) vat_rate: Option<f64>,
    pub(super) is_cost_passthrough: Option<bool>,
    #[serde(default)]
    pub(super) discount_percent: Option<Value>,
    pub(super) source_order_leistung_id: Option<Uuid>,
    pub(super) external_document_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) notes: Option<String>,
    #[serde(default)]
    pub(super) tax_profile_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct CreateQuoteRequest {
    pub(super) valid_until: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) internal_note: Option<String>,
    pub(super) line_items: Option<Vec<QuoteLineItemInput>>,
}

#[derive(Deserialize)]
pub(super) struct UpdateQuoteInternalNoteRequest {
    pub(super) internal_note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateQuoteStatusRequest {
    pub(super) status: String,
    pub(super) paid_amount: Option<f64>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpsertAgencyServiceRequest {
    pub(super) description_items:
        Option<Vec<gmed_doc_engine::service_description::ServiceDescriptionItem>>,
    pub(super) service_key: Option<String>,
    pub(super) service_name: String,
    pub(super) description: Option<String>,
    pub(super) unit_label: Option<String>,
    pub(super) unit_price: f64,
    pub(super) currency: Option<String>,
    pub(super) vat_rate: Option<f64>,
    pub(super) is_active: Option<bool>,
    pub(super) valid_from: String,
    pub(super) valid_to: Option<String>,
    pub(super) due_in_full_on_termination: Option<bool>,
    pub(super) name_ru: Option<String>,
    pub(super) description_ru: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateAgencyServicePriceVersionRequest {
    pub(super) name: String,
    pub(super) unit_price: Decimal,
    pub(super) currency: Option<String>,
    pub(super) vat_rate: Option<Decimal>,
    pub(super) valid_from: String,
    pub(super) valid_to: Option<String>,
}

pub(super) struct NormalizedAgencyServicePriceVersion {
    pub(super) name: String,
    pub(super) unit_price: Decimal,
    pub(super) currency: String,
    pub(super) vat_rate: Decimal,
    pub(super) valid_from: NaiveDate,
    pub(super) valid_to: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AgencyServiceKeyUpdate {
    Keep,
    ClearToGenerated,
    Set(String),
}

pub(super) struct NormalizedAgencyServicePayload {
    pub(super) description_items: Option<serde_json::Value>,
    pub(super) service_key: AgencyServiceKeyUpdate,
    pub(super) service_name: String,
    pub(super) description: Option<String>,
    pub(super) unit_label: String,
    pub(super) unit_price: Decimal,
    pub(super) currency: String,
    pub(super) vat_rate: Decimal,
    pub(super) is_active: bool,
    pub(super) valid_from: NaiveDate,
    pub(super) valid_to: Option<NaiveDate>,
    pub(super) due_in_full_on_termination: Option<bool>,
    pub(super) name_ru: Option<Option<String>>,
    pub(super) description_ru: Option<Option<String>>,
}

#[derive(Serialize, Clone)]
pub(super) struct QuoteLineItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) description_items: Option<Value>,
    pub(super) description: String,
    pub(super) quantity: String,
    pub(super) unit_price: String,
    pub(super) vat_rate: String,
    pub(super) is_cost_passthrough: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) discount_percent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) discount_amount: Option<String>,
    pub(super) line_net: String,
    pub(super) line_vat: String,
    pub(super) line_gross: String,
    pub(super) source_order_leistung_id: Option<Uuid>,
    pub(super) external_document_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) tax_profile_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) vat_category: Option<String>,
}

pub(super) fn line_discount_fields(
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

pub(super) struct OrderAccessContext {
    pub(super) patient_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
    pub(super) contract_id: Option<Uuid>,
    pub(super) order_number: String,
}

impl OrderAccessContext {
    pub(super) fn subject(&self) -> Result<access::RecordSubject, access::RecordSubjectError> {
        if let Some(patient_id) = self.patient_id {
            Ok(access::RecordSubject::Patient(patient_id))
        } else {
            access::RecordSubject::from_ids(None, self.lead_id)
        }
    }
}

pub(super) struct QuoteTotals {
    pub(super) total_net: Decimal,
    pub(super) total_vat: Decimal,
    pub(super) total_gross: Decimal,
}

pub(super) struct QuoteVersionSnapshotInput {
    pub(super) quote_id: Uuid,
    pub(super) order_id: Uuid,
    pub(super) quote_number: String,
    pub(super) status: String,
    pub(super) total_net: Decimal,
    pub(super) total_vat: Decimal,
    pub(super) total_gross: Decimal,
    pub(super) valid_until: Option<NaiveDate>,
    pub(super) paid_amount: Decimal,
    pub(super) paid_at: Option<DateTime<Utc>>,
    pub(super) line_items: Value,
    pub(super) notes: Option<String>,
    pub(super) change_reason: Option<String>,
    pub(super) created_by: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct FrameworkContractTerms {
    pub(super) signed_at: Option<DateTime<Utc>>,
    pub(super) valid_from: Option<NaiveDate>,
    pub(super) valid_to: Option<NaiveDate>,
    pub(super) conditions: Option<Value>,
}

impl FrameworkContractTerms {
    pub(super) fn to_json(&self) -> Value {
        json!({
            "signed_at": self.signed_at.map(|value| value.to_rfc3339()),
            "valid_from": self.valid_from.map(|value| value.to_string()),
            "valid_to": self.valid_to.map(|value| value.to_string()),
            "conditions": self.conditions,
        })
    }
}

pub(super) fn gen_contract_number(seq: i64) -> String {
    contract_number_on(gmed_doc_engine::app_time::today(), seq)
}

pub(super) fn gen_quote_number(seq: i64) -> String {
    quote_number_on(gmed_doc_engine::app_time::today(), seq)
}

pub(super) fn contract_number_on(date: NaiveDate, seq: i64) -> String {
    format!("FC-{}-{:04}", date.format("%Y%m%d"), seq)
}

pub(super) fn quote_number_on(date: NaiveDate, seq: i64) -> String {
    format!("KV-{}-{:04}", date.format("%Y%m%d"), seq)
}

pub(super) fn parse_optional_date(value: Option<&str>) -> Result<Option<NaiveDate>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| "Invalid date (YYYY-MM-DD)"),
        _ => Ok(None),
    }
}

pub(super) fn parse_optional_datetime(
    value: Option<&str>,
) -> Result<Option<DateTime<Utc>>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => DateTime::parse_from_rfc3339(raw)
            .map(|value| Some(value.with_timezone(&Utc)))
            .map_err(|_| "Invalid datetime (RFC3339)"),
        _ => Ok(None),
    }
}

pub(super) fn parse_optional_subject_uuid(
    value: Option<&str>,
    invalid_message: &'static str,
) -> Result<Option<Uuid>, &'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => Uuid::parse_str(raw).map(Some).map_err(|_| invalid_message),
        None => Ok(None),
    }
}

pub(super) fn decimal_to_string(value: Decimal) -> String {
    money::money_string(value)
}

pub(super) fn quantity_to_string(value: Decimal) -> String {
    value.round_commercial(4).normalize().to_string()
}

pub(super) struct SupersededQuote {
    pub(super) id: Uuid,
    pub(super) quote_number: String,
    pub(super) previous_status: String,
}

impl SupersededQuote {
    pub(super) fn audit_json(&self) -> Value {
        json!({
            "id": self.id,
            "quote_number": self.quote_number,
            "previous_status": self.previous_status,
        })
    }
}

pub struct ClosedOrderQuote {
    pub id: Uuid,
    pub quote_number: String,
    pub previous_status: String,
}

pub(super) struct QuoteToAccept {
    pub(super) id: Uuid,
    pub(super) previous_status: String,
}

pub fn future_signed_at_refusal(signed_at: DateTime<Utc>) -> Option<axum::response::Response> {
    (signed_at > Utc::now() + chrono::Duration::minutes(5)).then(|| {
        coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "signed_at_in_future",
            "The signature date cannot be in the future",
        )
    })
}

pub fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message
        })),
    )
        .into_response()
}

pub(super) async fn audit_in_tx(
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

pub(super) fn can_read_contracts(role: Role) -> bool {
    role.can(Capability::ContractsView)
}

pub(super) fn can_manage_contracts(role: Role) -> bool {
    role.can(Capability::ContractsEdit)
}

pub(super) async fn can_access_patient(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &impl ContractsDeps,
) -> Result<bool, axum::response::Response> {
    deps.has_patient_access(state, auth, patient_id).await
}

pub(super) async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &impl ContractsDeps,
) -> Result<(), axum::response::Response> {
    match can_access_patient(state, auth, patient_id, deps).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

pub(super) async fn ensure_lead_access(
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

pub(super) async fn ensure_subject_access(
    state: &AppState,
    auth: &AuthUser,
    subject: access::RecordSubject,
    deps: &impl ContractsDeps,
) -> Result<(), axum::response::Response> {
    match subject {
        access::RecordSubject::Patient(patient_id) => {
            ensure_patient_access(state, auth, patient_id, deps).await
        }
        access::RecordSubject::Lead(lead_id) => {
            ensure_lead_access(state, auth, lead_id, false).await
        }
    }
}

pub(super) async fn ensure_subject_write_access(
    state: &AppState,
    auth: &AuthUser,
    subject: access::RecordSubject,
    deps: &impl ContractsDeps,
) -> Result<(), axum::response::Response> {
    match subject {
        access::RecordSubject::Patient(patient_id) => {
            ensure_patient_access(state, auth, patient_id, deps).await?;
            deps.ensure_patient_processing_not_restricted(state, patient_id)
                .await
        }
        access::RecordSubject::Lead(lead_id) => {
            ensure_lead_access(state, auth, lead_id, true).await
        }
    }
}

#[derive(Deserialize)]
pub(super) struct SetFrameworkContractPartyRequest {
    pub(super) contracting_party: Option<String>,
    #[serde(default)]
    pub(super) contracting_relation_ids: Vec<Uuid>,
}

pub(super) struct QuoteCreation {
    pub(super) valid_until: Option<NaiveDate>,
    pub(super) notes: Option<String>,
    pub(super) internal_note: Option<String>,
    pub(super) requested_line_items: Option<Vec<QuoteLineItemInput>>,
    pub(super) only_when_lines_changed: bool,
}

#[derive(Deserialize)]
pub(super) struct ExtendEstimateQuoteValidityRequest {
    pub(super) valid_until: Option<String>,
}
