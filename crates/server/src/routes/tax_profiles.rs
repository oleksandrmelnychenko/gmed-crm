#![allow(clippy::result_large_err)]

use axum::{
    Json, Router,
    extract::{Extension, Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/tax-profiles",
            get(list_tax_profiles).post(create_tax_profile),
        )
        .route(
            "/tax-profiles/{profile_id}",
            post(update_tax_profile).delete(delete_tax_profile),
        )
        .route("/tax-profiles/catalog", get(list_catalog_tax_profiles))
}

/// Profiles the server resolves by key (VAT of order amendments); they are
/// never removed from the catalogue.
const SYSTEM_TAX_PROFILE_KEYS: [&str; 4] = [
    "standard_vat",
    "termin_fee_0",
    "vat_exempt_0",
    "pass_through_0",
];

/// How many records name a tax profile: catalogue rows and their price
/// history, order lines, service groups, amendments, patient packages and
/// consumptions (snapshots), and the line JSON of quotes, quote versions,
/// invoices, storno documents and credit notes. `id` is the SQL expression
/// of the profile id. A profile with any use is archived, never deleted
/// (GoBD: what an invoice used stays).
fn tax_profile_usage_sql(id: &str) -> String {
    format!(
        r#"(
            (SELECT COUNT(*) FROM agency_service_catalog WHERE tax_profile_id = {id})
          + (SELECT COUNT(*) FROM service_packages WHERE tax_profile_id = {id})
          + (SELECT COUNT(*) FROM service_package_items WHERE tax_profile_id = {id})
          + (SELECT COUNT(*) FROM service_package_price_versions WHERE tax_profile_id = {id})
          + (SELECT COUNT(*) FROM order_leistungen WHERE tax_profile_id = {id})
          + (SELECT COUNT(*) FROM order_service_groups WHERE tax_profile_id = {id})
          + (SELECT COUNT(*) FROM order_amendments WHERE tax_profile_id = {id})
          + (SELECT COUNT(*) FROM patient_service_packages WHERE tax_profile_id_snapshot = {id})
          + (SELECT COUNT(*) FROM service_package_consumptions WHERE tax_profile_id_snapshot = {id})
          + (SELECT COUNT(*) FROM quotes
             WHERE line_items @> jsonb_build_array(jsonb_build_object('tax_profile_id', {id}::text)))
          + (SELECT COUNT(*) FROM quote_versions
             WHERE line_items @> jsonb_build_array(jsonb_build_object('tax_profile_id', {id}::text)))
          + (SELECT COUNT(*) FROM invoices
             WHERE line_items @> jsonb_build_array(jsonb_build_object('tax_profile_id', {id}::text)))
          + (SELECT COUNT(*) FROM invoice_storno_documents
             WHERE line_items @> jsonb_build_array(jsonb_build_object('tax_profile_id', {id}::text)))
          + (SELECT COUNT(*) FROM invoice_credit_note_transactions
             WHERE line_items @> jsonb_build_array(jsonb_build_object('tax_profile_id', {id}::text)))
        )::BIGINT"#
    )
}

fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct CreateTaxProfileRequest {
    profile_key: String,
    name: String,
    description: Option<String>,
    vat_rate: Option<Decimal>,
    vat_category: Option<String>,
    is_default: Option<bool>,
    is_active: Option<bool>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    /// German reason printed for lines of the profile without VAT (BT-120,
    /// QA3 B S2-2). Left out: unchanged on update; null or empty: none.
    #[serde(default)]
    exemption_reason: Option<serde_json::Value>,
    /// VATEX code of the reason (BT-121), same rules.
    #[serde(default)]
    exemption_reason_code: Option<serde_json::Value>,
}

/// An optional text field of a request: `None` when left out, `Some(None)`
/// to clear it, `Some(Some(text))` to set it.
fn optional_text_field(value: Option<&serde_json::Value>) -> Option<Option<String>> {
    value.map(|value| normalize_optional(value.as_str()))
}

/// The reason fields of a request, checked: `(reason, code)` as
/// [`optional_text_field`]; a code must be a VATEX code.
#[allow(clippy::type_complexity)]
fn exemption_fields(
    body: &CreateTaxProfileRequest,
) -> Result<(Option<Option<String>>, Option<Option<String>>), axum::response::Response> {
    let reason = optional_text_field(body.exemption_reason.as_ref());
    let code = optional_text_field(body.exemption_reason_code.as_ref())
        .map(|code| code.map(|code| code.to_uppercase()));
    if let Some(Some(code)) = &code
        && !valid_exemption_code(code)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "exemption_reason_code must be a VATEX code",
        ));
    }
    if reason
        .as_ref()
        .is_some_and(|reason| reason.as_ref().is_some_and(|text| text.len() > 300))
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "exemption_reason is too long",
        ));
    }
    Ok((reason, code))
}

/// A VATEX code (CEF code list, e.g. `VATEX-EU-132`), upper case.
fn valid_exemption_code(code: &str) -> bool {
    code.starts_with("VATEX-")
        && code.len() <= 32
        && code
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '-')
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error").to_lowercase(),
            "message": message,
        })),
    )
        .into_response()
}

fn can_read_tax_profiles(role: Role) -> bool {
    // Staff editing order positions pick their tax profile (owner 2026-11-19).
    role.can(Capability::InvoicesView) || role.can(Capability::OrdersEdit)
}

fn can_manage_tax_profiles(role: Role) -> bool {
    role.can(Capability::CompanyFinanceEdit)
}

fn decimal_to_string(value: Decimal) -> String {
    value.round_commercial(2).normalize().to_string()
}

fn normalize_required_key(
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

fn normalize_required_text(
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

fn normalize_optional(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn parse_optional_date(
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

/// Error code of a VAT rate outside 0–100 %; the finance catalogue maps it.
const VAT_RATE_OUT_OF_RANGE: &str = "vat_rate_out_of_range";

/// A VAT rate of a profile: 0 to 100 %, rounded to cents. German rates are
/// 0, 7 and 19 %; anything above 100 % is a typing error that would end up on
/// invoices of every service using the profile.
fn validated_vat_rate(value: Option<Decimal>) -> Result<Decimal, axum::response::Response> {
    let vat_rate = value.unwrap_or(Decimal::ZERO).round_commercial(2);
    if vat_rate < Decimal::ZERO || vat_rate > Decimal::ONE_HUNDRED {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": VAT_RATE_OUT_OF_RANGE,
                "message": "vat_rate must be between 0 and 100",
            })),
        )
            .into_response());
    }
    Ok(vat_rate)
}

fn valid_vat_category(value: &str) -> bool {
    matches!(
        value,
        "standard" | "zero_rated" | "exempt" | "reverse_charge" | "custom" | "pass_through"
    )
}

async fn list_tax_profiles(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if !can_read_tax_profiles(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let sql = format!(
        r#"SELECT tp.id, tp.profile_key, tp.name, tp.description, tp.vat_rate, tp.vat_category,
                  tp.exemption_reason, tp.exemption_reason_code, tp.is_default, tp.is_active, tp.valid_from, tp.valid_to, tp.created_at,
                  tp.updated_at, {usage} AS usage_count
           FROM tax_profiles tp
           ORDER BY tp.is_default DESC, tp.is_active DESC, tp.profile_key"#,
        usage = tax_profile_usage_sql("tp.id"),
    );
    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql)).fetch_all(&state.db).await {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "profile_key": row.try_get::<String, _>("profile_key").unwrap_or_default(),
                        "name": row.try_get::<String, _>("name").unwrap_or_default(),
                        "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                        "vat_rate": decimal_to_string(row.try_get::<Decimal, _>("vat_rate").unwrap_or(Decimal::ZERO)),
                        "vat_category": row.try_get::<String, _>("vat_category").unwrap_or_default(),
                        "exemption_reason": row.try_get::<Option<String>, _>("exemption_reason").unwrap_or_default(),
                        "exemption_reason_code": row.try_get::<Option<String>, _>("exemption_reason_code").unwrap_or_default(),
                        "is_default": row.try_get::<bool, _>("is_default").unwrap_or(false),
                        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
                        "usage_count": row.try_get::<i64, _>("usage_count").unwrap_or_default(),
                        "is_system": SYSTEM_TAX_PROFILE_KEYS.contains(&row.try_get::<String, _>("profile_key").unwrap_or_default().as_str()),
                        "valid_from": row.try_get::<chrono::NaiveDate, _>("valid_from").map(|value| value.to_string()).unwrap_or_default(),
                        "valid_to": row.try_get::<Option<chrono::NaiveDate>, _>("valid_to").unwrap_or_default().map(|value| value.to_string()),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "list tax profiles");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load tax profiles")
        }
    }
}

async fn create_tax_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Result<Json<CreateTaxProfileRequest>, JsonRejection>,
) -> axum::response::Response {
    if !can_manage_tax_profiles(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };

    let profile_key = match normalize_required_key(&body.profile_key, "profile_key") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let name = match normalize_required_text(&body.name, "name") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let vat_rate = match validated_vat_rate(body.vat_rate) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let vat_category = body
        .vat_category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("custom")
        .to_string();
    if !valid_vat_category(&vat_category) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid vat_category");
    }
    let valid_from = match parse_optional_date(body.valid_from.as_deref(), "valid_from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let valid_to = match parse_optional_date(body.valid_to.as_deref(), "valid_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let effective_valid_from = valid_from.unwrap_or_else(crate::app_time::today);
    if let Some(to) = valid_to
        && to < effective_valid_from
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "valid_to cannot be earlier than valid_from",
        );
    }
    let is_default = body.is_default.unwrap_or(false);
    let is_active = body.is_active.unwrap_or(true);
    if is_default && !is_active {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Default tax profile must be active",
        );
    }
    let (exemption_reason, exemption_code) = match exemption_fields(&body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin create tax profile");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create tax profile",
            );
        }
    };

    if is_default
        && let Err(e) =
            sqlx::query("UPDATE tax_profiles SET is_default = false WHERE is_default = true")
                .execute(&mut *tx)
                .await
    {
        tracing::error!(error = %e, "clear default tax profile");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update tax profile defaults",
        );
    }

    let row = match sqlx::query(
        r#"INSERT INTO tax_profiles (
                profile_key, name, description, vat_rate, vat_category,
                is_default, is_active, valid_from, valid_to,
                exemption_reason, exemption_reason_code
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
           RETURNING id"#,
    )
    .bind(&profile_key)
    .bind(&name)
    .bind(normalize_optional(body.description.as_deref()))
    .bind(vat_rate)
    .bind(&vat_category)
    .bind(is_default)
    .bind(is_active)
    .bind(effective_valid_from)
    .bind(valid_to)
    .bind(exemption_reason.flatten())
    .bind(exemption_code.flatten())
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(StatusCode::CONFLICT, "Tax profile already exists");
        }
        Err(e) => {
            tracing::error!(error = %e, "create tax profile");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create tax profile",
            );
        }
    };
    let profile_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
    if let Err(e) = crate::audit::write_in_transaction(
        &mut tx,
        &crate::audit::domain_event(
            "create_tax_profile",
            Some(auth.user_id),
            "tax_profile",
            Some(profile_id),
            serde_json::json!({
                "profile_key": profile_key,
                "name": name,
                "vat_rate": decimal_to_string(vat_rate),
                "vat_category": vat_category,
                "is_default": is_default,
                "is_active": is_active,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, profile_id = %profile_id, "audit create tax profile");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create tax profile",
        );
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit create tax profile");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create tax profile",
        );
    }

    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": profile_id,
        })),
    )
        .into_response()
}

async fn update_tax_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(profile_id): Path<Uuid>,
    body: Result<Json<CreateTaxProfileRequest>, JsonRejection>,
) -> axum::response::Response {
    if !can_manage_tax_profiles(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };

    let profile_key = match normalize_required_key(&body.profile_key, "profile_key") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let name = match normalize_required_text(&body.name, "name") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let vat_rate = match validated_vat_rate(body.vat_rate) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let vat_category = body
        .vat_category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("custom")
        .to_string();
    if !valid_vat_category(&vat_category) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid vat_category");
    }
    let valid_from = match parse_optional_date(body.valid_from.as_deref(), "valid_from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let valid_to = match parse_optional_date(body.valid_to.as_deref(), "valid_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let (exemption_reason, exemption_code) = match exemption_fields(&body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, profile_id = %profile_id, "begin update tax profile");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update tax profile",
            );
        }
    };

    let current = match sqlx::query(
        r#"SELECT profile_key, vat_rate, vat_category, exemption_reason, exemption_reason_code,
                  is_default, is_active, valid_from
           FROM tax_profiles
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(profile_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Tax profile not found"),
        Err(e) => {
            tracing::error!(error = %e, profile_id = %profile_id, "lock tax profile for update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update tax profile",
            );
        }
    };
    let current_key = current
        .try_get::<String, _>("profile_key")
        .unwrap_or_default();
    let current_vat_rate = current
        .try_get::<Decimal, _>("vat_rate")
        .unwrap_or(Decimal::ZERO)
        .round_commercial(2);
    let current_vat_category = current
        .try_get::<String, _>("vat_category")
        .unwrap_or_default();
    let current_exemption_reason = current
        .try_get::<Option<String>, _>("exemption_reason")
        .unwrap_or_default();
    let current_exemption_code = current
        .try_get::<Option<String>, _>("exemption_reason_code")
        .unwrap_or_default();
    let current_default = current.try_get::<bool, _>("is_default").unwrap_or(false);
    let current_active = current.try_get::<bool, _>("is_active").unwrap_or(true);
    let current_valid_from = current
        .try_get::<NaiveDate, _>("valid_from")
        .unwrap_or_else(|_| crate::app_time::today());
    let is_default = body.is_default.unwrap_or(current_default);
    let is_active = body.is_active.unwrap_or(current_active);

    if SYSTEM_TAX_PROFILE_KEYS.contains(&current_key.as_str()) {
        if profile_key != current_key {
            return coded_err(
                StatusCode::CONFLICT,
                "tax_profile_system",
                "System tax profile keys cannot be renamed",
            );
        }
        if !is_active {
            return coded_err(
                StatusCode::CONFLICT,
                "tax_profile_system",
                "System tax profiles cannot be deactivated",
            );
        }
    }

    let next_exemption_reason = match &exemption_reason {
        Some(value) => value.clone(),
        None => current_exemption_reason.clone(),
    };
    let next_exemption_code = match &exemption_code {
        Some(value) => value.clone(),
        None => current_exemption_code.clone(),
    };
    let changes_tax_semantics = profile_key != current_key
        || vat_rate != current_vat_rate
        || vat_category != current_vat_category
        || next_exemption_reason != current_exemption_reason
        || next_exemption_code != current_exemption_code;
    if changes_tax_semantics {
        let usage_count = match sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
            "SELECT {}",
            tax_profile_usage_sql("$1::uuid")
        )))
        .bind(profile_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(count) => count,
            Err(e) => {
                tracing::error!(error = %e, profile_id = %profile_id, "count tax profile usage on update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update tax profile",
                );
            }
        };
        if usage_count > 0 {
            return coded_err(
                StatusCode::CONFLICT,
                "tax_profile_in_use",
                "This tax profile is already in use; create a new tax profile instead of modifying its rate or exemption rules",
            );
        }
    }
    if is_default && !is_active {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Default tax profile must be active",
        );
    }
    let effective_valid_from = valid_from.unwrap_or(current_valid_from);
    if let Some(to) = valid_to
        && to < effective_valid_from
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "valid_to cannot be earlier than valid_from",
        );
    }
    if current_default && !is_default {
        let has_other_active_default = match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM tax_profiles WHERE id <> $1 AND is_default = true AND is_active = true)",
        )
        .bind(profile_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, profile_id = %profile_id, "check remaining default tax profile");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update tax profile",
                );
            }
        };
        if !has_other_active_default {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Choose another default tax profile instead of removing the current default",
            );
        }
    }

    if is_default
        && let Err(e) = sqlx::query("UPDATE tax_profiles SET is_default = false WHERE id <> $1")
            .bind(profile_id)
            .execute(&mut *tx)
            .await
    {
        tracing::error!(error = %e, profile_id = %profile_id, "clear default tax profiles");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update tax profile defaults",
        );
    }

    let result = match sqlx::query(
        r#"UPDATE tax_profiles
           SET profile_key = $2,
               name = $3,
               description = $4,
               vat_rate = $5,
               vat_category = $6,
               is_default = $7,
               is_active = $8,
               valid_from = COALESCE($9, valid_from),
               valid_to = $10,
               exemption_reason = CASE WHEN $11 THEN $12 ELSE exemption_reason END,
               exemption_reason_code = CASE WHEN $13 THEN $14 ELSE exemption_reason_code END
           WHERE id = $1"#,
    )
    .bind(profile_id)
    .bind(&profile_key)
    .bind(&name)
    .bind(normalize_optional(body.description.as_deref()))
    .bind(vat_rate)
    .bind(&vat_category)
    .bind(is_default)
    .bind(is_active)
    .bind(valid_from)
    .bind(valid_to)
    .bind(exemption_reason.is_some())
    .bind(exemption_reason.flatten())
    .bind(exemption_code.is_some())
    .bind(exemption_code.flatten())
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(StatusCode::CONFLICT, "Tax profile already exists");
        }
        Err(e) => {
            tracing::error!(error = %e, profile_id = %profile_id, "update tax profile");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update tax profile",
            );
        }
    };
    if result.rows_affected() == 0 {
        return err(StatusCode::NOT_FOUND, "Tax profile not found");
    }
    if let Err(e) = crate::audit::write_in_transaction(
        &mut tx,
        &crate::audit::domain_event(
            "update_tax_profile",
            Some(auth.user_id),
            "tax_profile",
            Some(profile_id),
            serde_json::json!({
                "profile_key": profile_key,
                "name": name,
                "vat_rate": decimal_to_string(vat_rate),
                "vat_category": vat_category,
                "is_default": is_default,
                "is_active": is_active,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, profile_id = %profile_id, "audit update tax profile");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update tax profile",
        );
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, profile_id = %profile_id, "commit update tax profile");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update tax profile",
        );
    }

    Json(serde_json::json!({
        "id": profile_id,
    }))
    .into_response()
}

async fn list_catalog_tax_profiles(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if !can_read_tax_profiles(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    // `effective_vat_rate` is the rate a new order line of the service is
    // billed with: the price version valid today (the one order lines take),
    // else the catalog rate. The catalog's own `vat_rate` can be an old value
    // that the price versions replaced.
    match sqlx::query(
        r#"SELECT c.id, c.service_key, c.service_name, c.vat_rate, c.vat_source,
                  tp.id AS tax_profile_id, tp.profile_key, tp.name AS tax_profile_name,
                  tp.vat_rate AS tax_profile_vat_rate,
                  COALESCE(price.vat_rate, c.vat_rate) AS effective_vat_rate
           FROM agency_service_catalog c
           LEFT JOIN tax_profiles tp ON tp.id = c.tax_profile_id
           LEFT JOIN LATERAL (
               SELECT version.vat_rate
               FROM agency_service_price_versions version
               WHERE version.agency_service_id = c.id
                 AND version.valid_from <= $1
                 AND (version.valid_to IS NULL OR version.valid_to >= $1)
               ORDER BY version.valid_from DESC, version.created_at DESC
               LIMIT 1
           ) price ON true
           WHERE c.is_active = true
           ORDER BY c.service_key"#,
    )
    .bind(crate::app_time::today())
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    serde_json::json!({
                        "catalog_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "service_key": row.try_get::<String, _>("service_key").unwrap_or_default(),
                        "service_name": row.try_get::<String, _>("service_name").unwrap_or_default(),
                        "vat_rate": decimal_to_string(row.try_get::<Decimal, _>("vat_rate").unwrap_or(Decimal::ZERO)),
                        "effective_vat_rate": decimal_to_string(row.try_get::<Decimal, _>("effective_vat_rate").unwrap_or(Decimal::ZERO)),
                        "vat_source": row.try_get::<String, _>("vat_source").unwrap_or_else(|_| "catalog".to_string()),
                        "tax_profile_id": row.try_get::<Option<Uuid>, _>("tax_profile_id").unwrap_or_default(),
                        "tax_profile_key": row.try_get::<Option<String>, _>("profile_key").unwrap_or_default(),
                        "tax_profile_name": row.try_get::<Option<String>, _>("tax_profile_name").unwrap_or_default(),
                        "tax_profile_vat_rate": row.try_get::<Option<Decimal>, _>("tax_profile_vat_rate").unwrap_or_default().map(decimal_to_string),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "list catalog tax profiles");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load catalog tax profiles",
            )
        }
    }
}

/// Removes a tax profile from the finance catalogue: deleted when nothing
/// names it, otherwise archived (inactive, valid until today) so quotes,
/// invoices and price history keep it. The default profile and the profiles
/// the server resolves by key are refused.
async fn delete_tax_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(profile_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_manage_tax_profiles(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let failed = |error: sqlx::Error, step: &str| {
        tracing::error!(%error, %profile_id, step, "remove tax profile");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to remove tax profile",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin"),
    };
    let profile = match sqlx::query(
        "SELECT profile_key, is_default, is_active FROM tax_profiles WHERE id = $1 FOR UPDATE",
    )
    .bind(profile_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Tax profile not found"),
        Err(error) => return failed(error, "lock"),
    };
    let profile_key = profile
        .try_get::<String, _>("profile_key")
        .unwrap_or_default();
    if SYSTEM_TAX_PROFILE_KEYS.contains(&profile_key.as_str()) {
        return coded_err(
            StatusCode::CONFLICT,
            "tax_profile_system",
            "This tax profile is used by the system and cannot be removed",
        );
    }
    if profile.try_get::<bool, _>("is_default").unwrap_or(false)
        && profile.try_get::<bool, _>("is_active").unwrap_or(false)
    {
        return coded_err(
            StatusCode::CONFLICT,
            "tax_profile_default",
            "The default tax profile cannot be removed; choose another default first",
        );
    }
    let usage_count = match sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
        "SELECT {}",
        tax_profile_usage_sql("$1::uuid")
    )))
    .bind(profile_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(count) => count,
        Err(error) => return failed(error, "count usage"),
    };
    let today = crate::app_time::today();
    let action = if usage_count > 0 {
        if let Err(error) = sqlx::query(
            r#"UPDATE tax_profiles
               SET is_active = false,
                   is_default = false,
                   valid_to = CASE
                       WHEN valid_to IS NULL OR valid_to > $2 THEN $2
                       ELSE valid_to
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(profile_id)
        .bind(today)
        .execute(&mut *tx)
        .await
        {
            return failed(error, "archive");
        }
        "archived"
    } else {
        if let Err(error) = sqlx::query("DELETE FROM tax_profiles WHERE id = $1")
            .bind(profile_id)
            .execute(&mut *tx)
            .await
        {
            return failed(error, "delete");
        }
        "deleted"
    };
    if let Err(error) = crate::audit::write_in_transaction(
        &mut tx,
        &crate::audit::domain_event(
            if action == "archived" {
                "archive_tax_profile"
            } else {
                "delete_tax_profile"
            },
            Some(auth.user_id),
            "tax_profile",
            Some(profile_id),
            serde_json::json!({
                "profile_key": profile_key,
                "action": action,
                "usage_count": usage_count,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit");
    }
    if let Err(error) = tx.commit().await {
        return failed(error, "commit");
    }
    Json(serde_json::json!({
        "ok": true,
        "action": action,
        "usage_count": usage_count,
    }))
    .into_response()
}
