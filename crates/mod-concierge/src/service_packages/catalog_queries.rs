use super::*;

pub(super) async fn load_service_package_payloads(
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

pub(super) async fn replace_package_items(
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

pub(super) fn validate_package_items(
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

pub(super) async fn validate_package_item_references(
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

pub(super) async fn list_service_packages(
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
                .filter(|package| package["is_active"].as_bool() == Some(true))
                .map(priceless_service_package)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Ok(packages) => Json(packages).into_response(),
        Err(resp) => resp,
    }
}

pub(super) fn reads_package_catalog_without_prices(role: Role) -> bool {
    role == Role::Concierge
}

pub(super) const PRICELESS_PACKAGE_FIELDS: &[&str] =
    &["id", "package_key", "name", "description", "is_active"];

pub(super) const PRICELESS_PACKAGE_ITEM_FIELDS: &[&str] = &[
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

pub(super) fn pick_fields(value: &Value, fields: &[&str]) -> serde_json::Map<String, Value> {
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

pub(super) fn priceless_service_package(package: &Value) -> Value {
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
