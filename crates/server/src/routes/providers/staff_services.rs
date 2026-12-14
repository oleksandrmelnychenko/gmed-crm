use super::*;

#[derive(Deserialize)]
pub(super) struct UpsertServiceRequest {
    pub(super) service_name: String,
    pub(super) description: Option<String>,
    pub(super) price: Option<f64>,
    pub(super) price_type: Option<String>,
    pub(super) price_from: Option<f64>,
    pub(super) price_to: Option<f64>,
    pub(super) price_note: Option<String>,
    pub(super) currency: Option<String>,
    pub(super) valid_from: Option<String>,
    pub(super) valid_to: Option<String>,
    pub(super) taxonomy_node_id: Option<Uuid>,
    pub(super) taxonomy_attributes: Option<Value>,
}

#[derive(Deserialize, Clone)]
pub(super) struct UpsertPersonContactRequest {
    pub(super) contact_kind: String,
    pub(super) contact_type: Option<String>,
    pub(super) value: String,
    pub(super) is_primary: Option<bool>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Clone)]
pub(super) struct UpsertProviderContactRequest {
    pub(super) contact_kind: String,
    pub(super) contact_type: Option<String>,
    pub(super) label: Option<String>,
    pub(super) department: Option<String>,
    pub(super) value: String,
    pub(super) is_primary: Option<bool>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpsertProviderStaffRequest {
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) display_name: String,
    pub(super) role: Option<String>,
    pub(super) department: Option<String>,
    pub(super) gender: Option<String>,
    pub(super) opening_hours: Option<String>,
    pub(super) status: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) contacts: Option<Vec<UpsertPersonContactRequest>>,
}

pub(super) async fn list_provider_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = require_provider_directory_read(&auth) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, false).await {
        return resp;
    }

    if let Err(resp) = ensure_provider_exists(&state, provider_id).await {
        return resp;
    }

    match load_provider_staff_json(&state, provider_id).await {
        Ok(staff) => Json(staff).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn create_provider_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    Json(body): Json<UpsertProviderStaffRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    if let Err(resp) = ensure_provider_exists(&state, provider_id).await {
        return resp;
    }

    let staff = match normalize_provider_staff_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(resp) = ensure_provider_staff_role_exists(&state, &staff.role).await {
        return resp;
    }
    let contacts = staff.contacts.clone();

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to start provider staff create transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create provider staff",
            );
        }
    };

    let row = match sqlx::query(
        r#"INSERT INTO provider_staff (
                provider_id, first_name, last_name, display_name, role,
                department, gender, opening_hours, status, notes, is_active
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11
           )
           RETURNING id, created_at"#,
    )
    .bind(provider_id)
    .bind(staff.first_name)
    .bind(staff.last_name)
    .bind(staff.display_name)
    .bind(staff.role)
    .bind(staff.department)
    .bind(staff.gender)
    .bind(staff.opening_hours)
    .bind(staff.status)
    .bind(staff.notes)
    .bind(staff.is_active)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to create provider staff");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create provider staff",
            );
        }
    };

    let staff_id: Uuid = match row.try_get("id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode staff"),
    };
    if let Some(values) = contacts
        && let Err(resp) =
            replace_person_contacts_tx(&mut tx, provider_id, None, Some(staff_id), &values).await
    {
        return resp;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, staff_id = %staff_id, "Failed to commit provider staff create transaction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create provider staff",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "create_provider_staff",
        "provider_staff",
        Some(staff_id),
        Some(json!({ "provider_id": provider_id, "staff_id": staff_id })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.staff_created",
        provider_id,
        json!({ "provider_id": provider_id, "staff_id": staff_id }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "id": staff_id,
            "created_at": row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|v| v.to_rfc3339())
                .unwrap_or_default(),
        })),
    )
        .into_response()
}

pub(super) async fn update_provider_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, staff_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpsertProviderStaffRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    let staff = match normalize_provider_staff_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(resp) = ensure_provider_staff_role_exists(&state, &staff.role).await {
        return resp;
    }
    let contacts = staff.contacts.clone();

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, staff_id = %staff_id, "Failed to start provider staff update transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider staff",
            );
        }
    };

    match sqlx::query(
        r#"UPDATE provider_staff
           SET first_name = $3,
               last_name = $4,
               display_name = $5,
               role = $6,
               department = $7,
               gender = $8,
               opening_hours = $9,
               status = $10,
               notes = $11,
               is_active = $12,
               updated_at = now()
           WHERE provider_id = $1 AND id = $2"#,
    )
    .bind(provider_id)
    .bind(staff_id)
    .bind(staff.first_name)
    .bind(staff.last_name)
    .bind(staff.display_name)
    .bind(staff.role)
    .bind(staff.department)
    .bind(staff.gender)
    .bind(staff.opening_hours)
    .bind(staff.status)
    .bind(staff.notes)
    .bind(staff.is_active)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Provider staff not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, staff_id = %staff_id, "Failed to update provider staff");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider staff",
            );
        }
    }

    if let Some(values) = contacts
        && let Err(resp) =
            replace_person_contacts_tx(&mut tx, provider_id, None, Some(staff_id), &values).await
    {
        return resp;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, staff_id = %staff_id, "Failed to commit provider staff update transaction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update provider staff",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider_staff",
        "provider_staff",
        Some(staff_id),
        Some(json!({ "provider_id": provider_id, "staff_id": staff_id })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.staff_updated",
        provider_id,
        json!({ "provider_id": provider_id, "staff_id": staff_id }),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn delete_provider_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, staff_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    match sqlx::query("DELETE FROM provider_staff WHERE provider_id = $1 AND id = $2")
        .bind(provider_id)
        .bind(staff_id)
        .execute(&state.db)
        .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Provider staff not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, staff_id = %staff_id, "Failed to delete provider staff");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete provider staff",
            );
        }
    }

    let _ = audit(
        &state,
        auth.user_id,
        "delete_provider_staff",
        "provider_staff",
        Some(staff_id),
        Some(json!({ "provider_id": provider_id, "staff_id": staff_id })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.staff_deleted",
        provider_id,
        json!({ "provider_id": provider_id, "staff_id": staff_id }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn list_services(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = require_provider_directory_read(&auth) {
        return e;
    }
    if provider_prices_hidden(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, false).await {
        return resp;
    }

    if let Err(resp) = ensure_provider_exists(&state, provider_id).await {
        return resp;
    }

    match load_services_json(&state, provider_id).await {
        Ok(services) => Json(services).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn get_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, service_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = require_provider_directory_read(&auth) {
        return e;
    }
    if provider_prices_hidden(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, false).await {
        return resp;
    }

    match sqlx::query(
        r#"SELECT s.id, s.provider_id, s.service_name, s.description, s.price, s.currency,
                  s.price_type, s.price_from, s.price_to, s.price_note,
                  s.valid_from, s.valid_to, s.created_at,
                  s.taxonomy_node_id, s.taxonomy_attributes,
                  ptn.code AS taxonomy_node_code,
                  ptn.name_de AS taxonomy_node_name_de,
                  ptn.name_ru AS taxonomy_node_name_ru
           FROM service_catalog s
           LEFT JOIN provider_taxonomy_nodes ptn ON ptn.id = s.taxonomy_node_id
           WHERE s.provider_id = $1 AND s.id = $2"#,
    )
    .bind(provider_id)
    .bind(service_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Json(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or(service_id),
            "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or(provider_id),
            "service_name": row.try_get::<String, _>("service_name").unwrap_or_default(),
            "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
            "price": row.try_get::<rust_decimal::Decimal, _>("price").unwrap_or(rust_decimal::Decimal::ZERO),
            "price_type": row.try_get::<String, _>("price_type").unwrap_or_else(|_| "fixed".to_string()),
            "price_from": row.try_get::<Option<rust_decimal::Decimal>, _>("price_from").unwrap_or_default(),
            "price_to": row.try_get::<Option<rust_decimal::Decimal>, _>("price_to").unwrap_or_default(),
            "price_note": row.try_get::<Option<String>, _>("price_note").unwrap_or_default(),
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "valid_from": row.try_get::<chrono::NaiveDate, _>("valid_from").map(|v| v.to_string()).unwrap_or_default(),
            "valid_to": row.try_get::<Option<chrono::NaiveDate>, _>("valid_to").unwrap_or_default().map(|v| v.to_string()),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            "taxonomy_node_id": row.try_get::<Option<Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
            "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
            "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
            "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
            "taxonomy_attributes": row.try_get::<Value, _>("taxonomy_attributes").unwrap_or_else(|_| json!({})),
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Service not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, service_id = %service_id, "Failed to get service");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to get service")
        }
    }
}

pub(super) async fn create_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    Json(body): Json<UpsertServiceRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    let service = match normalize_service_payload(body) {
        Ok(payload) => payload,
        Err(message) => return service_payload_err(message),
    };
    let provider_type = match load_provider_type(&state, provider_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) =
        validate_service_taxonomy_node(&state, &provider_type, service.taxonomy_node_id).await
    {
        return resp;
    }

    let row = match sqlx::query(
        r#"INSERT INTO service_catalog (
                provider_id, service_name, description, price,
                price_type, price_from, price_to, price_note,
                currency, valid_from, valid_to,
                taxonomy_node_id, taxonomy_attributes
           ) VALUES (
                $1, $2, $3, $4,
                $5, $6, $7, $8,
                $9, $10, $11,
                $12, $13
           )
           RETURNING id, created_at"#,
    )
    .bind(provider_id)
    .bind(service.service_name)
    .bind(service.description)
    .bind(service.price)
    .bind(service.price_type)
    .bind(service.price_from)
    .bind(service.price_to)
    .bind(service.price_note)
    .bind(service.currency)
    .bind(service.valid_from)
    .bind(service.valid_to)
    .bind(service.taxonomy_node_id)
    .bind(service.taxonomy_attributes)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to create service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create service",
            );
        }
    };

    let service_id: Uuid = match row.try_get("id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode service",
            );
        }
    };

    let _ = audit(
        &state,
        auth.user_id,
        "create_provider_service",
        "provider_service",
        Some(service_id),
        Some(json!({ "provider_id": provider_id, "service_id": service_id })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.service_created",
        provider_id,
        json!({ "provider_id": provider_id, "service_id": service_id }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "id": service_id,
            "created_at": row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|v| v.to_rfc3339())
                .unwrap_or_default(),
        })),
    )
        .into_response()
}

pub(super) async fn update_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, service_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpsertServiceRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    let service = match normalize_service_payload(body) {
        Ok(payload) => payload,
        Err(message) => return service_payload_err(message),
    };
    let provider_type = match load_provider_type(&state, provider_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) =
        validate_service_taxonomy_node(&state, &provider_type, service.taxonomy_node_id).await
    {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE service_catalog
           SET service_name = $3,
               description = $4,
               price = $5,
               price_type = $6,
               price_from = $7,
               price_to = $8,
               price_note = $9,
               currency = $10,
               valid_from = $11,
               valid_to = $12,
               taxonomy_node_id = $13,
               taxonomy_attributes = $14
           WHERE provider_id = $1 AND id = $2"#,
    )
    .bind(provider_id)
    .bind(service_id)
    .bind(service.service_name)
    .bind(service.description)
    .bind(service.price)
    .bind(service.price_type)
    .bind(service.price_from)
    .bind(service.price_to)
    .bind(service.price_note)
    .bind(service.currency)
    .bind(service.valid_from)
    .bind(service.valid_to)
    .bind(service.taxonomy_node_id)
    .bind(service.taxonomy_attributes)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Service not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, service_id = %service_id, "Failed to update service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update service",
            );
        }
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider_service",
        "provider_service",
        Some(service_id),
        Some(json!({ "provider_id": provider_id, "service_id": service_id })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.service_updated",
        provider_id,
        json!({ "provider_id": provider_id, "service_id": service_id }),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn delete_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, service_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    match sqlx::query("DELETE FROM service_catalog WHERE provider_id = $1 AND id = $2")
        .bind(provider_id)
        .bind(service_id)
        .execute(&state.db)
        .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Service not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, service_id = %service_id, "Failed to delete service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete service",
            );
        }
    }

    let _ = audit(
        &state,
        auth.user_id,
        "delete_provider_service",
        "provider_service",
        Some(service_id),
        Some(json!({ "provider_id": provider_id, "service_id": service_id })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.service_deleted",
        provider_id,
        json!({ "provider_id": provider_id, "service_id": service_id }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}
