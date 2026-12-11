#![allow(clippy::result_large_err)]

use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::Value;
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding};
use crate::routes::me::resolve_self_patient_id;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

/// The account type a package stands for (owner decision 2026-10-05): the
/// three tariffs GMED One, GMED Reserve (any age variant) and the
/// organisation of a treatment; anything else is `other`.
pub(crate) fn subscription_kind(package_key: &str) -> &'static str {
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

/// What a consumption (alias `spc`) takes of its item's quota. A decline takes
/// back the overage only: the included part was used, so the next use stays
/// overage; declining the whole consumption gave the quota back (QA 2026-11-01,
/// T3-3). A consumption without overage was declined as a whole and took nothing.
/// Staff, portal and the overage calculation all read this.
pub(crate) const COUNTED_QUANTITY_SQL: &str = "CASE
    WHEN spc.approval_status <> 'declined' THEN spc.quantity
    WHEN spc.overage_quantity > 0 THEN spc.quantity - spc.overage_quantity
    ELSE 0
END";

/// Gross of the overage of a consumption (alias `spc`), rounded like its
/// invoice line (`money::line_amounts`).
const OVERAGE_GROSS_SQL: &str = "ROUND(spc.overage_quantity * spc.unit_price_net_snapshot, 2)
    + ROUND(
        ROUND(spc.overage_quantity * spc.unit_price_net_snapshot, 2)
            * spc.vat_rate_snapshot / 100,
        2
    )";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me/subscriptions", get(list_my_subscriptions))
        .route(
            "/service-packages",
            get(list_service_packages).post(create_service_package),
        )
        .route(
            "/service-packages/{package_id}",
            post(update_service_package).delete(delete_service_package),
        )
        .route(
            "/service-packages/{package_id}/price-versions",
            post(create_service_package_price_version),
        )
        .route(
            "/service-packages/{package_id}/price-versions/{price_version_id}",
            post(update_service_package_price_version).delete(delete_service_package_price_version),
        )
        .route(
            "/orders/{order_id}/subscription",
            get(get_order_subscription).post(set_order_subscription),
        )
        .route(
            "/patients/{patient_id}/service-packages",
            get(list_patient_service_packages).post(assign_patient_service_package),
        )
        .route(
            "/patients/{patient_id}/service-packages/{patient_service_package_id}/consume",
            post(create_package_consumption),
        )
        .route(
            "/patients/{patient_id}/service-packages/{patient_service_package_id}/overage-approval",
            post(update_overage_approval),
        )
}

#[derive(Deserialize)]
struct ServicePackageItemInput {
    id: Option<Uuid>,
    agency_service_id: Option<Uuid>,
    agency_service_price_version_id: Option<Uuid>,
    service_key: Option<String>,
    description: String,
    included_quantity: Option<Decimal>,
    unit_label: Option<String>,
    overage_unit_price_net: Option<Decimal>,
    tax_profile_id: Option<Uuid>,
    requires_patient_approval: Option<bool>,
}

#[derive(Deserialize)]
struct UpsertServicePackageRequest {
    package_key: String,
    name: String,
    description: Option<String>,
    currency: Option<String>,
    base_price_net: Option<Decimal>,
    tax_profile_id: Option<Uuid>,
    is_active: Option<bool>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    items: Option<Vec<ServicePackageItemInput>>,
}

#[derive(Deserialize)]
struct CreateServicePackagePriceVersionRequest {
    name: String,
    base_price_net: Decimal,
    currency: Option<String>,
    tax_profile_id: Option<Uuid>,
    valid_from: String,
    valid_to: Option<String>,
}

#[derive(Deserialize)]
struct AssignPatientPackageRequest {
    package_id: Uuid,
    order_id: Option<Uuid>,
    status: Option<String>,
    starts_on: Option<String>,
    ends_on: Option<String>,
    payer_contact_name: Option<String>,
    payer_contact_email: Option<String>,
    payer_contact_phone: Option<String>,
    payer_contact_relationship: Option<String>,
    portal_visible: Option<bool>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct CreatePackageConsumptionRequest {
    package_item_id: Option<Uuid>,
    order_id: Option<Uuid>,
    order_leistung_id: Option<Uuid>,
    quantity: Decimal,
    notes: Option<String>,
}

struct PackageItemConsumptionContext {
    id: Uuid,
    included_quantity: Decimal,
    requires_patient_approval: bool,
    agency_service_price_version_id: Option<Uuid>,
    unit_price_net: Decimal,
    currency: String,
    vat_rate: Decimal,
    tax_profile_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct UpdateOverageApprovalRequest {
    package_item_id: Option<Uuid>,
    approval_status: String,
    notes: Option<String>,
    /// Takes back an approved overage no invoice bills: `declined` with a reason.
    #[serde(default)]
    withdraw_approved: bool,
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

fn can_read_packages(role: Role) -> bool {
    role.can(Capability::InvoicesView)
}

fn can_manage_package_catalog(role: Role) -> bool {
    role.can(Capability::CompanyFinanceEdit)
}

fn can_manage_patient_packages(role: Role) -> bool {
    role.can(Capability::InvoicesCreate)
}

fn is_valid_patient_package_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "active" | "paused" | "completed" | "cancelled"
    )
}

fn is_valid_approval_status(value: &str) -> bool {
    matches!(value, "approved" | "declined")
}

async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    super::patients::ensure_billing_patient_access(state, auth, patient_id).await
}

fn decimal_to_string(value: Decimal) -> String {
    money::money_string(value)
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

/// An archived tax profile chosen for a new price, package or line: the
/// archive dialog promises it can no longer be chosen (QA round 14). Entries
/// that already carry it keep it.
fn tax_profile_inactive() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "tax_profile_inactive",
            "message": "This tax profile is archived and cannot be chosen for new entries",
        })),
    )
        .into_response()
}

/// The tax profiles a package already uses (its own, its price versions',
/// its lines'): keeping one of them on an edit is no new use of it.
async fn package_tax_profiles_in_use(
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

/// The VAT rate of `tax_profile_id`; an archived profile only when it is one
/// of `kept`, the profiles the edited entry already has.
async fn tax_profile_rate(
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

fn compute_price_parts(base_price_net: Decimal, vat_rate: Decimal) -> (Decimal, Decimal, Decimal) {
    let amounts = money::line_amounts(Decimal::ONE, base_price_net, vat_rate, Decimal::ZERO);
    (amounts.net, amounts.vat, amounts.gross)
}

async fn load_service_package_payloads(
    state: &AppState,
    package_id: Option<Uuid>,
) -> Result<Vec<Value>, axum::response::Response> {
    let package_rows = sqlx::query(
        r#"SELECT sp.id, sp.package_key, sp.name, sp.description,
                  COALESCE(current_price.currency, sp.currency) AS currency,
                  COALESCE(current_price.base_price_net, sp.base_price_net) AS base_price_net,
                  COALESCE(current_price.base_price_vat, sp.base_price_vat) AS base_price_vat,
                  COALESCE(current_price.base_price_gross, sp.base_price_gross) AS base_price_gross,
                  CASE
                      WHEN current_price.id IS NOT NULL THEN current_price.tax_profile_id
                      ELSE sp.tax_profile_id
                  END AS tax_profile_id,
                  sp.is_active,
                  COALESCE(current_price.valid_from, sp.valid_from) AS valid_from,
                  CASE
                      WHEN current_price.id IS NOT NULL THEN current_price.valid_to
                      ELSE sp.valid_to
                  END AS valid_to,
                  current_tax.profile_key AS tax_profile_key,
                  current_tax.name AS tax_profile_name,
                  current_tax.vat_rate AS tax_profile_vat_rate,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object(
                              'id', price.id,
                              'name', price.name,
                              'base_price_net', price.base_price_net::TEXT,
                              'base_price_vat', price.base_price_vat::TEXT,
                              'base_price_gross', price.base_price_gross::TEXT,
                              'currency', price.currency,
                              'tax_profile_id', price.tax_profile_id,
                              'tax_profile_key', price_tax.profile_key,
                              'tax_profile_name', price_tax.name,
                              'tax_profile_vat_rate', price_tax.vat_rate::TEXT,
                              'valid_from', price.valid_from,
                              'valid_to', price.valid_to,
                              'created_at', price.created_at
                          ) ORDER BY price.valid_from DESC, price.created_at DESC
                      )
                      FROM service_package_price_versions price
                      LEFT JOIN tax_profiles price_tax ON price_tax.id = price.tax_profile_id
                      WHERE price.package_id = sp.id
                  ), '[]'::jsonb) AS price_versions,
                  (
                      (SELECT COUNT(*) FROM patient_service_packages used WHERE used.package_id = sp.id)
                    + (SELECT COUNT(*) FROM lead_portal_plan_requests asked WHERE asked.package_id = sp.id)
                  )::BIGINT AS usage_count
           FROM service_packages sp
           LEFT JOIN LATERAL (
               SELECT version.id, version.base_price_net, version.base_price_vat,
                      version.base_price_gross, version.currency, version.tax_profile_id,
                      version.valid_from, version.valid_to
               FROM service_package_price_versions version
               WHERE version.package_id = sp.id
                 AND version.valid_from <= CURRENT_DATE
                 AND (version.valid_to IS NULL OR version.valid_to >= CURRENT_DATE)
               ORDER BY version.valid_from DESC, version.created_at DESC
               LIMIT 1
           ) current_price ON true
           LEFT JOIN tax_profiles current_tax
             ON current_tax.id = CASE
                 WHEN current_price.id IS NOT NULL THEN current_price.tax_profile_id
                 ELSE sp.tax_profile_id
             END
           WHERE ($1::uuid IS NULL OR sp.id = $1)
           ORDER BY sp.is_active DESC, sp.package_key"#,
    )
    .bind(package_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, package_id = ?package_id, "load service packages");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load service packages",
        )
    })?;

    let package_ids = package_rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect::<Vec<_>>();
    let mut items_by_package = HashMap::<Uuid, Vec<Value>>::new();

    if !package_ids.is_empty() {
        let item_rows = sqlx::query(
            r#"SELECT spi.id, spi.package_id, spi.agency_service_id,
                      spi.agency_service_price_version_id, spi.service_key,
                      spi.description, spi.included_quantity, spi.unit_label,
                      spi.overage_unit_price_net, spi.tax_profile_id,
                      spi.requires_patient_approval, spi.sort_order,
                      c.service_name AS agency_service_name,
                      CASE
                          WHEN pinned_price.id IS NOT NULL THEN pinned_price.unit_price
                          WHEN spi.overage_unit_price_net IS NOT NULL
                              THEN spi.overage_unit_price_net
                          WHEN current_price.id IS NOT NULL THEN current_price.unit_price
                          WHEN c.valid_from <= CURRENT_DATE
                               AND (c.valid_to IS NULL OR c.valid_to >= CURRENT_DATE)
                              THEN c.unit_price
                          ELSE NULL
                      END AS agency_service_unit_price,
                      CASE
                          WHEN pinned_price.id IS NOT NULL THEN pinned_price.currency
                          WHEN current_price.id IS NOT NULL THEN current_price.currency
                          WHEN c.valid_from <= CURRENT_DATE
                               AND (c.valid_to IS NULL OR c.valid_to >= CURRENT_DATE)
                              THEN c.currency
                          ELSE NULL
                      END AS agency_service_currency,
                      CASE
                          WHEN pinned_price.id IS NOT NULL THEN pinned_price.vat_rate
                          WHEN current_price.id IS NOT NULL THEN current_price.vat_rate
                          WHEN c.valid_from <= CURRENT_DATE
                               AND (c.valid_to IS NULL OR c.valid_to >= CURRENT_DATE)
                              THEN c.vat_rate
                          ELSE NULL
                      END AS agency_service_vat_rate,
                      tp.profile_key AS tax_profile_key,
                      tp.name AS tax_profile_name,
                      tp.vat_rate AS tax_profile_vat_rate
               FROM service_package_items spi
               LEFT JOIN agency_service_catalog c ON c.id = spi.agency_service_id
               LEFT JOIN agency_service_price_versions pinned_price
                 ON pinned_price.id = spi.agency_service_price_version_id
                AND pinned_price.agency_service_id = spi.agency_service_id
               LEFT JOIN LATERAL (
                   SELECT version.id, version.unit_price, version.currency, version.vat_rate
                   FROM agency_service_price_versions version
                   WHERE version.agency_service_id = spi.agency_service_id
                     AND version.valid_from <= CURRENT_DATE
                     AND (version.valid_to IS NULL OR version.valid_to >= CURRENT_DATE)
                   ORDER BY version.valid_from DESC, version.created_at DESC
                   LIMIT 1
               ) current_price ON true
               LEFT JOIN tax_profiles tp ON tp.id = spi.tax_profile_id
               WHERE spi.package_id = ANY($1)
               ORDER BY spi.sort_order, spi.created_at"#,
        )
        .bind(&package_ids)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "load service package items");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load service package items",
            )
        })?;

        for row in item_rows {
            let package_id = row.try_get::<Uuid, _>("package_id").unwrap_or_default();
            items_by_package.entry(package_id).or_default().push(serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "package_id": package_id,
                "agency_service_id": row.try_get::<Option<Uuid>, _>("agency_service_id").unwrap_or_default(),
                "agency_service_price_version_id": row.try_get::<Option<Uuid>, _>("agency_service_price_version_id").unwrap_or_default(),
                "agency_service_name": row.try_get::<Option<String>, _>("agency_service_name").unwrap_or_default(),
                "agency_service_unit_price": row.try_get::<Option<Decimal>, _>("agency_service_unit_price").unwrap_or_default().map(decimal_to_string),
                "agency_service_currency": row.try_get::<Option<String>, _>("agency_service_currency").unwrap_or_default(),
                "agency_service_vat_rate": row.try_get::<Option<Decimal>, _>("agency_service_vat_rate").unwrap_or_default().map(decimal_to_string),
                "service_key": row.try_get::<Option<String>, _>("service_key").unwrap_or_default(),
                "description": row.try_get::<String, _>("description").unwrap_or_default(),
                "included_quantity": decimal_to_string(row.try_get::<Decimal, _>("included_quantity").unwrap_or(Decimal::ZERO)),
                "unit_label": row.try_get::<String, _>("unit_label").unwrap_or_else(|_| "unit".to_string()),
                "overage_unit_price_net": row.try_get::<Option<Decimal>, _>("overage_unit_price_net").unwrap_or_default().map(decimal_to_string),
                "tax_profile_id": row.try_get::<Option<Uuid>, _>("tax_profile_id").unwrap_or_default(),
                "tax_profile_key": row.try_get::<Option<String>, _>("tax_profile_key").unwrap_or_default(),
                "tax_profile_name": row.try_get::<Option<String>, _>("tax_profile_name").unwrap_or_default(),
                "tax_profile_vat_rate": row.try_get::<Option<Decimal>, _>("tax_profile_vat_rate").unwrap_or_default().map(decimal_to_string),
                "requires_patient_approval": row.try_get::<bool, _>("requires_patient_approval").unwrap_or(false),
                "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or(0),
            }));
        }
    }

    Ok(package_rows
        .into_iter()
        .map(|row| {
            let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            serde_json::json!({
                "id": id,
                "package_key": row.try_get::<String, _>("package_key").unwrap_or_default(),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                "base_price_net": decimal_to_string(row.try_get::<Decimal, _>("base_price_net").unwrap_or(Decimal::ZERO)),
                "base_price_vat": decimal_to_string(row.try_get::<Decimal, _>("base_price_vat").unwrap_or(Decimal::ZERO)),
                "base_price_gross": decimal_to_string(row.try_get::<Decimal, _>("base_price_gross").unwrap_or(Decimal::ZERO)),
                "tax_profile_id": row.try_get::<Option<Uuid>, _>("tax_profile_id").unwrap_or_default(),
                "tax_profile_key": row.try_get::<Option<String>, _>("tax_profile_key").unwrap_or_default(),
                "tax_profile_name": row.try_get::<Option<String>, _>("tax_profile_name").unwrap_or_default(),
                "tax_profile_vat_rate": row.try_get::<Option<Decimal>, _>("tax_profile_vat_rate").unwrap_or_default().map(decimal_to_string),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
                "valid_from": row.try_get::<NaiveDate, _>("valid_from").map(|value| value.to_string()).unwrap_or_default(),
                "valid_to": row.try_get::<Option<NaiveDate>, _>("valid_to").unwrap_or_default().map(|value| value.to_string()),
                "price_versions": row.try_get::<Value, _>("price_versions").unwrap_or_else(|_| serde_json::json!([])),
                "usage_count": row.try_get::<i64, _>("usage_count").unwrap_or_default(),
                "items": items_by_package.remove(&id).unwrap_or_default(),
            })
        })
        .collect())
}

async fn replace_package_items(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    package_id: Uuid,
    items: &[ServicePackageItemInput],
) -> Result<(), sqlx::Error> {
    let mut retained_ids = Vec::with_capacity(items.len());

    for (index, item) in items.iter().enumerate() {
        let description = item.description.trim();
        let service_key = normalize_optional(item.service_key.as_deref());
        let unit_label =
            normalize_optional(item.unit_label.as_deref()).unwrap_or_else(|| "unit".to_string());
        let item_id = if let Some(item_id) = item.id {
            let result = sqlx::query(
                r#"UPDATE service_package_items
                   SET agency_service_id = $3,
                       agency_service_price_version_id = $4,
                       service_key = $5,
                       description = $6,
                       included_quantity = $7,
                       unit_label = $8,
                       overage_unit_price_net = $9,
                       tax_profile_id = $10,
                       requires_patient_approval = $11,
                       sort_order = $12
                   WHERE id = $1 AND package_id = $2"#,
            )
            .bind(item_id)
            .bind(package_id)
            .bind(item.agency_service_id)
            .bind(item.agency_service_price_version_id)
            .bind(service_key)
            .bind(description)
            .bind(
                item.included_quantity
                    .unwrap_or(Decimal::ONE)
                    .round_commercial(2),
            )
            .bind(unit_label)
            .bind(item.overage_unit_price_net.map(|value| value.round_cents()))
            .bind(item.tax_profile_id)
            .bind(item.requires_patient_approval.unwrap_or(false))
            .bind(index as i32)
            .execute(&mut **tx)
            .await?;

            if result.rows_affected() == 0 {
                return Err(sqlx::Error::RowNotFound);
            }

            item_id
        } else {
            let row = sqlx::query(
                r#"INSERT INTO service_package_items (
                        package_id, agency_service_id, agency_service_price_version_id,
                        service_key, description,
                        included_quantity, unit_label, overage_unit_price_net,
                        tax_profile_id, requires_patient_approval, sort_order
                   ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                   RETURNING id"#,
            )
            .bind(package_id)
            .bind(item.agency_service_id)
            .bind(item.agency_service_price_version_id)
            .bind(service_key)
            .bind(description)
            .bind(
                item.included_quantity
                    .unwrap_or(Decimal::ONE)
                    .round_commercial(2),
            )
            .bind(unit_label)
            .bind(item.overage_unit_price_net.map(|value| value.round_cents()))
            .bind(item.tax_profile_id)
            .bind(item.requires_patient_approval.unwrap_or(false))
            .bind(index as i32)
            .fetch_one(&mut **tx)
            .await?;

            row.try_get::<Uuid, _>("id")?
        };
        retained_ids.push(item_id);
    }

    sqlx::query(
        r#"DELETE FROM service_package_items spi
           WHERE spi.package_id = $1
             AND NOT (spi.id = ANY($2::uuid[]))
             AND NOT EXISTS (
                SELECT 1
                FROM service_package_consumptions spc
                WHERE spc.package_item_id = spi.id
             )"#,
    )
    .bind(package_id)
    .bind(&retained_ids)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

fn validate_package_items(
    items: &[ServicePackageItemInput],
) -> Result<(), axum::response::Response> {
    for item in items {
        if item.description.trim().is_empty() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Package item description is required",
            ));
        }
        if item.included_quantity.unwrap_or(Decimal::ONE) < Decimal::ZERO {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "included_quantity must be non-negative",
            ));
        }
        if item
            .overage_unit_price_net
            .is_some_and(|value| value < Decimal::ZERO)
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "overage_unit_price_net must be non-negative",
            ));
        }
        if item.agency_service_price_version_id.is_some() && item.overage_unit_price_net.is_some() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "agency_service_price_version_id and overage_unit_price_net are mutually exclusive",
            ));
        }
        if item.agency_service_price_version_id.is_some() && item.agency_service_id.is_none() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "agency_service_id is required for an explicit catalog price version",
            ));
        }
    }
    Ok(())
}

async fn validate_package_item_references(
    state: &AppState,
    package_id: Option<Uuid>,
    items: &[ServicePackageItemInput],
) -> Result<(), axum::response::Response> {
    let package_item_ids = items
        .iter()
        .filter_map(|item| item.id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !package_item_ids.is_empty() {
        let Some(package_id) = package_id else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Package item id is only valid when updating a service package",
            ));
        };
        let found = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM service_package_items WHERE package_id = $1 AND id = ANY($2)",
        )
        .bind(package_id)
        .bind(&package_item_ids)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, package_id = %package_id, "validate service package item ids");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate package item ids",
            )
        })?;
        if found != package_item_ids.len() as i64 {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Package item not found",
            ));
        }
    }

    let tax_profile_ids = items
        .iter()
        .filter_map(|item| item.tax_profile_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !tax_profile_ids.is_empty() {
        let found =
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM tax_profiles WHERE id = ANY($1)")
                .bind(&tax_profile_ids)
                .fetch_one(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "validate service package item tax profiles");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate package item tax profiles",
                    )
                })?;
        if found != tax_profile_ids.len() as i64 {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Package item tax profile not found",
            ));
        }
        // An archived profile stays on a line of this package that has it,
        // never on a new line (QA round 14).
        let archived = sqlx::query_scalar::<_, i64>(
            r#"SELECT COUNT(*) FROM tax_profiles profile
               WHERE profile.id = ANY($1) AND NOT profile.is_active
                 AND NOT EXISTS (
                     SELECT 1 FROM service_package_items item
                     WHERE item.package_id = $2 AND item.tax_profile_id = profile.id
                 )"#,
        )
        .bind(&tax_profile_ids)
        .bind(package_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "check archived package item tax profiles");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate package item tax profiles",
            )
        })?;
        if archived > 0 {
            return Err(tax_profile_inactive());
        }
    }

    let agency_service_ids = items
        .iter()
        .filter_map(|item| item.agency_service_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !agency_service_ids.is_empty() {
        let found = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM agency_service_catalog WHERE id = ANY($1)",
        )
        .bind(&agency_service_ids)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "validate service package item agency services");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate package item agency services",
            )
        })?;
        if found != agency_service_ids.len() as i64 {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Package item agency service not found",
            ));
        }
    }

    let price_version_ids = items
        .iter()
        .filter_map(|item| item.agency_service_price_version_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !price_version_ids.is_empty() {
        let rows = sqlx::query(
            "SELECT id, agency_service_id FROM agency_service_price_versions WHERE id = ANY($1)",
        )
        .bind(&price_version_ids)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "validate service package item price versions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate package item price versions",
            )
        })?;
        let versions_by_id = rows
            .into_iter()
            .filter_map(|row| {
                Some((
                    row.try_get::<Uuid, _>("id").ok()?,
                    row.try_get::<Uuid, _>("agency_service_id").ok()?,
                ))
            })
            .collect::<HashMap<_, _>>();

        for item in items {
            let Some(price_version_id) = item.agency_service_price_version_id else {
                continue;
            };
            let Some(expected_service_id) = item.agency_service_id else {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "agency_service_id is required for an explicit catalog price version",
                ));
            };
            if versions_by_id.get(&price_version_id) != Some(&expected_service_id) {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Agency service price version does not belong to package item service",
                ));
            }
        }
    }

    Ok(())
}

async fn list_service_packages(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    let priceless = !can_read_packages(auth.role);
    if priceless && !reads_package_catalog_without_prices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match load_service_package_payloads(&state, None).await {
        Ok(packages) if priceless => Json(
            packages
                .iter()
                // A retired package is no choice for the concierge.
                .filter(|package| package["is_active"].as_bool() == Some(true))
                .map(priceless_service_package)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Ok(packages) => Json(packages).into_response(),
        Err(resp) => resp,
    }
}

/// The concierge reads GMED's own service packages without any price (owner
/// decision 4 of 2026-11-12): name, description and what a package contains,
/// never amounts, VAT, tax profiles, price versions, price validity or usage.
fn reads_package_catalog_without_prices(role: Role) -> bool {
    role == Role::Concierge
}

/// Whitelists, so a price field added to the full answer later never leaks.
const PRICELESS_PACKAGE_FIELDS: &[&str] =
    &["id", "package_key", "name", "description", "is_active"];
const PRICELESS_PACKAGE_ITEM_FIELDS: &[&str] = &[
    "id",
    "package_id",
    "agency_service_id",
    "agency_service_name",
    "service_key",
    "description",
    "included_quantity",
    "unit_label",
    "requires_patient_approval",
    "sort_order",
];

fn pick_fields(value: &Value, fields: &[&str]) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    if let Some(object) = value.as_object() {
        for key in fields {
            if let Some(field) = object.get(*key) {
                out.insert((*key).to_string(), field.clone());
            }
        }
    }
    out
}

fn priceless_service_package(package: &Value) -> Value {
    let mut out = pick_fields(package, PRICELESS_PACKAGE_FIELDS);
    let items = package["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| Value::Object(pick_fields(item, PRICELESS_PACKAGE_ITEM_FIELDS)))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    out.insert("items".to_string(), Value::Array(items));
    Value::Object(out)
}

async fn create_service_package(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<UpsertServicePackageRequest>,
) -> axum::response::Response {
    if !can_manage_package_catalog(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let package_key = match normalize_required_key(&body.package_key, "package_key") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let name = match normalize_required_text(&body.name, "name") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_from = match parse_optional_date(body.valid_from.as_deref(), "valid_from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let valid_to = match parse_optional_date(body.valid_to.as_deref(), "valid_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let items = body.items.unwrap_or_default();
    if let Err(resp) = validate_package_items(&items) {
        return resp;
    }
    if let Err(resp) = validate_package_item_references(&state, None, &items).await {
        return resp;
    }
    let base_price_net = body.base_price_net.unwrap_or(Decimal::ZERO);
    if base_price_net < Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "base_price_net must be non-negative",
        );
    }
    let vat_rate = match tax_profile_rate(&state, body.tax_profile_id, &[]).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let (base_net, base_vat, base_gross) = compute_price_parts(base_price_net, vat_rate);
    let currency =
        normalize_optional(body.currency.as_deref()).unwrap_or_else(|| "EUR".to_string());

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin create service package");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create service package",
            );
        }
    };

    let row = match sqlx::query(
        r#"INSERT INTO service_packages (
                package_key, name, description, currency, base_price_net,
                base_price_vat, base_price_gross, tax_profile_id, is_active,
                valid_from, valid_to, created_by, updated_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, COALESCE($10, CURRENT_DATE), $11, $12, $12)
           RETURNING id"#,
    )
    .bind(package_key)
    .bind(&name)
    .bind(normalize_optional(body.description.as_deref()))
    .bind(&currency)
    .bind(base_net)
    .bind(base_vat)
    .bind(base_gross)
    .bind(body.tax_profile_id)
    .bind(body.is_active.unwrap_or(true))
    .bind(valid_from)
    .bind(valid_to)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(StatusCode::CONFLICT, "Service package already exists");
        }
        Err(e) => {
            tracing::error!(error = %e, "create service package");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create service package",
            );
        }
    };
    let package_id = row.try_get::<Uuid, _>("id").unwrap_or_default();

    if let Err(e) = sqlx::query(
        r#"INSERT INTO service_package_price_versions (
               package_id, name, base_price_net, base_price_vat, base_price_gross,
               currency, tax_profile_id, valid_from, valid_to, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, COALESCE($8, CURRENT_DATE), $9, $10)"#,
    )
    .bind(package_id)
    .bind(&name)
    .bind(base_net)
    .bind(base_vat)
    .bind(base_gross)
    .bind(&currency)
    .bind(body.tax_profile_id)
    .bind(valid_from)
    .bind(valid_to)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, package_id = %package_id, "create service package price version");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create service package",
        );
    }

    if let Err(e) = replace_package_items(&mut tx, package_id, &items).await {
        tracing::error!(error = %e, package_id = %package_id, "create service package items");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create service package items",
        );
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, package_id = %package_id, "commit create service package");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create service package",
        );
    }

    match load_service_package_payloads(&state, Some(package_id)).await {
        Ok(mut packages) => (
            StatusCode::CREATED,
            Json(
                packages
                    .pop()
                    .unwrap_or_else(|| serde_json::json!({ "id": package_id })),
            ),
        )
            .into_response(),
        Err(resp) => resp,
    }
}

async fn update_service_package(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(package_id): Path<Uuid>,
    Json(body): Json<UpsertServicePackageRequest>,
) -> axum::response::Response {
    if !can_manage_package_catalog(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let package_key = match normalize_required_key(&body.package_key, "package_key") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let name = match normalize_required_text(&body.name, "name") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_from = match parse_optional_date(body.valid_from.as_deref(), "valid_from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let valid_to = match parse_optional_date(body.valid_to.as_deref(), "valid_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let items = body.items.unwrap_or_default();
    if let Err(resp) = validate_package_items(&items) {
        return resp;
    }
    if let Err(resp) = validate_package_item_references(&state, Some(package_id), &items).await {
        return resp;
    }
    let base_price_net = body.base_price_net.unwrap_or(Decimal::ZERO);
    if base_price_net < Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "base_price_net must be non-negative",
        );
    }
    let kept = match package_tax_profiles_in_use(&state, package_id).await {
        Ok(kept) => kept,
        Err(resp) => return resp,
    };
    let vat_rate = match tax_profile_rate(&state, body.tax_profile_id, &kept).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let (base_net, base_vat, base_gross) = compute_price_parts(base_price_net, vat_rate);
    let currency =
        normalize_optional(body.currency.as_deref()).unwrap_or_else(|| "EUR".to_string());

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, package_id = %package_id, "begin update service package");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update service package",
            );
        }
    };

    let result = match sqlx::query(
        r#"UPDATE service_packages
           SET package_key = $2,
               name = $3,
               description = $4,
               currency = $5,
               base_price_net = $6,
               base_price_vat = $7,
               base_price_gross = $8,
               tax_profile_id = $9,
               is_active = $10,
               valid_from = COALESCE($11, valid_from),
               valid_to = $12,
               updated_by = $13
           WHERE id = $1"#,
    )
    .bind(package_id)
    .bind(package_key)
    .bind(&name)
    .bind(normalize_optional(body.description.as_deref()))
    .bind(&currency)
    .bind(base_net)
    .bind(base_vat)
    .bind(base_gross)
    .bind(body.tax_profile_id)
    .bind(body.is_active.unwrap_or(true))
    .bind(valid_from)
    .bind(valid_to)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(StatusCode::CONFLICT, "Service package already exists");
        }
        Err(e) => {
            tracing::error!(error = %e, package_id = %package_id, "update service package");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update service package",
            );
        }
    };
    if result.rows_affected() == 0 {
        return err(StatusCode::NOT_FOUND, "Service package not found");
    }

    if let Err(e) = sqlx::query(
        r#"INSERT INTO service_package_price_versions (
               package_id, name, base_price_net, base_price_vat, base_price_gross,
               currency, tax_profile_id, valid_from, valid_to, created_by
           )
           SELECT id, $2, $3, $4, $5, $6, $7, valid_from, valid_to, $8
           FROM service_packages
           WHERE id = $1
           ON CONFLICT (package_id, valid_from) DO UPDATE
           SET base_price_net = EXCLUDED.base_price_net,
               base_price_vat = EXCLUDED.base_price_vat,
               base_price_gross = EXCLUDED.base_price_gross,
               currency = EXCLUDED.currency,
               tax_profile_id = EXCLUDED.tax_profile_id,
               valid_to = EXCLUDED.valid_to,
               created_by = EXCLUDED.created_by,
               created_at = now()"#,
    )
    .bind(package_id)
    .bind(&name)
    .bind(base_net)
    .bind(base_vat)
    .bind(base_gross)
    .bind(&currency)
    .bind(body.tax_profile_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, package_id = %package_id, "save service package price version");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update service package",
        );
    }

    if let Err(e) = sqlx::query(
        r#"WITH ordered AS (
               SELECT id, LEAD(valid_from) OVER (ORDER BY valid_from, created_at, id) AS next_from
               FROM service_package_price_versions
               WHERE package_id = $1
           )
           UPDATE service_package_price_versions price
           SET valid_to = CASE
               WHEN ordered.next_from IS NOT NULL THEN ordered.next_from - 1
               ELSE price.valid_to
           END
           FROM ordered
           WHERE price.id = ordered.id"#,
    )
    .bind(package_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, package_id = %package_id, "normalize package prices after package update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update service package",
        );
    }

    if let Err(e) = sqlx::query(
        r#"WITH selected AS (
               SELECT base_price_net, base_price_vat, base_price_gross,
                      currency, tax_profile_id, valid_from, valid_to
               FROM service_package_price_versions
               WHERE package_id = $1
               ORDER BY
                   (valid_from <= CURRENT_DATE AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)) DESC,
                   valid_from DESC,
                   created_at DESC
               LIMIT 1
           )
           UPDATE service_packages package
           SET base_price_net = selected.base_price_net,
               base_price_vat = selected.base_price_vat,
               base_price_gross = selected.base_price_gross,
               currency = selected.currency,
               tax_profile_id = selected.tax_profile_id,
               valid_from = selected.valid_from,
               valid_to = selected.valid_to,
               updated_by = $2,
               updated_at = now()
           FROM selected
           WHERE package.id = $1"#,
    )
    .bind(package_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, package_id = %package_id, "sync package price after package update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update service package",
        );
    }

    if let Err(e) = replace_package_items(&mut tx, package_id, &items).await {
        tracing::error!(error = %e, package_id = %package_id, "update service package items");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update service package items",
        );
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, package_id = %package_id, "commit update service package");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update service package",
        );
    }

    match load_service_package_payloads(&state, Some(package_id)).await {
        Ok(mut packages) => Json(
            packages
                .pop()
                .unwrap_or_else(|| serde_json::json!({ "id": package_id })),
        )
        .into_response(),
        Err(resp) => resp,
    }
}

async fn save_service_package_price_version(
    state: &AppState,
    auth: &AuthUser,
    package_id: Uuid,
    price_version_id: Option<Uuid>,
    body: CreateServicePackagePriceVersionRequest,
) -> axum::response::Response {
    if !can_manage_package_catalog(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Price name is required");
    }
    if name.chars().count() > 160 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Price name cannot exceed 160 characters",
        );
    }
    if body.base_price_net < Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "base_price_net must be non-negative",
        );
    }
    let valid_from = match parse_optional_date(Some(body.valid_from.as_str()), "valid_from") {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "valid_from is required"),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let valid_to = match parse_optional_date(body.valid_to.as_deref(), "valid_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    if let Some(valid_to) = valid_to
        && valid_to < valid_from
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "valid_to cannot be earlier than valid_from",
        );
    }
    // A new price never takes an archived profile; an edited one may keep its own.
    let kept = match price_version_id {
        Some(price_version_id) => match sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT tax_profile_id FROM service_package_price_versions WHERE id = $1 AND package_id = $2",
        )
        .bind(price_version_id)
        .bind(package_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(kept) => kept.flatten().into_iter().collect::<Vec<_>>(),
            Err(error) => {
                tracing::error!(%error, %package_id, %price_version_id, "load price version tax profile");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save price version",
                );
            }
        },
        None => Vec::new(),
    };
    let vat_rate = match tax_profile_rate(state, body.tax_profile_id, &kept).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let (base_net, base_vat, base_gross) = compute_price_parts(body.base_price_net, vat_rate);
    let currency = normalize_optional(body.currency.as_deref())
        .unwrap_or_else(|| "EUR".to_string())
        .to_uppercase();
    if currency.len() > 8 {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "currency is too long");
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %package_id, "begin package price version save");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save price version",
            );
        }
    };
    match sqlx::query_scalar::<_, Uuid>("SELECT id FROM service_packages WHERE id = $1 FOR UPDATE")
        .bind(package_id)
        .fetch_optional(&mut *tx)
        .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Service package not found"),
        Err(error) => {
            tracing::error!(%error, %package_id, "lock package for price version save");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save price version",
            );
        }
    }

    let saved_id = if let Some(price_version_id) = price_version_id {
        // GoBD (QA C-03, 2026-11-12): a price a patient package was sold at
        // keeps its amount, VAT and currency; a new price is a new version.
        let current = match sqlx::query_as::<_, (Decimal, Decimal, String, bool)>(
            r#"SELECT price.base_price_net, price.base_price_vat, price.currency,
                      EXISTS (SELECT 1 FROM patient_service_packages sold
                              WHERE sold.package_price_version_id = price.id) AS used
               FROM service_package_price_versions price
               WHERE price.id = $1 AND price.package_id = $2
               FOR UPDATE OF price"#,
        )
        .bind(price_version_id)
        .bind(package_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Price version not found"),
            Err(error) => {
                tracing::error!(%error, %package_id, %price_version_id, "check package price version usage before update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save price version",
                );
            }
        };
        let (current_net, current_vat, current_currency, is_used) = current;
        if is_used
            && (current_net != base_net
                || current_vat != base_vat
                || !current_currency.eq_ignore_ascii_case(&currency))
        {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "price_version_used_locked",
                    "message": "This price version is already used; create a new price version instead",
                })),
            )
                .into_response();
        }
        match sqlx::query_scalar::<_, Uuid>(
            r#"UPDATE service_package_price_versions
               SET name = $3,
                   base_price_net = $4,
                   base_price_vat = $5,
                   base_price_gross = $6,
                   currency = $7,
                   tax_profile_id = $8,
                   valid_from = $9,
                   valid_to = $10,
                   created_by = $11,
                   created_at = now()
               WHERE id = $1 AND package_id = $2
               RETURNING id"#,
        )
        .bind(price_version_id)
        .bind(package_id)
        .bind(&name)
        .bind(base_net)
        .bind(base_vat)
        .bind(base_gross)
        .bind(&currency)
        .bind(body.tax_profile_id)
        .bind(valid_from)
        .bind(valid_to)
        .bind(auth.user_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(id)) => id,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Price version not found"),
            Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
                return err(StatusCode::CONFLICT, "A price already starts on this date");
            }
            Err(error) => {
                tracing::error!(%error, %package_id, %price_version_id, "update package price version");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save price version",
                );
            }
        }
    } else {
        match sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO service_package_price_versions (
                   package_id, name, base_price_net, base_price_vat, base_price_gross,
                   currency, tax_profile_id, valid_from, valid_to, created_by
               ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
               RETURNING id"#,
        )
        .bind(package_id)
        .bind(&name)
        .bind(base_net)
        .bind(base_vat)
        .bind(base_gross)
        .bind(&currency)
        .bind(body.tax_profile_id)
        .bind(valid_from)
        .bind(valid_to)
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(id) => id,
            Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
                return err(StatusCode::CONFLICT, "A price already starts on this date");
            }
            Err(error) => {
                tracing::error!(%error, %package_id, "create package price version");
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
               FROM service_package_price_versions
               WHERE package_id = $1
           )
           UPDATE service_package_price_versions price
           SET valid_to = CASE
               WHEN ordered.next_from IS NOT NULL THEN ordered.next_from - 1
               WHEN price.id = $2 THEN $3
               ELSE price.valid_to
           END
           FROM ordered
           WHERE price.id = ordered.id"#,
    )
    .bind(package_id)
    .bind(saved_id)
    .bind(valid_to)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %package_id, %saved_id, "normalize package price periods");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save price version",
        );
    }
    if let Err(error) = sqlx::query(
        r#"WITH selected AS (
               SELECT base_price_net, base_price_vat, base_price_gross,
                      currency, tax_profile_id, valid_from, valid_to
               FROM service_package_price_versions
               WHERE package_id = $1
               ORDER BY
                   (valid_from <= CURRENT_DATE AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)) DESC,
                   valid_from DESC,
                   created_at DESC
               LIMIT 1
           )
           UPDATE service_packages package
           SET base_price_net = selected.base_price_net,
               base_price_vat = selected.base_price_vat,
               base_price_gross = selected.base_price_gross,
               currency = selected.currency,
               tax_profile_id = selected.tax_profile_id,
               valid_from = selected.valid_from,
               valid_to = selected.valid_to,
               updated_by = $2,
               updated_at = now()
           FROM selected
           WHERE package.id = $1"#,
    )
    .bind(package_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %package_id, "sync package current price");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to save price version");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %package_id, "commit package price version save");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save price version",
        );
    }
    Json(serde_json::json!({ "id": saved_id, "ok": true })).into_response()
}

async fn create_service_package_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(package_id): Path<Uuid>,
    Json(body): Json<CreateServicePackagePriceVersionRequest>,
) -> axum::response::Response {
    save_service_package_price_version(&state, &auth, package_id, None, body).await
}

async fn update_service_package_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((package_id, price_version_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreateServicePackagePriceVersionRequest>,
) -> axum::response::Response {
    save_service_package_price_version(&state, &auth, package_id, Some(price_version_id), body)
        .await
}

/// How many records use a package: patient assignments (their consumptions,
/// overage invoices and snapshots hang off them) and the plan requests leads
/// sent from the cabinet. A package with any use is archived, never deleted
/// (GoBD: what an invoice used stays).
const PACKAGE_USAGE_SQL: &str = r#"SELECT (
        (SELECT COUNT(*) FROM patient_service_packages WHERE package_id = $1)
      + (SELECT COUNT(*) FROM lead_portal_plan_requests WHERE package_id = $1)
    )::BIGINT"#;

/// Removes a package from the finance catalogue: deleted with its items and
/// price history when nothing uses it, otherwise archived (inactive, valid
/// until today): it can no longer be assigned or requested, assignments,
/// consumptions and invoices keep it.
async fn delete_service_package(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(package_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_manage_package_catalog(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let failed = |error: sqlx::Error, step: &str| {
        tracing::error!(%error, %package_id, step, "remove service package");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to remove service package",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin"),
    };
    let package_key = match sqlx::query_scalar::<_, String>(
        "SELECT package_key FROM service_packages WHERE id = $1 FOR UPDATE",
    )
    .bind(package_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(key)) => key,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Service package not found"),
        Err(error) => return failed(error, "lock"),
    };
    let usage_count = match sqlx::query_scalar::<_, i64>(PACKAGE_USAGE_SQL)
        .bind(package_id)
        .fetch_one(&mut *tx)
        .await
    {
        Ok(count) => count,
        Err(error) => return failed(error, "count usage"),
    };
    let action = if usage_count > 0 {
        if let Err(error) = sqlx::query(
            r#"UPDATE service_packages
               SET is_active = false,
                   valid_to = CASE
                       WHEN valid_to IS NULL OR valid_to > CURRENT_DATE THEN CURRENT_DATE
                       ELSE valid_to
                   END,
                   updated_by = $2,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(package_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        {
            return failed(error, "archive");
        }
        "archived"
    } else {
        // Items and price versions cascade with the package.
        if let Err(error) = sqlx::query("DELETE FROM service_packages WHERE id = $1")
            .bind(package_id)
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
                "archive_service_package"
            } else {
                "delete_service_package"
            },
            Some(auth.user_id),
            "service_package",
            Some(package_id),
            serde_json::json!({
                "package_key": package_key,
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

async fn delete_service_package_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((package_id, price_version_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !can_manage_package_catalog(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %package_id, "begin package price version delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    };
    match sqlx::query_scalar::<_, Uuid>("SELECT id FROM service_packages WHERE id = $1 FOR UPDATE")
        .bind(package_id)
        .fetch_optional(&mut *tx)
        .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Service package not found"),
        Err(error) => {
            tracing::error!(%error, %package_id, "lock package for price version delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    }
    let count = match sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM service_package_price_versions WHERE package_id = $1",
    )
    .bind(package_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(count) => count,
        Err(error) => {
            tracing::error!(%error, %package_id, "count package price versions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    };
    if count <= 1 {
        // The code lets the catalog show its own text (QA round 14: raw English in the RU dialog).
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "price_version_last",
                "message": "The only price version cannot be deleted",
            })),
        )
            .into_response();
    }
    // GoBD: a price a patient package was sold at stays in the history.
    match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM patient_service_packages WHERE package_price_version_id = $1)",
    )
    .bind(price_version_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(false) => {}
        Ok(true) => {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "price_version_used",
                    "message": "This price version is already used and stays in the price history",
                })),
            )
                .into_response();
        }
        Err(error) => {
            tracing::error!(%error, %package_id, %price_version_id, "check package price version usage");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete price version",
            );
        }
    }
    let deleted = match sqlx::query(
        "DELETE FROM service_package_price_versions WHERE id = $1 AND package_id = $2",
    )
    .bind(price_version_id)
    .bind(package_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected() > 0,
        Err(error) => {
            tracing::error!(%error, %package_id, %price_version_id, "delete package price version");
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
               FROM service_package_price_versions
               WHERE package_id = $1
           )
           UPDATE service_package_price_versions price
           SET valid_to = CASE WHEN ordered.next_from IS NULL THEN NULL ELSE ordered.next_from - 1 END
           FROM ordered
           WHERE price.id = ordered.id"#,
    )
    .bind(package_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %package_id, "normalize package price periods after delete");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete price version");
    }
    if let Err(error) = sqlx::query(
        r#"WITH selected AS (
               SELECT base_price_net, base_price_vat, base_price_gross,
                      currency, tax_profile_id, valid_from, valid_to
               FROM service_package_price_versions
               WHERE package_id = $1
               ORDER BY
                   (valid_from <= CURRENT_DATE AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)) DESC,
                   valid_from DESC,
                   created_at DESC
               LIMIT 1
           )
           UPDATE service_packages package
           SET base_price_net = selected.base_price_net,
               base_price_vat = selected.base_price_vat,
               base_price_gross = selected.base_price_gross,
               currency = selected.currency,
               tax_profile_id = selected.tax_profile_id,
               valid_from = selected.valid_from,
               valid_to = selected.valid_to,
               updated_by = $2,
               updated_at = now()
           FROM selected
           WHERE package.id = $1"#,
    )
    .bind(package_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, %package_id, "sync package current price after delete");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete price version");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %package_id, "commit package price version delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete price version",
        );
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn list_patient_service_packages(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_packages(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT psp.id, psp.package_id, psp.order_id, sp.name AS package_name, psp.status,
                  psp.portal_visible,
                  psp.starts_on, psp.ends_on, psp.assigned_at, psp.notes,
                  psp.payer_contact_name, psp.payer_contact_relationship,
                  psp.package_price_version_id, psp.base_price_net_snapshot,
                  psp.base_price_vat_snapshot, psp.base_price_gross_snapshot,
                  psp.currency_snapshot, psp.tax_profile_id_snapshot,
                  o.order_number,
                  spi.id AS package_item_id, COALESCE(c.service_key, spi.service_key) AS service_key,
                  c.service_name AS agency_service_name, spi.description, spi.included_quantity,
                  spi.unit_label, spi.requires_patient_approval,
                  COALESCE(SUM({COUNTED_QUANTITY_SQL}), 0) AS used_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status <> 'declined'), 0) AS overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status = 'pending'), 0) AS pending_overage_quantity,
                  COALESCE(SUM({OVERAGE_GROSS_SQL}) FILTER (WHERE spc.approval_status = 'pending'), 0) AS pending_overage_gross,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status = 'approved'), 0) AS approved_overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status = 'approved' AND spc.invoice_id IS NULL), 0) AS unbilled_approved_overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status = 'declined'), 0) AS declined_overage_quantity,
                  COUNT(spc.id) FILTER (WHERE spc.approval_status = 'pending') AS pending_consumption_count,
                  MAX(spc.consumed_at) AS latest_consumed_at
           FROM patient_service_packages psp
           JOIN service_packages sp ON sp.id = psp.package_id
           LEFT JOIN orders o ON o.id = psp.order_id
           LEFT JOIN service_package_items spi ON spi.package_id = sp.id
           LEFT JOIN agency_service_catalog c ON c.id = spi.agency_service_id
           LEFT JOIN service_package_consumptions spc
                  ON spc.patient_service_package_id = psp.id
                 AND (spc.package_item_id = spi.id OR (spc.package_item_id IS NULL AND spi.id IS NULL))
           WHERE psp.patient_id = $1
           GROUP BY psp.id, psp.package_id, psp.order_id, sp.name, psp.status,
                    psp.portal_visible,
                    psp.starts_on, psp.ends_on, psp.assigned_at, psp.notes,
                    psp.payer_contact_name, psp.payer_contact_relationship,
                    psp.package_price_version_id, psp.base_price_net_snapshot,
                    psp.base_price_vat_snapshot, psp.base_price_gross_snapshot,
                    psp.currency_snapshot, psp.tax_profile_id_snapshot,
                    o.order_number, spi.id, COALESCE(c.service_key, spi.service_key), c.service_name,
                    spi.description, spi.included_quantity,
                    spi.unit_label, spi.requires_patient_approval
           ORDER BY psp.assigned_at DESC, spi.sort_order"#,
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let items = rows
                .into_iter()
                .map(|row| {
                    let included = row
                        .try_get::<Decimal, _>("included_quantity")
                        .unwrap_or(Decimal::ZERO);
                    let used = row
                        .try_get::<Decimal, _>("used_quantity")
                        .unwrap_or(Decimal::ZERO);
                    let remaining = (included - used).max(Decimal::ZERO);
                    serde_json::json!({
                        "patient_service_package_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "package_id": row.try_get::<Uuid, _>("package_id").unwrap_or_default(),
                        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                        "package_name": row.try_get::<String, _>("package_name").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "package_price_version_id": row.try_get::<Option<Uuid>, _>("package_price_version_id").unwrap_or_default(),
                        "base_price_net_snapshot": decimal_to_string(row.try_get::<Decimal, _>("base_price_net_snapshot").unwrap_or(Decimal::ZERO)),
                        "base_price_vat_snapshot": decimal_to_string(row.try_get::<Decimal, _>("base_price_vat_snapshot").unwrap_or(Decimal::ZERO)),
                        "base_price_gross_snapshot": decimal_to_string(row.try_get::<Decimal, _>("base_price_gross_snapshot").unwrap_or(Decimal::ZERO)),
                        "currency_snapshot": row.try_get::<String, _>("currency_snapshot").unwrap_or_else(|_| "EUR".to_string()),
                        "tax_profile_id_snapshot": row.try_get::<Option<Uuid>, _>("tax_profile_id_snapshot").unwrap_or_default(),
                        "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(true),
                        "starts_on": row.try_get::<Option<NaiveDate>, _>("starts_on").unwrap_or_default().map(|value| value.to_string()),
                        "ends_on": row.try_get::<Option<NaiveDate>, _>("ends_on").unwrap_or_default().map(|value| value.to_string()),
                        "assigned_at": row.try_get::<chrono::DateTime<Utc>, _>("assigned_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                        "payer_contact_name": row.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
                        "payer_contact_relationship": row.try_get::<Option<String>, _>("payer_contact_relationship").unwrap_or_default(),
                        "package_item_id": row.try_get::<Option<Uuid>, _>("package_item_id").unwrap_or_default(),
                        "service_key": row.try_get::<Option<String>, _>("service_key").unwrap_or_default(),
                        "agency_service_name": row.try_get::<Option<String>, _>("agency_service_name").unwrap_or_default(),
                        "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                        "included_quantity": decimal_to_string(included),
                        "unit_label": row.try_get::<Option<String>, _>("unit_label").unwrap_or_default(),
                        "used_quantity": decimal_to_string(used),
                        "remaining_quantity": decimal_to_string(remaining),
                        "overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("overage_quantity").unwrap_or(Decimal::ZERO)),
                        "pending_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("pending_overage_quantity").unwrap_or(Decimal::ZERO)),
                        "pending_overage_gross": decimal_to_string(row.try_get::<Decimal, _>("pending_overage_gross").unwrap_or(Decimal::ZERO)),
                        "approved_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("approved_overage_quantity").unwrap_or(Decimal::ZERO)),
                        "unbilled_approved_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("unbilled_approved_overage_quantity").unwrap_or(Decimal::ZERO)),
                        "declined_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("declined_overage_quantity").unwrap_or(Decimal::ZERO)),
                        "pending_consumption_count": row.try_get::<i64, _>("pending_consumption_count").unwrap_or(0),
                        "latest_consumed_at": row.try_get::<Option<chrono::DateTime<Utc>>, _>("latest_consumed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "requires_patient_approval": row.try_get::<bool, _>("requires_patient_approval").unwrap_or(false),
                    })
                })
                .collect::<Vec<_>>();
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient packages");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient service packages",
            )
        }
    }
}

async fn list_my_subscriptions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if auth.role != Role::Patient {
        return err(StatusCode::FORBIDDEN, "Patient portal access required");
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(patient_id) => patient_id,
        Err(resp) => return resp,
    };

    let today = crate::app_time::today();
    // Base package invoices are linked to an order, not directly to a concrete
    // patient_service_package. We therefore expose an explicit linked-order
    // financial scope. If an order has multiple released subscriptions, the
    // shared balance is not repeated on every card; patients can inspect the
    // authoritative amount once in the invoices workspace.
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT psp.id, psp.package_id, psp.order_id, psp.status,
                  psp.starts_on, psp.ends_on, psp.assigned_at, psp.portal_visible,
                  sp.name AS package_name, sp.description AS package_description,
                  sp.currency, o.order_number,
                  spi.id AS package_item_id,
                  COALESCE(NULLIF(c.service_name, ''), NULLIF(spi.description, ''), 'Service') AS service_name,
                  COALESCE(c.service_key, spi.service_key) AS service_key,
                  spi.description AS service_description,
                  spi.included_quantity, spi.unit_label, spi.requires_patient_approval,
                  COALESCE(SUM({COUNTED_QUANTITY_SQL}), 0) AS used_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (
                      WHERE spc.approval_status <> 'declined'
                  ), 0) AS overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (
                      WHERE spc.approval_status = 'pending'
                  ), 0) AS pending_overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (
                      WHERE spc.approval_status = 'declined'
                  ), 0) AS declined_overage_quantity,
                  finance.visible_invoice_count,
                  finance.overdue_invoice_count,
                  finance.settled_amount,
                  finance.balance_due,
                  finance.amounts_visible,
                  finance.linked_subscription_count
           FROM patient_service_packages psp
           JOIN service_packages sp ON sp.id = psp.package_id
           LEFT JOIN orders o ON o.id = psp.order_id AND o.patient_id = psp.patient_id
           LEFT JOIN service_package_items spi ON spi.package_id = sp.id
           LEFT JOIN agency_service_catalog c ON c.id = spi.agency_service_id
           LEFT JOIN service_package_consumptions spc
                  ON spc.patient_service_package_id = psp.id
                 AND spc.package_item_id = spi.id
           LEFT JOIN LATERAL (
               WITH eligible_invoices AS (
                   SELECT invoice.id,
                          invoice.invoice_type,
                          invoice.status,
                          invoice.issued_at,
                          invoice.paid_amount,
                          invoice.prepayment_applied_amount,
                          invoice.hide_amounts_from_patient,
                          COALESCE(invoice_recipient_identity(rcpt.value), '') AS recipient,
                          GREATEST(
                              invoice.total_gross
                              - invoice.credited_amount
                              - invoice.paid_amount
                              - invoice.prepayment_applied_amount,
                              0
                          ) AS raw_due,
                          CASE
                              WHEN invoice.invoice_type = 'advance' THEN GREATEST(
                                  LEAST(
                                      invoice.paid_amount,
                                      GREATEST(invoice.total_gross - invoice.credited_amount, 0)
                                  ) - COALESCE((
                                      SELECT SUM(allocation.amount_gross)
                                      FROM invoice_prepayment_allocations allocation
                                      WHERE allocation.advance_invoice_id = invoice.id
                                  ), 0),
                                  0
                              )
                              ELSE 0
                          END AS advance_available
                   FROM invoices invoice
                   LEFT JOIN orders ON orders.id = invoice.order_id
                   CROSS JOIN LATERAL (SELECT {invoice_recipient_value} AS value) rcpt
                   WHERE psp.order_id IS NOT NULL
                     AND invoice.order_id = psp.order_id
                     AND invoice.patient_id = psp.patient_id
                     AND invoice.portal_visible = true
                     AND portal_item_visible(invoice.patient_id, 'invoice', invoice.id::text)
                     AND invoice.status NOT IN ('draft', 'cancelled')
                     AND UPPER(invoice.currency) = UPPER(sp.currency)
                     AND NOT ({third_party_payer})
                     AND NOT {other_representative}
               ), recipient_advance_pool AS (
                   SELECT recipient,
                          COALESCE(SUM(advance_available), 0) AS available
                   FROM eligible_invoices
                   GROUP BY recipient
               ), netted_invoices AS (
                   SELECT inv.status,
                          inv.paid_amount,
                          inv.prepayment_applied_amount,
                          inv.hide_amounts_from_patient,
                          inv.raw_due,
                          CASE
                              WHEN inv.invoice_type = 'advance' THEN 0::numeric
                              ELSE LEAST(
                                  inv.raw_due,
                                  GREATEST(
                                      COALESCE(pool.available, 0) - COALESCE(
                                          SUM(CASE WHEN inv.invoice_type <> 'advance' THEN inv.raw_due ELSE 0 END)
                                              OVER (
                                                  PARTITION BY inv.recipient
                                                  ORDER BY inv.issued_at, inv.id
                                                  ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
                                              ),
                                          0
                                      ),
                                      0
                                  )
                              )
                          END AS advance_credit
                   FROM eligible_invoices inv
                   LEFT JOIN recipient_advance_pool pool ON pool.recipient = inv.recipient
               )
               SELECT COUNT(*)::BIGINT AS visible_invoice_count,
                      COUNT(*) FILTER (
                          WHERE netted.status = 'overdue'
                            AND GREATEST(netted.raw_due - netted.advance_credit, 0) > 0
                      )::BIGINT AS overdue_invoice_count,
                      COALESCE(SUM(
                          netted.paid_amount + netted.prepayment_applied_amount
                      ), 0) AS settled_amount,
                      COALESCE(SUM(GREATEST(
                          netted.raw_due - netted.advance_credit,
                          0
                      )), 0) AS balance_due,
                      COALESCE(BOOL_AND(NOT netted.hide_amounts_from_patient), true) AS amounts_visible,
                      (
                          SELECT COUNT(*)::BIGINT
                          FROM patient_service_packages sibling
                          WHERE psp.order_id IS NOT NULL
                            AND sibling.patient_id = psp.patient_id
                            AND sibling.order_id = psp.order_id
                            AND sibling.portal_visible = true
                            AND sibling.status IN ('active', 'paused', 'completed')
                      ) AS linked_subscription_count
               FROM netted_invoices netted
           ) finance ON true
           WHERE psp.patient_id = $1
             AND psp.portal_visible = true
             AND psp.status IN ('active', 'paused', 'completed')
             AND o.status IS DISTINCT FROM 'cancelled'
             -- A closed cabinet shows the tariffs of a kept order only.
             AND portal_item_visible(psp.patient_id, 'order', psp.order_id::text)
           GROUP BY psp.id, psp.package_id, psp.order_id, psp.status,
                    psp.starts_on, psp.ends_on, psp.assigned_at, psp.portal_visible,
                    sp.name, sp.description, sp.currency, o.order_number,
                    spi.id, c.service_name, c.service_key, spi.service_key,
                    spi.description, spi.included_quantity, spi.unit_label,
                    spi.requires_patient_approval,
                    finance.visible_invoice_count, finance.overdue_invoice_count,
                    finance.settled_amount, finance.balance_due, finance.amounts_visible,
                    finance.linked_subscription_count
           ORDER BY
               CASE
                   WHEN psp.status = 'completed' OR psp.ends_on < $3 THEN 3
                   WHEN psp.starts_on > $3 THEN 2
                   ELSE 1
               END,
               psp.starts_on NULLS FIRST,
               psp.assigned_at DESC,
               spi.sort_order,
               spi.created_at"#,
        invoice_recipient_value = crate::routes::patient_financials::INVOICE_RECIPIENT_VALUE,
        third_party_payer = crate::routes::patient_financials::THIRD_PARTY_PAYER,
        other_representative =
            crate::routes::invoices::payer::other_representative_payer_sql("invoice", "$2"),
    )))
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(today)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient portal subscriptions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load subscriptions",
            );
        }
    };

    let mut subscriptions = Vec::<Value>::new();
    let mut subscription_indexes = HashMap::<Uuid, usize>::new();

    for row in rows {
        let subscription_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let subscription_index = if let Some(index) = subscription_indexes.get(&subscription_id) {
            *index
        } else {
            let starts_on = row
                .try_get::<Option<NaiveDate>, _>("starts_on")
                .unwrap_or_default();
            let ends_on = row
                .try_get::<Option<NaiveDate>, _>("ends_on")
                .unwrap_or_default();
            let status = row.try_get::<String, _>("status").unwrap_or_default();
            let lifecycle = if status == "completed" || ends_on.is_some_and(|date| date < today) {
                "completed"
            } else if starts_on.is_some_and(|date| date > today) {
                "upcoming"
            } else {
                "active"
            };
            let visible_invoice_count = row
                .try_get::<i64, _>("visible_invoice_count")
                .unwrap_or_default();
            let overdue_invoice_count = row
                .try_get::<i64, _>("overdue_invoice_count")
                .unwrap_or_default();
            let settled_amount = row
                .try_get::<Decimal, _>("settled_amount")
                .unwrap_or(Decimal::ZERO);
            let balance_due = row
                .try_get::<Decimal, _>("balance_due")
                .unwrap_or(Decimal::ZERO);
            let amounts_visible = row.try_get::<bool, _>("amounts_visible").unwrap_or(true);
            let linked_subscription_count = row
                .try_get::<i64, _>("linked_subscription_count")
                .unwrap_or_default();
            let balance_disclosure = if !amounts_visible {
                "hidden_by_invoice"
            } else if linked_subscription_count > 1 {
                "shared_order"
            } else {
                "visible"
            };
            let balance_visible = balance_disclosure == "visible";
            let financial_status = if visible_invoice_count == 0 {
                "not_invoiced"
            } else if !amounts_visible {
                "amount_hidden"
            } else if balance_due <= Decimal::ZERO {
                "paid"
            } else if overdue_invoice_count > 0 {
                "overdue"
            } else if settled_amount > Decimal::ZERO {
                "partially_paid"
            } else {
                "open"
            };
            let index = subscriptions.len();
            subscriptions.push(serde_json::json!({
                "id": subscription_id,
                "package_id": row.try_get::<Uuid, _>("package_id").unwrap_or_default(),
                "package_name": row.try_get::<String, _>("package_name").unwrap_or_default(),
                "description": row.try_get::<Option<String>, _>("package_description").unwrap_or_default(),
                "status": status,
                "lifecycle": lifecycle,
                "starts_on": starts_on.map(|date| date.to_string()),
                "ends_on": ends_on.map(|date| date.to_string()),
                "assigned_at": row.try_get::<chrono::DateTime<Utc>, _>("assigned_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                "portal_visible": true,
                "financial": {
                    "scope": "linked_order",
                    "status": financial_status,
                    "visible_invoice_count": visible_invoice_count,
                    "linked_subscription_count": linked_subscription_count,
                    "amounts_visible": balance_visible,
                    "balance_disclosure": balance_disclosure,
                    "balance_due": if balance_visible {
                        serde_json::json!(decimal_to_string(balance_due))
                    } else {
                        Value::Null
                    },
                },
                "services": [],
            }));
            subscription_indexes.insert(subscription_id, index);
            index
        };

        let Some(package_item_id) = row
            .try_get::<Option<Uuid>, _>("package_item_id")
            .unwrap_or_default()
        else {
            continue;
        };
        let included_quantity = row
            .try_get::<Decimal, _>("included_quantity")
            .unwrap_or(Decimal::ZERO);
        let used_quantity = row
            .try_get::<Decimal, _>("used_quantity")
            .unwrap_or(Decimal::ZERO);
        let remaining_quantity = (included_quantity - used_quantity).max(Decimal::ZERO);
        if let Some(services) = subscriptions[subscription_index]
            .get_mut("services")
            .and_then(Value::as_array_mut)
        {
            services.push(serde_json::json!({
                "id": package_item_id,
                "service_key": row.try_get::<Option<String>, _>("service_key").unwrap_or_default(),
                "name": row.try_get::<String, _>("service_name").unwrap_or_else(|_| "Service".to_string()),
                "description": row.try_get::<Option<String>, _>("service_description").unwrap_or_default(),
                "included_quantity": decimal_to_string(included_quantity),
                "used_quantity": decimal_to_string(used_quantity),
                "remaining_quantity": decimal_to_string(remaining_quantity),
                "overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("overage_quantity").unwrap_or(Decimal::ZERO)),
                "pending_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("pending_overage_quantity").unwrap_or(Decimal::ZERO)),
                "declined_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("declined_overage_quantity").unwrap_or(Decimal::ZERO)),
                "unit_label": row.try_get::<String, _>("unit_label").unwrap_or_else(|_| "unit".to_string()),
                "requires_patient_approval": row.try_get::<bool, _>("requires_patient_approval").unwrap_or(false),
            }));
        }
    }

    let total = subscriptions.len();
    Json(serde_json::json!({
        "items": subscriptions,
        "total": total,
    }))
    .into_response()
}

/// Assigns a package to a patient with the price of the version valid on
/// `starts_on` ($5). Binds: patient, order, package, status, starts_on,
/// ends_on, payer name/e-mail/phone/relationship, portal_visible, notes,
/// assigned_by. Returns the new id, or no row for an inactive package.
const INSERT_PATIENT_PACKAGE_SQL: &str = r#"INSERT INTO patient_service_packages (
                patient_id, order_id, package_id, status, starts_on, ends_on,
                payer_contact_name, payer_contact_email, payer_contact_phone,
                payer_contact_relationship, portal_visible, notes, assigned_by,
                package_price_version_id, base_price_net_snapshot,
                base_price_vat_snapshot, base_price_gross_snapshot,
                currency_snapshot, tax_profile_id_snapshot
           )
           SELECT $1, $2, package.id, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                  price.id,
                  COALESCE(price.base_price_net, package.base_price_net),
                  COALESCE(price.base_price_vat, package.base_price_vat),
                  COALESCE(price.base_price_gross, package.base_price_gross),
                  UPPER(COALESCE(price.currency, package.currency)),
                  CASE
                      WHEN price.id IS NOT NULL THEN price.tax_profile_id
                      ELSE package.tax_profile_id
                  END
           FROM service_packages package
           LEFT JOIN LATERAL (
               SELECT version.id, version.base_price_net, version.base_price_vat,
                      version.base_price_gross, version.currency, version.tax_profile_id
               FROM service_package_price_versions version
               WHERE version.package_id = package.id
                 AND version.valid_from <= COALESCE($5, CURRENT_DATE)
                 AND (version.valid_to IS NULL OR version.valid_to >= COALESCE($5, CURRENT_DATE))
               ORDER BY version.valid_from DESC, version.created_at DESC
               LIMIT 1
           ) price ON true
           WHERE package.id = $3
             AND package.is_active
             AND (
                   price.id IS NOT NULL
                   OR (
                       package.valid_from <= COALESCE($5, CURRENT_DATE)
                       AND (package.valid_to IS NULL OR package.valid_to >= COALESCE($5, CURRENT_DATE))
                   )
             )
           RETURNING id"#;

/// Title and text of a subscription notice in every language of the stored
/// patient notices; `title`/`body` are the English wording of the caller.
fn subscription_notice_texts(
    kind: &str,
    title: &str,
    body: &str,
) -> (
    crate::patient_notice_language::Texts,
    crate::patient_notice_language::Texts,
) {
    use crate::patient_notice_language::Texts;
    match kind {
        "subscription_assigned" => (
            Texts::new("Neues Abonnement", "Новая подписка", "Нова підписка", title),
            Texts::new(
                "Ein Abonnement wurde Ihrem Portal hinzugefügt.",
                "Подписка добавлена в ваш портал.",
                "Підписку додано до вашого порталу.",
                body,
            ),
        ),
        "subscription_paused" => (
            Texts::new(
                "Abonnement pausiert",
                "Подписка приостановлена",
                "Підписку призупинено",
                title,
            ),
            Texts::new(
                "Ihr Abonnement ist pausiert.",
                "Ваша подписка приостановлена.",
                "Вашу підписку призупинено.",
                body,
            ),
        ),
        "subscription_ended" => (
            Texts::new(
                "Abonnement beendet",
                "Подписка завершена",
                "Підписку завершено",
                title,
            ),
            Texts::new(
                "Ihr Abonnement ist beendet.",
                "Ваша подписка завершена.",
                "Вашу підписку завершено.",
                body,
            ),
        ),
        _ => (Texts::same(title), Texts::same(body)),
    }
}

/// Tells the patient's active portal logins about their subscription (owner
/// decision 2026-11-10): assigned, paused, resumed or ended. The portal words
/// the notice from `kind` and `params.package_name`
/// (`frontend/src/lib/patient-event-notifications.ts`); `title`/`body` are
/// the fallback, stored in the login's language
/// (`crate::patient_notice_language`; `title`/`body` are the English
/// wording). Only for a subscription the portal shows.
async fn notify_patient_of_subscription(
    state: &AppState,
    patient_id: Uuid,
    package_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
) {
    let today = crate::app_time::today();
    let (title_texts, body_texts) = subscription_notice_texts(kind, title, body);
    let insert_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT pa.user_id, $3,
                  {title_sql},
                  {body_sql},
                  'service_package', $2, $1,
                  jsonb_build_object(
                      'package_name', (SELECT name FROM service_packages WHERE id = $2)
                  )
           FROM patient_assignments pa
           JOIN patients p ON p.id = pa.patient_id
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND p.is_active = true
             AND p.lifecycle_status = 'active'
             AND NOT (
                 pa.source = 'lead_guardian'
                 AND p.birth_date IS NOT NULL
                 AND p.birth_date <= ($6::date - INTERVAL '18 years')::date
             )
             AND u.is_active = true
             AND u.role = 'patient'
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$4", "u", "pa.patient_id"),
        body_sql = crate::patient_notice_language::text_sql("$5", "u", "pa.patient_id"),
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(patient_id)
        .bind(package_id)
        .bind(kind)
        .bind(title_texts.to_json())
        .bind(body_texts.to_json())
        .bind(today)
        .fetch_all(&state.db)
        .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, kind, "notify patient of subscription");
            return;
        }
    };
    for row in rows {
        if let (Ok(notification_id), Ok(user_id)) = (
            row.try_get::<Uuid, _>("id"),
            row.try_get::<Uuid, _>("user_id"),
        ) {
            crate::realtime::publish_notification_event(
                state,
                user_id,
                "notification.created",
                Some(notification_id),
                serde_json::json!({ "entity_type": "service_package", "entity_id": package_id }),
            )
            .await;
        }
    }
}

async fn assign_patient_service_package(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<AssignPatientPackageRequest>,
) -> axum::response::Response {
    if !can_manage_patient_packages(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }
    // Assigning a package changes the patient: a restricted or anonymised
    // record and an explicit edit deny refuse it, as the order tariff does
    // (security review F-060).
    if let Err(resp) =
        super::patients::ensure_patient_processing_not_restricted(&state, patient_id).await
    {
        return resp;
    }
    match super::appointments::patient_denied_by_explicit_rule(&state, &auth, patient_id, true)
        .await
    {
        Ok(false) => {}
        Ok(true) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let status = body.status.unwrap_or_else(|| "active".to_string());
    if !is_valid_patient_package_status(&status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid package status");
    }
    let starts_on = match parse_optional_date(body.starts_on.as_deref(), "starts_on") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let ends_on = match parse_optional_date(body.ends_on.as_deref(), "ends_on") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    // The order tariff refused this already, this path did not (QA 2026-11-01).
    if let (Some(starts_on), Some(ends_on)) = (starts_on, ends_on)
        && ends_on < starts_on
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ends_on must not be before starts_on",
        );
    }
    if let Some(order_id) = body.order_id {
        // A completed or cancelled order takes no new package, as with the
        // order tariff (security review F-061).
        let order_status = sqlx::query_scalar::<_, String>(
            "SELECT status FROM orders WHERE id = $1 AND patient_id = $2",
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_optional(&state.db)
        .await
        .unwrap_or(None);
        match order_status.as_deref() {
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Order does not belong to patient",
                );
            }
            Some("completed" | "cancelled") => {
                return err(StatusCode::CONFLICT, "Order is closed");
            }
            Some(_) => {}
        }
    }

    // The patient is told about a subscription the portal shows: an active
    // one as assigned, one that starts paused as paused; a draft is not shown.
    let patient_notice = match (body.portal_visible.unwrap_or(true), status.as_str()) {
        (true, "active") => Some((
            "subscription_assigned",
            "Subscription assigned",
            "A subscription was added to your portal.",
        )),
        (true, "paused") => Some((
            "subscription_paused",
            "Subscription paused",
            "Your subscription is paused.",
        )),
        _ => None,
    };

    match sqlx::query(INSERT_PATIENT_PACKAGE_SQL)
        .bind(patient_id)
        .bind(body.order_id)
        .bind(body.package_id)
        .bind(status)
        .bind(starts_on)
        .bind(ends_on)
        .bind(normalize_optional(body.payer_contact_name.as_deref()))
        .bind(normalize_optional(body.payer_contact_email.as_deref()))
        .bind(normalize_optional(body.payer_contact_phone.as_deref()))
        .bind(normalize_optional(
            body.payer_contact_relationship.as_deref(),
        ))
        .bind(body.portal_visible.unwrap_or(true))
        .bind(normalize_optional(body.notes.as_deref()))
        .bind(auth.user_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => {
            let patient_service_package_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "service_package.assigned",
                patient_id,
                serde_json::json!({
                    "patient_service_package_id": patient_service_package_id,
                    "package_id": body.package_id,
                }),
            )
            .await;
            if let Some((kind, title, text)) = patient_notice {
                notify_patient_of_subscription(
                    &state,
                    patient_id,
                    body.package_id,
                    kind,
                    title,
                    text,
                )
                .await;
            }
            Json(serde_json::json!({
                "id": patient_service_package_id,
                "patient_id": patient_id,
                "package_id": body.package_id,
            }))
            .into_response()
        }
        Ok(None) => err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Package has no active price for the package start date",
        ),
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23503") => {
            err(StatusCode::UNPROCESSABLE_ENTITY, "Package not found")
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, package_id = %body.package_id, "assign patient package");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to assign patient service package",
            )
        }
    }
}

struct PatientPackageContext {
    package_id: Uuid,
    status: String,
    order_id: Option<Uuid>,
    starts_on: Option<NaiveDate>,
    ends_on: Option<NaiveDate>,
    has_items: bool,
}

/// Whether a package can be consumed on `today`: only inside its period.
fn package_period_covers(
    starts_on: Option<NaiveDate>,
    ends_on: Option<NaiveDate>,
    today: NaiveDate,
) -> bool {
    starts_on.is_none_or(|date| date <= today) && ends_on.is_none_or(|date| date >= today)
}

async fn load_patient_package_context(
    state: &AppState,
    patient_id: Uuid,
    patient_service_package_id: Uuid,
) -> Result<Option<PatientPackageContext>, axum::response::Response> {
    sqlx::query(
        r#"SELECT psp.package_id, psp.status, psp.order_id, psp.starts_on, psp.ends_on,
                  EXISTS(
                      SELECT 1 FROM service_package_items item
                      WHERE item.package_id = psp.package_id
                  ) AS has_items
           FROM patient_service_packages psp
           WHERE psp.id = $1 AND psp.patient_id = $2"#,
    )
    .bind(patient_service_package_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map(|row| {
        row.map(|row| PatientPackageContext {
            package_id: row.try_get::<Uuid, _>("package_id").unwrap_or_default(),
            status: row.try_get::<String, _>("status").unwrap_or_default(),
            order_id: row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            starts_on: row
                .try_get::<Option<NaiveDate>, _>("starts_on")
                .unwrap_or_default(),
            ends_on: row
                .try_get::<Option<NaiveDate>, _>("ends_on")
                .unwrap_or_default(),
            has_items: row.try_get::<bool, _>("has_items").unwrap_or(false),
        })
    })
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, patient_service_package_id = %patient_service_package_id, "load patient package context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient service package",
        )
    })
}

async fn create_package_consumption(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, patient_service_package_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreatePackageConsumptionRequest>,
) -> axum::response::Response {
    if !can_manage_patient_packages(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }
    if body.quantity <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "quantity must be greater than zero",
        );
    }

    let Some(package) =
        (match load_patient_package_context(&state, patient_id, patient_service_package_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        })
    else {
        return err(StatusCode::NOT_FOUND, "Patient service package not found");
    };
    let package_id = package.package_id;
    if !matches!(package.status.as_str(), "active" | "draft") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Package is not active for consumption",
        );
    }
    if !package_period_covers(package.starts_on, package.ends_on, crate::app_time::today()) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The date is outside the package period",
        );
    }
    // A consumption without an item matched no row of a package with items:
    // it counted against nothing and nobody could see it (QA 2026-11-01, T3-5).
    if package.has_items && body.package_item_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose the package item that was used",
        );
    }
    // Recorded without an order, it belongs to the order of the tariff.
    let order_id = body.order_id.or(package.order_id);
    // Whether a cancelled order ends its tariff is the owner's decision; until
    // then nothing can be consumed on it, the settlement is what stays of it
    // (QA 2026-11-01, T3-6). A completed order takes nothing either: a pending
    // overage on it held nothing and nobody was asked (QA 2026-11-01, Y2 B4).
    let closed_order = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM orders
               WHERE (id = ANY($1) AND status = 'cancelled')
                  OR (id = $2 AND status = 'completed')
           )"#,
    )
    .bind(
        [order_id, package.order_id]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>(),
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await;
    match closed_order {
        Ok(false) => {}
        Ok(true) => return crate::routes::orders::order_closed_for_new_services(),
        Err(e) => {
            tracing::error!(error = %e, patient_service_package_id = %patient_service_package_id, "check package order");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load package consumption",
            );
        }
    }

    let item_context = if let Some(package_item_id) = body.package_item_id {
        match sqlx::query(
            r#"SELECT item.id, item.included_quantity, item.requires_patient_approval,
                      -- Pricing precedence is intentionally stable:
                      -- pinned catalog version, manual package override, then the
                      -- catalog version effective on the consumption date.
                      CASE
                          WHEN pinned_price.id IS NOT NULL THEN pinned_price.id
                          WHEN item.overage_unit_price_net IS NULL THEN automatic_price.id
                          ELSE NULL
                      END AS agency_service_price_version_id,
                      COALESCE(
                          pinned_price.unit_price,
                          item.overage_unit_price_net,
                          automatic_price.unit_price,
                          catalog.unit_price,
                          0
                      )
                          AS unit_price_net,
                      UPPER(COALESCE(
                          pinned_price.currency,
                          automatic_price.currency,
                          catalog.currency,
                          package.currency,
                          'EUR'
                      ))
                          AS currency,
                      COALESCE(
                          item_tax.vat_rate,
                          pinned_price.vat_rate,
                          automatic_price.vat_rate,
                          catalog.vat_rate,
                          package_tax.vat_rate,
                          0
                      ) AS vat_rate,
                      CASE
                          WHEN item_tax.id IS NOT NULL THEN item_tax.id
                          WHEN catalog.id IS NOT NULL THEN NULL
                          ELSE package_tax.id
                      END AS tax_profile_id
               FROM service_package_items item
               JOIN service_packages package ON package.id = item.package_id
               LEFT JOIN agency_service_catalog catalog ON catalog.id = item.agency_service_id
               LEFT JOIN agency_service_price_versions pinned_price
                 ON pinned_price.id = item.agency_service_price_version_id
                AND pinned_price.agency_service_id = item.agency_service_id
               LEFT JOIN tax_profiles item_tax ON item_tax.id = item.tax_profile_id
               LEFT JOIN tax_profiles package_tax ON package_tax.id = package.tax_profile_id
               LEFT JOIN LATERAL (
                   SELECT version.id, version.unit_price, version.currency, version.vat_rate
                   FROM agency_service_price_versions version
                   WHERE version.agency_service_id = item.agency_service_id
                     AND version.valid_from <= CURRENT_DATE
                     AND (version.valid_to IS NULL OR version.valid_to >= CURRENT_DATE)
                   ORDER BY version.valid_from DESC, version.created_at DESC
                   LIMIT 1
               ) automatic_price ON true
               WHERE item.id = $1
                 AND item.package_id = $2
                 AND (
                       pinned_price.id IS NOT NULL
                       OR item.overage_unit_price_net IS NOT NULL
                       OR item.agency_service_id IS NULL
                       OR automatic_price.id IS NOT NULL
                       OR (
                           catalog.valid_from <= CURRENT_DATE
                           AND (catalog.valid_to IS NULL OR catalog.valid_to >= CURRENT_DATE)
                       )
                 )"#,
        )
        .bind(package_item_id)
        .bind(package_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => Some(PackageItemConsumptionContext {
                id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
                included_quantity: row
                    .try_get::<Decimal, _>("included_quantity")
                    .unwrap_or(Decimal::ZERO),
                requires_patient_approval: row
                    .try_get::<bool, _>("requires_patient_approval")
                    .unwrap_or(false),
                agency_service_price_version_id: row
                    .try_get::<Option<Uuid>, _>("agency_service_price_version_id")
                    .unwrap_or_default(),
                unit_price_net: row
                    .try_get::<Decimal, _>("unit_price_net")
                    .unwrap_or(Decimal::ZERO),
                currency: row
                    .try_get::<String, _>("currency")
                    .unwrap_or_else(|_| "EUR".to_string()),
                vat_rate: row
                    .try_get::<Decimal, _>("vat_rate")
                    .unwrap_or(Decimal::ZERO),
                tax_profile_id: row
                    .try_get::<Option<Uuid>, _>("tax_profile_id")
                    .unwrap_or_default(),
            }),
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Package item not found"),
            Err(e) => {
                tracing::error!(error = %e, package_item_id = %package_item_id, "load package item");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load package item",
                );
            }
        }
    } else {
        None
    };

    if let Some(order_id) = order_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM orders WHERE id = $1 AND patient_id = $2)",
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order does not belong to patient",
            );
        }
    }
    if let Some(order_leistung_id) = body.order_leistung_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                SELECT 1
                FROM order_leistungen ol
                JOIN orders o ON o.id = ol.order_id
                WHERE ol.id = $1
                  AND o.patient_id = $2
                  AND ($3::uuid IS NULL OR ol.order_id = $3)
            )"#,
        )
        .bind(order_leistung_id)
        .bind(patient_id)
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order service does not belong to patient/order",
            );
        }
    }

    let included_quantity = item_context
        .as_ref()
        .map(|context| context.included_quantity)
        .unwrap_or(Decimal::ZERO);
    let item_requires_approval = item_context
        .as_ref()
        .map(|context| context.requires_patient_approval)
        .unwrap_or(false);
    let package_item_id = item_context.as_ref().map(|context| context.id);
    let used_quantity = match sqlx::query_scalar::<_, Decimal>(sqlx::AssertSqlSafe(format!(
        r#"SELECT COALESCE(SUM({COUNTED_QUANTITY_SQL}), 0)
           FROM service_package_consumptions spc
           WHERE spc.patient_service_package_id = $1
             AND (
                    ($2::uuid IS NULL AND spc.package_item_id IS NULL)
                 OR spc.package_item_id = $2
             )"#,
    )))
    .bind(patient_service_package_id)
    .bind(package_item_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_service_package_id = %patient_service_package_id, "load package used quantity");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load package consumption",
            );
        }
    };
    let remaining_quantity = (included_quantity - used_quantity).max(Decimal::ZERO);
    let overage_quantity = (body.quantity - remaining_quantity).max(Decimal::ZERO);
    // Nothing could ever bill it (QA 2026-11-01, T3-4).
    if overage_quantity > Decimal::ZERO && order_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Overage needs an order to be billed on",
        );
    }
    // Without a price it could be approved but never billed, and held the
    // order for good (QA 2026-11-01, Y2 B2).
    let overage_priced = item_context
        .as_ref()
        .is_some_and(|context| context.unit_price_net > Decimal::ZERO);
    if overage_quantity > Decimal::ZERO && !overage_priced {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Overage needs a price on the package item",
        );
    }
    let requires_patient_approval = item_requires_approval || overage_quantity > Decimal::ZERO;
    let approval_status = if requires_patient_approval {
        "pending"
    } else {
        "not_required"
    };

    match sqlx::query(
        r#"INSERT INTO service_package_consumptions (
                patient_service_package_id, package_item_id, order_id, order_leistung_id,
                quantity, overage_quantity, requires_patient_approval,
                approval_status, notes, created_by,
                agency_service_price_version_id, unit_price_net_snapshot,
                currency_snapshot, vat_rate_snapshot, tax_profile_id_snapshot
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                $11, $12, $13, $14, $15
           )
           RETURNING id, consumed_at"#,
    )
    .bind(patient_service_package_id)
    .bind(package_item_id)
    .bind(order_id)
    .bind(body.order_leistung_id)
    .bind(body.quantity.round_commercial(2))
    .bind(overage_quantity.round_commercial(2))
    .bind(requires_patient_approval)
    .bind(approval_status)
    .bind(normalize_optional(body.notes.as_deref()))
    .bind(auth.user_id)
    .bind(
        item_context
            .as_ref()
            .and_then(|context| context.agency_service_price_version_id),
    )
    .bind(
        item_context
            .as_ref()
            .map(|context| context.unit_price_net)
            .unwrap_or(Decimal::ZERO),
    )
    .bind(
        item_context
            .as_ref()
            .map(|context| context.currency.as_str())
            .unwrap_or("EUR"),
    )
    .bind(
        item_context
            .as_ref()
            .map(|context| context.vat_rate)
            .unwrap_or(Decimal::ZERO),
    )
    .bind(
        item_context
            .as_ref()
            .and_then(|context| context.tax_profile_id),
    )
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let consumption_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "service_package.consumed",
                patient_id,
                serde_json::json!({
                    "patient_service_package_id": patient_service_package_id,
                    "package_item_id": package_item_id,
                    "consumption_id": consumption_id,
                }),
            )
            .await;
            Json(serde_json::json!({
                "id": consumption_id,
                "patient_service_package_id": patient_service_package_id,
                "package_item_id": package_item_id,
                "quantity": decimal_to_string(body.quantity),
                "overage_quantity": decimal_to_string(overage_quantity),
                "requires_patient_approval": requires_patient_approval,
                "approval_status": approval_status,
                "consumed_at": row.try_get::<chrono::DateTime<Utc>, _>("consumed_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            }))
            .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_service_package_id = %patient_service_package_id, "create package consumption");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record package consumption",
            )
        }
    }
}

async fn update_overage_approval(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, patient_service_package_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateOverageApprovalRequest>,
) -> axum::response::Response {
    if !matches!(auth.role, Role::Ceo | Role::Billing) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if !is_valid_approval_status(&body.approval_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid approval_status");
    }
    let notes = normalize_optional(body.notes.as_deref());
    if body.withdraw_approved && body.approval_status != "declined" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a decline takes back an approved overage",
        );
    }
    if body.withdraw_approved && notes.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Declining an approved overage needs a reason",
        );
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }
    let Some(PatientPackageContext { package_id, .. }) =
        (match load_patient_package_context(&state, patient_id, patient_service_package_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        })
    else {
        return err(StatusCode::NOT_FOUND, "Patient service package not found");
    };
    if let Some(package_item_id) = body.package_item_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM service_package_items WHERE id = $1 AND package_id = $2)",
        )
        .bind(package_item_id)
        .bind(package_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Package item not found");
        }
    }

    let result: Result<u64, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let updated = sqlx::query(
            r#"UPDATE service_package_consumptions
           SET approval_status = $3,
               -- The note covers the whole row, the reason only its overage:
               -- a withdrawal adds to it (QA 2026-11-01, Z1 N4).
               notes = CASE WHEN $5 THEN concat_ws(E'\n', NULLIF(notes, ''), $4)
                            ELSE COALESCE($4, notes) END
           WHERE patient_service_package_id = $1
             AND (
                    ($2::uuid IS NULL AND package_item_id IS NULL)
                 OR package_item_id = $2
             )
             -- Also an item that asks for approval without overage: it stayed
             -- pending for good (QA 2026-11-01, T3-5). An approved overage that
             -- nothing can bill is taken back with a reason, else it held the
             -- order for good (QA 2026-11-01, Y2 B2, B3).
             AND CASE WHEN $5
                      THEN approval_status = 'approved'
                           AND invoice_id IS NULL
                           AND overage_quantity > 0
                      ELSE approval_status = 'pending'
                 END
           RETURNING id, overage_quantity,
                     ROUND(overage_quantity * COALESCE(unit_price_net_snapshot, 0), 2)
                         AS amount_net"#,
        )
        .bind(patient_service_package_id)
        .bind(body.package_item_id)
        .bind(body.approval_status.clone())
        .bind(notes.clone())
        .bind(body.withdraw_approved)
        .fetch_all(&mut *tx)
        .await?;
        let rows_affected = updated.len() as u64;
        if rows_affected > 0 {
            let consumptions: Vec<serde_json::Value> = updated
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "overage_quantity": row
                            .try_get::<Decimal, _>("overage_quantity")
                            .map(decimal_to_string)
                            .unwrap_or_default(),
                        "amount_net": row
                            .try_get::<Decimal, _>("amount_net")
                            .map(decimal_to_string)
                            .unwrap_or_default(),
                    })
                })
                .collect();
            crate::audit::write_in_transaction(
                &mut tx,
                &crate::audit::domain_event(
                    "update_package_overage_approval",
                    Some(auth.user_id),
                    "patient",
                    Some(patient_id),
                    serde_json::json!({
                        "patient_service_package_id": patient_service_package_id,
                        "package_item_id": body.package_item_id,
                        "approval_status": body.approval_status,
                        "updated_count": rows_affected,
                        "withdrawn_approved": body.withdraw_approved,
                        "reason": if body.withdraw_approved { notes.clone() } else { None },
                        "consumptions": consumptions,
                    }),
                ),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(rows_affected)
    }
    .await;
    match result {
        // A 200 with nothing changed read as done (QA 2026-11-01, Y2 B5).
        Ok(0) => err(
            StatusCode::CONFLICT,
            if body.withdraw_approved {
                "No approved overage of this item is left to decline"
            } else {
                "No overage of this item awaits a decision"
            },
        ),
        Ok(updated_count) => {
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "service_package.overage_updated",
                patient_id,
                serde_json::json!({
                    "patient_service_package_id": patient_service_package_id,
                    "package_item_id": body.package_item_id,
                    "approval_status": body.approval_status.clone(),
                    "updated_count": updated_count,
                }),
            )
            .await;
            Json(serde_json::json!({
                "patient_service_package_id": patient_service_package_id,
                "package_item_id": body.package_item_id,
                "approval_status": body.approval_status,
                "updated_count": updated_count,
            }))
            .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_service_package_id = %patient_service_package_id, "update overage approval");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update overage approval",
            )
        }
    }
}

/// The tariffs an order can carry (owner decision 2026-10-05): GMED One,
/// GMED Reserve and the organisation of a treatment.
fn is_order_tariff(package_key: &str) -> bool {
    subscription_kind(package_key) != "other"
}

/// The patient of an order, or 422 for an order without one (a lead's
/// order before conversion).
async fn order_patient(state: &AppState, order_id: Uuid) -> Result<Uuid, axum::response::Response> {
    match sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(Some(patient_id))) => Ok(patient_id),
        Ok(Some(None)) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The order has no patient yet",
        )),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Order not found")),
        Err(error) => {
            tracing::error!(%error, %order_id, "load order patient");
            Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))
        }
    }
}

/// The tariff chosen for an order and the tariffs on offer.
async fn order_subscription_payload(
    state: &AppState,
    order_id: Uuid,
    can_edit: bool,
) -> Result<Value, sqlx::Error> {
    let current = sqlx::query(
        r#"SELECT psp.id, psp.package_id, psp.status, psp.starts_on, psp.ends_on,
                  sp.package_key, sp.name,
                  EXISTS(
                      SELECT 1 FROM service_package_consumptions consumption
                      WHERE consumption.patient_service_package_id = psp.id
                  ) AS has_consumption
           FROM patient_service_packages psp
           JOIN service_packages sp ON sp.id = psp.package_id
           WHERE psp.order_id = $1 AND psp.status IN ('draft', 'active', 'paused')
           ORDER BY psp.assigned_at DESC
           LIMIT 1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await?;
    let options = sqlx::query(
        r#"SELECT id, package_key, name, base_price_gross, currency
           FROM service_packages
           WHERE is_active
           ORDER BY name"#,
    )
    .fetch_all(&state.db)
    .await?;
    // The tariff of a closed order stays as it is.
    let order_open = sqlx::query_scalar::<_, bool>(
        "SELECT status NOT IN ('completed', 'cancelled') FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await?;
    Ok(serde_json::json!({
        "current": current.map(|row| {
            let package_key: String = row.try_get("package_key").unwrap_or_default();
            serde_json::json!({
                "patient_service_package_id": row.try_get::<Uuid, _>("id").ok(),
                "package_id": row.try_get::<Uuid, _>("package_id").ok(),
                "kind": subscription_kind(&package_key),
                "package_key": package_key,
                "name": row.try_get::<String, _>("name").ok(),
                "status": row.try_get::<String, _>("status").ok(),
                "starts_on": row.try_get::<Option<NaiveDate>, _>("starts_on").ok().flatten(),
                "ends_on": row.try_get::<Option<NaiveDate>, _>("ends_on").ok().flatten(),
                "has_consumption": row.try_get::<bool, _>("has_consumption").unwrap_or(false),
            })
        }),
        "options": options
            .iter()
            .filter_map(|row| {
                let package_key: String = row.try_get("package_key").ok()?;
                is_order_tariff(&package_key).then(|| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").ok(),
                        "kind": subscription_kind(&package_key),
                        "package_key": package_key,
                        "name": row.try_get::<String, _>("name").ok(),
                        "base_price_gross": row
                            .try_get::<Decimal, _>("base_price_gross")
                            .ok()
                            .map(decimal_to_string),
                        "currency": row.try_get::<String, _>("currency").ok(),
                    })
                })
            })
            .collect::<Vec<_>>(),
        "can_edit": can_edit && order_open,
    }))
}

fn may_set_order_subscription(role: Role) -> bool {
    role.can(Capability::OrdersEdit) || can_manage_patient_packages(role)
}

/// `GET /orders/{id}/subscription`: the order's tariff (the patient's
/// account type) and the tariffs on offer.
async fn get_order_subscription(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersView) {
        return response;
    }
    // Tariffs and prices are the commercial side of the order: not part of
    // the concierge's or the team lead's projection (QA 2026-10-31).
    if let Err(response) = crate::routes::orders::require_full_order_read(&auth) {
        return response;
    }
    let patient_id = match order_patient(&state, order_id).await {
        Ok(patient_id) => patient_id,
        Err(response) => return response,
    };
    match crate::routes::patients::has_patient_access(&state, &auth, patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    match order_subscription_payload(&state, order_id, may_set_order_subscription(auth.role)).await
    {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => {
            tracing::error!(%error, %order_id, "load order subscription");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

#[derive(Deserialize)]
struct SetOrderSubscriptionRequest {
    /// `null` removes the order's tariff.
    package_id: Option<Uuid>,
    starts_on: Option<String>,
    ends_on: Option<String>,
}

/// `POST /orders/{id}/subscription`: chooses the order's tariff. It becomes
/// the patient's subscription (account type) linked to the order; choosing
/// another tariff or none cancels the previous one of this order.
async fn set_order_subscription(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<SetOrderSubscriptionRequest>,
) -> axum::response::Response {
    if !may_set_order_subscription(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match order_patient(&state, order_id).await {
        Ok(patient_id) => patient_id,
        Err(response) => return response,
    };
    match crate::routes::patients::has_patient_edit_access(&state, &auth, patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let starts_on = match parse_optional_date(body.starts_on.as_deref(), "starts_on") {
        Ok(value) => value.unwrap_or_else(crate::app_time::today),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let ends_on = match parse_optional_date(body.ends_on.as_deref(), "ends_on") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    if ends_on.is_some_and(|ends_on| ends_on < starts_on) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ends_on must not be before starts_on",
        );
    }
    if let Some(package_id) = body.package_id {
        let package_key = sqlx::query_scalar::<_, String>(
            "SELECT package_key FROM service_packages WHERE id = $1 AND is_active",
        )
        .bind(package_id)
        .fetch_optional(&state.db)
        .await;
        match package_key {
            Ok(Some(key)) if is_order_tariff(&key) => {}
            Ok(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Choose GMED One, GMED Reserve or the organisation of a treatment",
                );
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "check tariff");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    // `None`: the order is closed. Read under the row lock. Otherwise whether
    // the tariff changed and which packages it replaced.
    let result: Result<Option<(bool, Vec<Uuid>)>, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let status: String =
            sqlx::query_scalar("SELECT status FROM orders WHERE id = $1 FOR UPDATE")
                .bind(order_id)
                .fetch_one(&mut *tx)
                .await?;
        if matches!(status.as_str(), "completed" | "cancelled") {
            return Ok(None);
        }
        let current = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT package_id FROM patient_service_packages
               WHERE order_id = $1 AND status IN ('draft', 'active', 'paused')"#,
        )
        .bind(order_id)
        .fetch_all(&mut *tx)
        .await?;
        // Choosing the tariff the order already has changes nothing.
        if let Some(package_id) = body.package_id
            && current.len() == 1
            && current[0] == package_id
        {
            tx.commit().await?;
            return Ok(Some((false, current)));
        }
        sqlx::query(
            r#"UPDATE patient_service_packages
               SET status = 'cancelled', updated_at = now()
               WHERE order_id = $1 AND status IN ('draft', 'active', 'paused')"#,
        )
        .bind(order_id)
        .execute(&mut *tx)
        .await?;
        if let Some(package_id) = body.package_id {
            sqlx::query(INSERT_PATIENT_PACKAGE_SQL)
                .bind(patient_id)
                .bind(Some(order_id))
                .bind(package_id)
                // A tariff chosen while the order is paused starts paused;
                // resuming the order resumes it (QA C-02).
                .bind(if status == "paused" {
                    "paused"
                } else {
                    "active"
                })
                .bind(Some(starts_on))
                .bind(ends_on)
                .bind(None::<String>)
                .bind(None::<String>)
                .bind(None::<String>)
                .bind(None::<String>)
                .bind(true)
                .bind(None::<String>)
                .bind(auth.user_id)
                .fetch_one(&mut *tx)
                .await?;
        }
        crate::audit::write_in_transaction(
            &mut tx,
            &crate::audit::domain_event(
                "set_order_subscription",
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "patient_id": patient_id,
                    "package_id": body.package_id,
                    "replaced_package_ids": current,
                    "starts_on": starts_on,
                    "ends_on": ends_on,
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok(Some((true, current)))
    }
    .await;
    let (changed, replaced) = match result {
        Ok(Some(outcome)) => outcome,
        Ok(None) => return crate::routes::orders::order_closed_for_new_services(),
        Err(error) => {
            tracing::error!(%error, %order_id, "set order subscription");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to set the tariff",
            );
        }
    };
    // One notice per save: the new tariff, or the end of the one taken away.
    if changed {
        if let Some(package_id) = body.package_id {
            notify_patient_of_subscription(
                &state,
                patient_id,
                package_id,
                "subscription_assigned",
                "Subscription assigned",
                "A subscription was added to your portal.",
            )
            .await;
        } else if let Some(package_id) = replaced.first().copied() {
            notify_patient_of_subscription(
                &state,
                patient_id,
                package_id,
                "subscription_ended",
                "Subscription ended",
                "Your subscription has ended.",
            )
            .await;
        }
    }
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "service_package.assigned",
        patient_id,
        serde_json::json!({ "order_id": order_id, "package_id": body.package_id }),
    )
    .await;
    match order_subscription_payload(&state, order_id, true).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => {
            tracing::error!(%error, %order_id, "load order subscription");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

#[cfg(test)]
mod subscription_tests {
    use super::*;

    #[test]
    fn a_package_is_consumed_inside_its_period_only() {
        let day = |value: u32| NaiveDate::from_ymd_opt(2026, 11, value);
        let today = day(10).unwrap();
        assert!(package_period_covers(None, None, today));
        assert!(package_period_covers(day(10), day(10), today));
        assert!(!package_period_covers(day(11), None, today));
        assert!(!package_period_covers(None, day(9), today));
    }

    #[test]
    fn the_concierge_reads_packages_without_any_price() {
        assert!(reads_package_catalog_without_prices(Role::Concierge));
        assert!(!reads_package_catalog_without_prices(Role::Sales));
        let full = serde_json::json!({
            "id": "p",
            "package_key": "gmed_one",
            "name": "GMED One",
            "description": "Programm",
            "is_active": true,
            "currency": "EUR",
            "base_price_net": "1000.00",
            "base_price_vat": "190.00",
            "base_price_gross": "1190.00",
            "tax_profile_id": "t",
            "tax_profile_vat_rate": "19",
            "valid_from": "2026-01-01",
            "price_versions": [{ "base_price_net": "900.00" }],
            "usage_count": 4,
            "items": [{
                "id": "i",
                "agency_service_name": "Transfer",
                "description": "Transfer",
                "included_quantity": "2",
                "unit_label": "trip",
                "overage_unit_price_net": "50.00",
                "agency_service_unit_price": "50.00",
                "agency_service_currency": "EUR",
                "agency_service_vat_rate": "19",
                "agency_service_price_version_id": "v",
                "tax_profile_id": "t",
                "tax_profile_name": "Standard",
                "tax_profile_vat_rate": "19",
            }],
        });
        let view = priceless_service_package(&full);
        assert_eq!(view["name"], "GMED One");
        assert_eq!(view["items"][0]["included_quantity"], "2");
        assert_eq!(view["items"][0]["agency_service_name"], "Transfer");
        let package_keys = view.as_object().unwrap();
        for hidden in [
            "currency",
            "base_price_net",
            "base_price_vat",
            "base_price_gross",
            "tax_profile_id",
            "tax_profile_vat_rate",
            "valid_from",
            "price_versions",
            "usage_count",
        ] {
            assert!(!package_keys.contains_key(hidden), "{hidden}");
        }
        let item_keys = view["items"][0].as_object().unwrap();
        for hidden in [
            "overage_unit_price_net",
            "agency_service_unit_price",
            "agency_service_currency",
            "agency_service_vat_rate",
            "agency_service_price_version_id",
            "tax_profile_id",
            "tax_profile_name",
            "tax_profile_vat_rate",
        ] {
            assert!(!item_keys.contains_key(hidden), "{hidden}");
        }
    }

    #[test]
    fn the_three_tariffs_are_the_account_types() {
        assert_eq!(subscription_kind("gmed_one_programm"), "gmed_one");
        assert_eq!(
            subscription_kind("gmed_reserve_programm_35to49_1"),
            "gmed_reserve"
        );
        assert_eq!(subscription_kind("treatment_ambulant_5"), "treatment");
        assert_eq!(subscription_kind("vip_concierge"), "other");
        assert!(is_order_tariff("GMED_ONE_Programm"));
        assert!(!is_order_tariff("vip_concierge"));
    }
}
