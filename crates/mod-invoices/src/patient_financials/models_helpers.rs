use super::*;

#[derive(Deserialize, Default)]
pub(super) struct PatientFinancialQuery {
    pub(super) from: Option<String>,
    pub(super) to: Option<String>,
    pub(super) order_id: Option<Uuid>,
    pub(super) package_id: Option<Uuid>,
    pub(super) include_pass_through: Option<bool>,
    pub(super) currency: Option<String>,
    pub(super) payer: Option<String>,
}

pub const INVOICE_RECIPIENT_VALUE: &str = r#"COALESCE(invoice.recipient_snapshot, invoice_recipient_resolve(
        invoice.patient_id, invoice.payer_patient_id, invoice.payer_patient_relation_id,
        invoice.payer_contact_name, invoice.payer_contact_email,
        invoice.payer_address_street, invoice.payer_address_zip, invoice.payer_address_city,
        invoice.payer_address_country, invoice.payer_address_supplement))"#;

pub(super) fn recipient_sql(sql: &str) -> String {
    sql.replace("{INVOICE_RECIPIENT_VALUE}", INVOICE_RECIPIENT_VALUE)
}

pub const THIRD_PARTY_PAYER: &str = r#"(COALESCE((rcpt.value ->> 'is_payer')::boolean, false)
        AND (CASE WHEN invoice.payer_patient_id IS NOT NULL
                       OR invoice.payer_patient_relation_id IS NOT NULL
                       OR NULLIF(btrim(invoice.payer_contact_name), '') IS NOT NULL
                  THEN invoice.payer_role ELSE orders.payer_role END)
            IS NOT DISTINCT FROM 'cost_bearer')"#;

#[derive(Deserialize)]
pub(super) struct CreatePatientBalanceAdjustmentRequest {
    pub(super) request_id: Uuid,
    pub(super) direction: String,
    pub(super) category: String,
    pub(super) amount: Value,
    pub(super) currency: String,
    pub(super) effective_on: String,
    pub(super) order_id: Option<Uuid>,
    pub(super) reason: String,
    pub(super) note: Option<String>,
    pub(super) portal_visible: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct ReversePatientBalanceAdjustmentRequest {
    pub(super) request_id: Uuid,
    pub(super) reason: String,
    pub(super) effective_on: Option<String>,
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error").to_lowercase(),
            "message": message,
        })),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
pub(super) fn read_body<T>(
    body: Result<Json<T>, JsonRejection>,
) -> Result<T, axum::response::Response> {
    body.map(|Json(body)| body)
        .map_err(IntoResponse::into_response)
}

pub(super) fn can_read_patient_financials(role: Role) -> bool {
    role.can(Capability::InvoicesView)
}

pub(super) fn can_read_profit_margin(role: Role) -> bool {
    role.can(Capability::InvoicesFinance)
}

pub(super) fn can_manage_patient_balance(role: Role) -> bool {
    role.can(Capability::InvoicesFinance)
}

pub async fn ensure_patient_access_with_deps<D: PatientFinancialsDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if deps.has_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) async fn ensure_patient_edit_access<D: PatientFinancialsDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if deps
        .has_patient_edit_access(state, auth, patient_id)
        .await?
    {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) fn parse_query_date(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<NaiveDate>, String> {
    match value {
        Some(raw) if !raw.trim().is_empty() => NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
            .map(Some)
            .map_err(|_| format!("Invalid {field} (YYYY-MM-DD)")),
        _ => Ok(None),
    }
}

pub(super) fn parse_query_currency(value: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let currency = raw.trim().to_uppercase();
    if currency.len() != 3
        || !currency
            .chars()
            .all(|character| character.is_ascii_alphabetic())
    {
        return Err("Invalid currency (ISO 4217 code expected)".to_string());
    }
    Ok(Some(currency))
}

pub(super) fn decimal_to_string(value: Decimal) -> String {
    gmed_shared::money::money_string(value)
}

pub(super) fn normalize_optional(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

pub(super) fn value_to_decimal(value: &Value) -> Decimal {
    match value {
        Value::String(text) => text.parse().unwrap_or(Decimal::ZERO),
        Value::Number(number) => number.to_string().parse().unwrap_or(Decimal::ZERO),
        _ => Decimal::ZERO,
    }
}

pub(super) fn line_service_type(item: &Value) -> String {
    item.get("service_type")
        .and_then(Value::as_str)
        .or_else(|| item.get("service_key").and_then(Value::as_str))
        .unwrap_or("other")
        .to_string()
}
