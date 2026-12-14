use super::*;

#[derive(Deserialize)]
pub(super) struct CreateOrderRequest {
    pub(super) patient_id: Option<Uuid>,
    pub(super) contract_id: Option<Uuid>,
    pub(super) needs_description: Option<String>,
    pub(super) source_lead_id: Option<Uuid>,
    pub(super) case_id: Option<Uuid>,
    pub(super) date_from: Option<String>,
    pub(super) date_to: Option<String>,
    pub(super) prepayment_required: Option<bool>,
    pub(super) prepayment_amount: Option<String>,
    pub(super) prepayment_due_at: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) struct CreateOrderPrepayment {
    pub(super) amount: rust_decimal::Decimal,
    pub(super) due_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub(super) fn parse_create_order_prepayment(
    required: Option<bool>,
    amount: Option<&str>,
    due_at: Option<&str>,
) -> Result<Option<CreateOrderPrepayment>, axum::response::Response> {
    if required != Some(true) {
        return Ok(None);
    }
    let maximum = rust_decimal::Decimal::new(999_999_999_999, 2);
    let amount = match amount.map(str::trim).filter(|value| !value.is_empty()) {
        None => {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "prepayment_amount_required",
                "Enter the prepayment amount",
            ));
        }
        Some(raw) => match raw.parse::<rust_decimal::Decimal>() {
            Ok(value) if value.round_cents() > rust_decimal::Decimal::ZERO && value <= maximum => {
                value.round_cents()
            }
            _ => {
                return Err(coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "prepayment_amount_invalid",
                    "prepayment_amount must be a positive decimal",
                ));
            }
        },
    };
    let due_at = match due_at.map(str::trim).filter(|value| !value.is_empty()) {
        None => None,
        Some(value) => match chrono::DateTime::parse_from_rfc3339(value) {
            Ok(date) => Some(date.with_timezone(&chrono::Utc)),
            Err(_) => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "prepayment_due_at must be an ISO date and time with timezone",
                ));
            }
        },
    };
    Ok(Some(CreateOrderPrepayment { amount, due_at }))
}

#[derive(sqlx::FromRow)]
pub(super) struct CreatedOrderRow {
    pub(super) id: Uuid,
    pub(super) order_number: String,
    pub(super) created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize)]
pub(super) struct UpdateOrderCommercialBasisRequest {
    pub(super) contract_id: Option<Uuid>,
    pub(super) total_estimated: Option<String>,
    pub(super) signed_patient: Option<bool>,
    pub(super) signed_agency: Option<bool>,
    pub(super) prepayment_required: Option<bool>,
    pub(super) prepayment_amount: Option<String>,
    pub(super) prepayment_due_at: Option<String>,
    pub(super) needs_description: Option<String>,
    pub(super) date_from: Option<String>,
    pub(super) date_to: Option<String>,
    #[serde(default)]
    pub(super) confirm_signature_reset: bool,
}

#[derive(Deserialize)]
pub(super) struct PhaseRequest {
    pub(super) phase: String,
    pub(super) note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct StatusRequest {
    pub(super) status: String,
    pub(super) note: Option<String>,
    pub(super) reason: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateOrderProcessGatesRequest {
    pub(super) package_coverage_status: Option<String>,
    pub(super) package_coverage_note: Option<String>,
}

pub(super) fn deserialize_explicit_nullable_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

pub(super) fn deserialize_explicit_nullable_uuid<'de, D>(
    deserializer: D,
) -> Result<Option<Option<Uuid>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<Uuid>::deserialize(deserializer)?))
}

#[derive(Deserialize)]
pub(super) struct UpdateOrderDebtManagementRequest {
    pub(super) status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) note: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_uuid")]
    pub(super) owner_user_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) next_review_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) last_contact_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) resolution_note: Option<Option<String>>,
}

#[derive(Deserialize)]
pub(super) struct UpdateOrderPlanningPreparationRequest {
    pub(super) treatment_plan_status: Option<String>,
    pub(super) treatment_plan_note: Option<String>,
    pub(super) medical_required: Option<bool>,
    pub(super) non_medical_required: Option<bool>,
    pub(super) interpreter_required: Option<bool>,
    pub(super) preparation_documents_status: Option<String>,
    pub(super) interpreter_briefing_status: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateOrderExecutionFlowRequest {
    pub(super) arrival_status: Option<String>,
    pub(super) medical_execution_status: Option<String>,
    pub(super) non_medical_execution_status: Option<String>,
    pub(super) interpreter_service_status: Option<String>,
    pub(super) issue_status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) deviation_note: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) execution_summary: Option<Option<String>>,
}

#[derive(Deserialize)]
pub(super) struct UpdateOrderFollowupFlowRequest {
    pub(super) doctor_followup_status: Option<String>,
    pub(super) followup_1w_status: Option<String>,
    pub(super) followup_1m_status: Option<String>,
    pub(super) followup_6m_status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) followup_1w_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) followup_1m_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) followup_6m_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) package_end_date: Option<Option<String>>,
    pub(super) package_end_status: Option<String>,
    pub(super) results_handoff_status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) followup_summary: Option<Option<String>>,
    #[serde(default)]
    pub(super) cancel_open_visits_for: Vec<String>,
}

pub(super) fn parse_optional_date_update(
    value: Option<Option<&str>>,
    field: &str,
) -> Result<Option<Option<chrono::NaiveDate>>, axum::response::Response> {
    match value {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(raw)) if raw.trim().is_empty() => Ok(Some(None)),
        Some(Some(raw)) => chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
            .map(|date| Some(Some(date)))
            .map_err(|_| {
                err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("Invalid {field} (YYYY-MM-DD)"),
                )
            }),
    }
}

#[derive(Deserialize)]
pub(super) struct AddLeistungRequest {
    pub(super) patient_id: Option<Uuid>,
    pub(super) agency_service_id: Option<Uuid>,
    pub(super) agency_service_price_version_id: Option<Uuid>,
    pub(super) description: String,
    pub(super) quantity: f64,
    pub(super) unit_price: f64,
    pub(super) vat_rate: Option<f64>,
    #[serde(default)]
    pub(super) discount_percent: Option<serde_json::Value>,
    pub(super) is_cost_passthrough: Option<bool>,
    #[serde(default)]
    pub(super) tax_profile_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) external_document_id: Option<Uuid>,
    pub(super) notes: Option<String>,
    pub(super) client_reference: Option<String>,
    pub(super) planned_partner_cost_net: Option<f64>,
    pub(super) planned_partner_cost_vat: Option<f64>,
    pub(super) planned_partner_cost_gross: Option<f64>,
    #[serde(default)]
    pub(super) source_medical_appointment_id: Option<Uuid>,
    #[serde(default)]
    pub(super) confirm_signature_reset: bool,
    #[serde(default)]
    pub(super) keep_signature: bool,
}

#[derive(Deserialize)]
pub(super) struct UpdateLeistungPlannedCostRequest {
    pub(super) request_id: Uuid,
    pub(super) amount_net: String,
    pub(super) amount_vat: String,
    pub(super) amount_gross: String,
    pub(super) reason: String,
}

#[derive(Deserialize)]
pub(super) struct CancelLeistungRequest {
    pub(super) reason: Option<String>,
    pub(super) issue_credit_note: Option<bool>,
    #[serde(default)]
    pub(super) confirm_signature_reset: bool,
}

#[derive(Deserialize)]
pub(super) struct SyncLeadWizardLeistungenRequest {
    pub(super) lead_id: Uuid,
    pub(super) client_references: Vec<String>,
    #[serde(default)]
    pub(super) confirm_signature_reset: bool,
}

#[derive(Deserialize)]
pub(super) struct CreateExternalInvoiceRequest {
    pub(super) patient_id: Option<Uuid>,
    pub(super) source_document_id: Option<Uuid>,
    pub(super) supplier_name: Option<String>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) order_leistung_id: Option<Uuid>,
    pub(super) external_invoice_number: String,
    pub(super) invoice_date: Option<String>,
    pub(super) due_date: Option<String>,
    pub(super) amount_net: Option<f64>,
    pub(super) amount_vat: Option<f64>,
    pub(super) amount_gross: f64,
    pub(super) currency: Option<String>,
    pub(super) status: Option<String>,
    pub(super) paid_by: Option<String>,
    pub(super) service_delivered: Option<bool>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateExternalInvoiceRequest {
    pub(super) provider_id: Option<Uuid>,
    pub(super) order_leistung_id: Option<Uuid>,
    pub(super) clear_order_leistung: Option<bool>,
    pub(super) invoice_date: Option<String>,
    pub(super) due_date: Option<String>,
    pub(super) amount_net: Option<f64>,
    pub(super) amount_vat: Option<f64>,
    pub(super) amount_gross: Option<f64>,
    pub(super) currency: Option<String>,
    pub(super) status: Option<String>,
    pub(super) paid_by: Option<String>,
    pub(super) service_delivered: Option<bool>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateExternalInvoiceAllocationRequest {
    pub(super) request_id: Uuid,
    pub(super) patient_invoice_id: Uuid,
    pub(super) amount_gross: String,
}

#[derive(Deserialize)]
pub(super) struct ReverseExternalInvoiceAllocationRequest {
    pub(super) note: String,
}

#[derive(Deserialize)]
pub(super) struct ListOrdersQuery {
    pub(super) search: Option<String>,
    pub(super) phase: Option<String>,
    pub(super) status: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) provider_taxonomy_node_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) assigned_to_me: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct ListDebtManagementQuery {
    pub(super) status: Option<String>,
    pub(super) owner_user_id: Option<Uuid>,
    pub(super) open_only: Option<bool>,
    pub(super) provider_taxonomy_node_id: Option<Uuid>,
}

pub(crate) fn gen_order_number(seq: i64) -> String {
    order_number_on(crate::app_time::today(), seq)
}

pub(super) fn order_number_on(date: chrono::NaiveDate, seq: i64) -> String {
    format!("A-{}-{:04}", date.format("%Y%m%d"), seq)
}

#[allow(clippy::result_large_err)]
pub(super) fn money_decimal_from_f64(
    value: f64,
    subject: &str,
) -> Result<rust_decimal::Decimal, axum::response::Response> {
    if !value.is_finite() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} must be a finite amount"),
        ));
    }
    rust_decimal::Decimal::try_from(value).map_err(|_| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} is outside the supported amount range"),
        )
    })
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_money_components(
    amount_net: rust_decimal::Decimal,
    amount_vat: rust_decimal::Decimal,
    amount_gross: rust_decimal::Decimal,
    subject: &str,
) -> Result<
    (
        rust_decimal::Decimal,
        rust_decimal::Decimal,
        rust_decimal::Decimal,
    ),
    axum::response::Response,
> {
    let amount_net = amount_net.round_cents();
    let amount_vat = amount_vat.round_cents();
    let amount_gross = amount_gross.round_cents();
    let maximum = rust_decimal::Decimal::new(999_999_999_999, 2);
    if amount_net < rust_decimal::Decimal::ZERO
        || amount_vat < rust_decimal::Decimal::ZERO
        || amount_gross < rust_decimal::Decimal::ZERO
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} amounts cannot be negative"),
        ));
    }
    if amount_net > maximum || amount_vat > maximum || amount_gross > maximum {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} is outside the supported amount range"),
        ));
    }
    if amount_net + amount_vat != amount_gross {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} gross amount must equal net amount plus VAT"),
        ));
    }
    Ok((amount_net, amount_vat, amount_gross))
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_optional_invoice_date(
    value: Option<&str>,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    let parsed = parse_optional_order_date(value)?;
    if parsed.is_some_and(|date| date > crate::app_time::today()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice date cannot be in the future",
        ));
    }
    Ok(parsed)
}

#[allow(clippy::result_large_err)]
pub(in crate::routes) fn ensure_due_not_before_invoice_date(
    invoice_date: Option<chrono::NaiveDate>,
    due_date: Option<chrono::NaiveDate>,
) -> Result<(), axum::response::Response> {
    if invoice_date
        .zip(due_date)
        .is_some_and(|(invoice, due)| due < invoice)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Due date cannot be before the invoice date",
        ));
    }
    Ok(())
}

pub(super) fn parse_optional_order_date(
    value: Option<&str>,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| {
                err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid date (YYYY-MM-DD)",
                )
            }),
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_order_date_range(
    date_from: Option<chrono::NaiveDate>,
    date_to: Option<chrono::NaiveDate>,
) -> Result<(), axum::response::Response> {
    if date_from.zip(date_to).is_some_and(|(from, to)| to < from) {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "order_period_invalid",
            "date_to cannot be earlier than date_from",
        ));
    }
    Ok(())
}

pub(super) fn parse_optional_datetime(
    value: Option<&str>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::DateTime::parse_from_rfc3339(raw)
            .map(|value| Some(value.with_timezone(&chrono::Utc)))
            .map_err(|_| "Invalid datetime (RFC3339)"),
        _ => Ok(None),
    }
}

pub(super) fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}
