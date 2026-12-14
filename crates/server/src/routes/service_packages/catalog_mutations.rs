use super::*;

pub(super) async fn create_service_package(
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

pub(super) async fn update_service_package(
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

pub(super) async fn save_service_package_price_version(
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

pub(super) async fn create_service_package_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(package_id): Path<Uuid>,
    Json(body): Json<CreateServicePackagePriceVersionRequest>,
) -> axum::response::Response {
    save_service_package_price_version(&state, &auth, package_id, None, body).await
}

pub(super) async fn update_service_package_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((package_id, price_version_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreateServicePackagePriceVersionRequest>,
) -> axum::response::Response {
    save_service_package_price_version(&state, &auth, package_id, Some(price_version_id), body)
        .await
}

pub(super) const PACKAGE_USAGE_SQL: &str = r#"SELECT (
        (SELECT COUNT(*) FROM patient_service_packages WHERE package_id = $1)
      + (SELECT COUNT(*) FROM lead_portal_plan_requests WHERE package_id = $1)
    )::BIGINT"#;

pub(super) async fn delete_service_package(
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

pub(super) async fn delete_service_package_price_version(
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
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "price_version_last",
                "message": "The only price version cannot be deleted",
            })),
        )
            .into_response();
    }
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
