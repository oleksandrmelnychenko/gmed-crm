use super::*;

pub(super) fn normalize_agency_service_key(value: &str) -> Result<String, &'static str> {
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

pub(super) fn parse_agency_service_key_update(
    value: Option<&str>,
) -> Result<AgencyServiceKeyUpdate, &'static str> {
    match value {
        None => Ok(AgencyServiceKeyUpdate::Keep),
        Some(raw) if raw.trim().is_empty() => Ok(AgencyServiceKeyUpdate::ClearToGenerated),
        Some(raw) => normalize_agency_service_key(raw).map(AgencyServiceKeyUpdate::Set),
    }
}

pub(super) fn normalize_agency_service_payload(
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
        .map(gmed_doc_engine::service_description::normalize_items)
        .transpose()?;
    let description = match description_items.as_ref() {
        Some(items) => gmed_doc_engine::service_description::items_text(items),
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

pub(super) fn normalize_agency_service_price_version(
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

pub(super) fn generate_agency_service_key(service_name: &str) -> String {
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

pub fn reads_agency_catalog_without_prices(role: Role) -> bool {
    role == Role::Concierge
}

pub(super) const PRICELESS_AGENCY_SERVICE_FIELDS: &[&str] = &[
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

pub fn priceless_agency_service(item: &Value) -> Value {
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

pub(super) async fn list_agency_services(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(mut query): Query<ListAgencyServicesQuery>,
) -> axum::response::Response {
    let priceless = !can_read_contracts(auth.role);
    if priceless && !reads_agency_catalog_without_prices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if priceless {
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

pub(super) async fn create_agency_service(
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

pub(super) async fn update_agency_service(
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

pub(super) async fn save_agency_service_price_version(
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

pub(super) async fn create_agency_service_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<CreateAgencyServicePriceVersionRequest>,
) -> axum::response::Response {
    save_agency_service_price_version(&state, &auth, service_id, None, body).await
}

pub(super) async fn update_agency_service_price_version(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, price_version_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreateAgencyServicePriceVersionRequest>,
) -> axum::response::Response {
    save_agency_service_price_version(&state, &auth, service_id, Some(price_version_id), body).await
}

pub(super) async fn delete_agency_service_price_version(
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

pub(super) async fn reorder_agency_services(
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

pub(super) async fn delete_agency_service(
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
