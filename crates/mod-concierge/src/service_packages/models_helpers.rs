use super::*;

pub fn subscription_kind(package_key: &str) -> &'static str {
    let key = package_key.trim().to_ascii_lowercase();
    if key.starts_with("gmed_one") {
        "gmed_one"
    } else if key.starts_with("gmed_reserve") {
        "gmed_reserve"
    } else if key.starts_with("treatment") {
        "treatment"
    } else {
        "other"
    }
}

pub const COUNTED_QUANTITY_SQL: &str = "CASE
    WHEN spc.approval_status <> 'declined' THEN spc.quantity
    WHEN spc.overage_quantity > 0 THEN spc.quantity - spc.overage_quantity
    ELSE 0
END";

pub(super) const OVERAGE_GROSS_SQL: &str =
    "ROUND(spc.overage_quantity * spc.unit_price_net_snapshot, 2)
    + ROUND(
        ROUND(spc.overage_quantity * spc.unit_price_net_snapshot, 2)
            * spc.vat_rate_snapshot / 100,
        2
    )";

#[derive(Deserialize)]
pub(super) struct ServicePackageItemInput {
    pub(super) id: Option<Uuid>,
    pub(super) agency_service_id: Option<Uuid>,
    pub(super) agency_service_price_version_id: Option<Uuid>,
    pub(super) service_key: Option<String>,
    pub(super) description: String,
    pub(super) included_quantity: Option<Decimal>,
    pub(super) unit_label: Option<String>,
    pub(super) overage_unit_price_net: Option<Decimal>,
    pub(super) tax_profile_id: Option<Uuid>,
    pub(super) requires_patient_approval: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct UpsertServicePackageRequest {
    pub(super) package_key: String,
    pub(super) name: String,
    pub(super) description: Option<String>,
    pub(super) currency: Option<String>,
    pub(super) base_price_net: Option<Decimal>,
    pub(super) tax_profile_id: Option<Uuid>,
    pub(super) is_active: Option<bool>,
    pub(super) valid_from: Option<String>,
    pub(super) valid_to: Option<String>,
    pub(super) items: Option<Vec<ServicePackageItemInput>>,
}

#[derive(Deserialize)]
pub(super) struct CreateServicePackagePriceVersionRequest {
    pub(super) name: String,
    pub(super) base_price_net: Decimal,
    pub(super) currency: Option<String>,
    pub(super) tax_profile_id: Option<Uuid>,
    pub(super) valid_from: String,
    pub(super) valid_to: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct AssignPatientPackageRequest {
    pub(super) package_id: Uuid,
    pub(super) order_id: Option<Uuid>,
    pub(super) status: Option<String>,
    pub(super) starts_on: Option<String>,
    pub(super) ends_on: Option<String>,
    pub(super) payer_contact_name: Option<String>,
    pub(super) payer_contact_email: Option<String>,
    pub(super) payer_contact_phone: Option<String>,
    pub(super) payer_contact_relationship: Option<String>,
    pub(super) portal_visible: Option<bool>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreatePackageConsumptionRequest {
    pub(super) package_item_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) order_leistung_id: Option<Uuid>,
    pub(super) quantity: Decimal,
    pub(super) notes: Option<String>,
}

pub(super) struct PackageItemConsumptionContext {
    pub(super) id: Uuid,
    pub(super) included_quantity: Decimal,
    pub(super) requires_patient_approval: bool,
    pub(super) agency_service_price_version_id: Option<Uuid>,
    pub(super) unit_price_net: Decimal,
    pub(super) currency: String,
    pub(super) vat_rate: Decimal,
    pub(super) tax_profile_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct UpdateOverageApprovalRequest {
    pub(super) package_item_id: Option<Uuid>,
    pub(super) approval_status: String,
    pub(super) notes: Option<String>,
    #[serde(default)]
    pub(super) withdraw_approved: bool,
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

pub(super) fn can_read_packages(role: Role) -> bool {
    role.can(Capability::InvoicesView)
}

pub(super) fn can_manage_package_catalog(role: Role) -> bool {
    role.can(Capability::CompanyFinanceEdit)
}

pub(super) fn can_manage_patient_packages(role: Role) -> bool {
    role.can(Capability::InvoicesCreate)
}

pub(super) fn is_valid_patient_package_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "active" | "paused" | "completed" | "cancelled"
    )
}

pub(super) fn is_valid_approval_status(value: &str) -> bool {
    matches!(value, "approved" | "declined")
}

pub(super) async fn ensure_patient_access<D: ServicePackagesDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    deps.ensure_billing_patient_access(state, auth, patient_id)
        .await
}

pub(super) fn decimal_to_string(value: Decimal) -> String {
    money::money_string(value)
}

pub(super) fn normalize_required_key(
    value: &str,
    field: &'static str,
) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase().replace([' ', '-'], "_");
    if normalized.is_empty()
        || normalized.len() > 80
        || !normalized
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field} must be a non-empty snake_case key"),
        ));
    }
    Ok(normalized)
}

pub(super) fn normalize_required_text(
    value: &str,
    field: &'static str,
) -> Result<String, axum::response::Response> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field} is required"),
        ));
    }
    Ok(trimmed.to_string())
}

pub(super) fn normalize_optional(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(super) fn parse_optional_date(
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

pub(super) fn tax_profile_inactive() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "tax_profile_inactive",
            "message": "This tax profile is archived and cannot be chosen for new entries",
        })),
    )
        .into_response()
}

pub(super) async fn package_tax_profiles_in_use(
    state: &AppState,
    package_id: Uuid,
) -> Result<Vec<Uuid>, axum::response::Response> {
    sqlx::query_scalar::<_, Uuid>(
        r#"SELECT tax_profile_id FROM service_packages
           WHERE id = $1 AND tax_profile_id IS NOT NULL
           UNION
           SELECT tax_profile_id FROM service_package_price_versions
           WHERE package_id = $1 AND tax_profile_id IS NOT NULL
           UNION
           SELECT tax_profile_id FROM service_package_items
           WHERE package_id = $1 AND tax_profile_id IS NOT NULL"#,
    )
    .bind(package_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, package_id = %package_id, "load package tax profiles in use");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load tax profile",
        )
    })
}

pub(super) async fn tax_profile_rate(
    state: &AppState,
    tax_profile_id: Option<Uuid>,
    kept: &[Uuid],
) -> Result<Decimal, axum::response::Response> {
    let Some(tax_profile_id) = tax_profile_id else {
        return Ok(Decimal::ZERO);
    };

    match sqlx::query_as::<_, (Decimal, bool)>(
        "SELECT vat_rate, is_active FROM tax_profiles WHERE id = $1",
    )
    .bind(tax_profile_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some((rate, active))) if active || kept.contains(&tax_profile_id) => Ok(rate),
        Ok(Some(_)) => Err(tax_profile_inactive()),
        Ok(None) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Tax profile not found",
        )),
        Err(e) => {
            tracing::error!(error = %e, tax_profile_id = %tax_profile_id, "load package tax profile");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load tax profile",
            ))
        }
    }
}

pub(super) fn compute_price_parts(
    base_price_net: Decimal,
    vat_rate: Decimal,
) -> (Decimal, Decimal, Decimal) {
    let amounts = money::line_amounts(Decimal::ONE, base_price_net, vat_rate, Decimal::ZERO);
    (amounts.net, amounts.vat, amounts.gross)
}

pub(super) struct PatientPackageContext {
    pub(super) package_id: Uuid,
    pub(super) status: String,
    pub(super) order_id: Option<Uuid>,
    pub(super) starts_on: Option<NaiveDate>,
    pub(super) ends_on: Option<NaiveDate>,
    pub(super) has_items: bool,
}

#[derive(Deserialize)]
pub(super) struct SetOrderSubscriptionRequest {
    pub(super) package_id: Option<Uuid>,
    pub(super) starts_on: Option<String>,
    pub(super) ends_on: Option<String>,
}
