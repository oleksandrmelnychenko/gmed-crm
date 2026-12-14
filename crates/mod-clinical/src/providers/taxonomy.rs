use super::*;

#[derive(Deserialize)]
pub(super) struct ListSpecializationsQuery {
    pub(super) include_inactive: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct ListInsuranceProvidersQuery {
    pub(super) include_inactive: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct ListProviderTaxonomyQuery {
    pub(super) include_inactive: Option<bool>,
    pub(super) provider_type: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ListStaffRolesQuery {
    pub(super) include_inactive: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct UpsertProviderStaffRoleRequest {
    pub(super) code: Option<String>,
    pub(super) name_en: String,
    pub(super) name_de: Option<String>,
    pub(super) name_ru: Option<String>,
    pub(super) sort_order: Option<i32>,
    pub(super) is_active: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct UpsertSpecializationRequest {
    pub(super) code: Option<String>,
    pub(super) name_en: String,
    pub(super) name_de: Option<String>,
    pub(super) name_ru: Option<String>,
    pub(super) name_es: Option<String>,
    pub(super) sort_order: Option<i32>,
    pub(super) is_active: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) anamnesis_template: Option<Option<String>>,
}

pub(super) fn deserialize_explicit_nullable_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

pub(super) async fn list_specializations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListSpecializationsQuery>,
) -> axum::response::Response {
    if let Err(e) = require_provider_catalog_read(&auth, true) {
        return e;
    }

    match load_specializations_json(&state, query.include_inactive.unwrap_or(false)).await {
        Ok(items) => Json(items).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn list_insurance_providers(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListInsuranceProvidersQuery>,
) -> axum::response::Response {
    if let Err(e) = require_provider_catalog_read(&auth, true) {
        return e;
    }

    match load_insurance_providers_json(&state, query.include_inactive.unwrap_or(false)).await {
        Ok(items) => Json(items).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn list_provider_taxonomy(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListProviderTaxonomyQuery>,
) -> axum::response::Response {
    if let Err(e) = require_provider_catalog_read(&auth, true) {
        return e;
    }

    let provider_type = normalize_optional(query.provider_type);
    if let Some(ref provider_type) = provider_type
        && !is_valid_provider_type(provider_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid provider type");
    }

    match load_provider_taxonomy_nodes_json(
        &state,
        query.include_inactive.unwrap_or(false),
        provider_type.as_deref(),
    )
    .await
    {
        Ok(items) => Json(items).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn create_specialization(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<UpsertSpecializationRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    let specialization = match normalize_specialization_payload(body, true) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let code = specialization
        .code
        .unwrap_or_else(|| specialization_code(&specialization.name_en));

    let row = match sqlx::query(
        r#"INSERT INTO medical_specializations (
                code, name_en, name_de, name_ru, name_es, sort_order, is_active,
                anamnesis_template
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
           ON CONFLICT (code) DO UPDATE
           SET name_en = EXCLUDED.name_en,
               name_de = EXCLUDED.name_de,
               name_ru = EXCLUDED.name_ru,
               name_es = EXCLUDED.name_es,
               sort_order = EXCLUDED.sort_order,
               is_active = EXCLUDED.is_active,
               anamnesis_template = EXCLUDED.anamnesis_template,
               deleted_at = NULL,
               updated_at = now()
           WHERE medical_specializations.deleted_at IS NOT NULL
           RETURNING id"#,
    )
    .bind(&code)
    .bind(&specialization.name_en)
    .bind(&specialization.name_de)
    .bind(&specialization.name_ru)
    .bind(&specialization.name_es)
    .bind(specialization.sort_order)
    .bind(specialization.is_active)
    .bind(specialization.anamnesis_template.clone().flatten())
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::CONFLICT, "Specialization already exists"),
        Err(e) => {
            tracing::error!(error = %e, specialization = %code, "Failed to create specialization");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create specialization",
            );
        }
    };

    let specialization_id: Uuid = match row.try_get("id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode specialization",
            );
        }
    };
    let _ = audit(
        &state,
        auth.user_id,
        "create_provider_specialization",
        "medical_specialization",
        Some(specialization_id),
        Some(json!({ "code": code })),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({ "id": specialization_id })),
    )
        .into_response()
}

pub(super) async fn update_specialization(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(specialization_id): Path<Uuid>,
    Json(body): Json<UpsertSpecializationRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    let specialization = match normalize_specialization_payload(body, false) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    match sqlx::query(
        r#"UPDATE medical_specializations
           SET name_en = $2,
               name_de = $3,
               name_ru = $4,
               name_es = $5,
               sort_order = $6,
               is_active = $7,
               anamnesis_template = CASE WHEN $8 THEN $9 ELSE anamnesis_template END,
               updated_at = now()
           WHERE id = $1 AND deleted_at IS NULL"#,
    )
    .bind(specialization_id)
    .bind(&specialization.name_en)
    .bind(&specialization.name_de)
    .bind(&specialization.name_ru)
    .bind(&specialization.name_es)
    .bind(specialization.sort_order)
    .bind(specialization.is_active)
    .bind(specialization.anamnesis_template.is_some())
    .bind(specialization.anamnesis_template.clone().flatten())
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Specialization not found"),
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to update specialization");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specialization",
            );
        }
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider_specialization",
        "medical_specialization",
        Some(specialization_id),
        Some(json!({ "specialization_id": specialization_id })),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn activate_specialization(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(specialization_id): Path<Uuid>,
) -> axum::response::Response {
    toggle_specialization_active(state, auth, specialization_id, true).await
}

pub(super) async fn deactivate_specialization(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(specialization_id): Path<Uuid>,
) -> axum::response::Response {
    toggle_specialization_active(state, auth, specialization_id, false).await
}

pub(super) async fn delete_specialization(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(specialization_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    match sqlx::query(
        r#"UPDATE medical_specializations
           SET is_active = FALSE,
               deleted_at = COALESCE(deleted_at, now()),
               updated_at = now()
           WHERE id = $1 AND deleted_at IS NULL"#,
    )
    .bind(specialization_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Specialization not found"),
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to delete specialization");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete specialization",
            );
        }
    }

    let _ = audit(
        &state,
        auth.user_id,
        "delete_provider_specialization",
        "medical_specialization",
        Some(specialization_id),
        Some(json!({ "specialization_id": specialization_id })),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn list_provider_staff_roles(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListStaffRolesQuery>,
) -> axum::response::Response {
    if let Err(e) = require_provider_catalog_read(&auth, false) {
        return e;
    }

    match load_provider_staff_roles_json(&state, query.include_inactive.unwrap_or(false)).await {
        Ok(items) => Json(items).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn create_provider_staff_role(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<UpsertProviderStaffRoleRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    let role = match normalize_provider_staff_role_payload(body, true) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let code = role.code.unwrap_or_else(|| staff_role_code(&role.name_en));

    let row = match sqlx::query(
        r#"INSERT INTO provider_staff_roles (
                code, name_en, name_de, name_ru, sort_order, is_active
           ) VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id"#,
    )
    .bind(&code)
    .bind(&role.name_en)
    .bind(&role.name_de)
    .bind(&role.name_ru)
    .bind(role.sort_order)
    .bind(role.is_active)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) if is_unique_violation(&e) => {
            return err(StatusCode::CONFLICT, "Provider staff role already exists");
        }
        Err(e) => {
            tracing::error!(error = %e, role = %code, "Failed to create provider staff role");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create provider staff role",
            );
        }
    };

    let role_id: Uuid = match row.try_get("id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode staff role",
            );
        }
    };
    let _ = audit(
        &state,
        auth.user_id,
        "create_provider_staff_role",
        "provider_staff_role",
        Some(role_id),
        Some(json!({ "code": code })),
    )
    .await;

    (StatusCode::CREATED, Json(json!({ "id": role_id }))).into_response()
}

pub(super) async fn update_provider_staff_role(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(role_id): Path<Uuid>,
    Json(body): Json<UpsertProviderStaffRoleRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    let role = match normalize_provider_staff_role_payload(body, false) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    match sqlx::query(
        r#"UPDATE provider_staff_roles
           SET name_en = $2,
               name_de = $3,
               name_ru = $4,
               sort_order = $5,
               is_active = $6,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(role_id)
    .bind(&role.name_en)
    .bind(&role.name_de)
    .bind(&role.name_ru)
    .bind(role.sort_order)
    .bind(role.is_active)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Provider staff role not found"),
        Err(e) => {
            tracing::error!(error = %e, role_id = %role_id, "Failed to update provider staff role");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider staff role",
            );
        }
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider_staff_role",
        "provider_staff_role",
        Some(role_id),
        Some(json!({ "role_id": role_id })),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn activate_provider_staff_role(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(role_id): Path<Uuid>,
) -> axum::response::Response {
    toggle_provider_staff_role_active(state, auth, role_id, true).await
}

pub(super) async fn deactivate_provider_staff_role(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(role_id): Path<Uuid>,
) -> axum::response::Response {
    toggle_provider_staff_role_active(state, auth, role_id, false).await
}

pub(super) async fn load_specializations_json(
    state: &AppState,
    include_inactive: bool,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT ms.id,
                  ms.code,
                  ms.name_en,
                  ms.name_de,
                  ms.name_ru,
                  ms.name_es,
                  ms.is_active,
                  ms.sort_order,
                  ms.anamnesis_template,
                  ms.created_at,
                  ms.updated_at,
                  COUNT(DISTINCT wt.id) AS work_type_count
           FROM medical_specializations ms
           LEFT JOIN medical_specialization_work_type_assignments assignment
             ON assignment.specialization_id = ms.id
           LEFT JOIN medical_specialization_work_types wt
             ON wt.id = assignment.work_type_id
            AND wt.deleted_at IS NULL
           WHERE ms.deleted_at IS NULL
             AND ($1 OR ms.is_active = TRUE)
           GROUP BY ms.id
           ORDER BY ms.is_active DESC,
                    ms.sort_order,
                    COALESCE(ms.name_de, ms.name_en),
                    ms.name_en"#,
    )
    .bind(include_inactive)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to load specializations");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load specializations",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "code": row.try_get::<String, _>("code").unwrap_or_default(),
                "name_en": row.try_get::<String, _>("name_en").unwrap_or_default(),
                "name_de": row.try_get::<Option<String>, _>("name_de").unwrap_or_default(),
                "name_ru": row.try_get::<Option<String>, _>("name_ru").unwrap_or_default(),
                "name_es": row.try_get::<Option<String>, _>("name_es").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or_default(),
                "anamnesis_template": row.try_get::<Option<String>, _>("anamnesis_template").unwrap_or_default(),
                "work_type_count": row.try_get::<i64, _>("work_type_count").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect())
}

pub(super) async fn toggle_specialization_active(
    state: AppState,
    auth: AuthUser,
    specialization_id: Uuid,
    is_active: bool,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    match sqlx::query(
        "UPDATE medical_specializations SET is_active = $2, updated_at = now() WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(specialization_id)
    .bind(is_active)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Specialization not found"),
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to toggle specialization");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specialization",
            );
        }
    }

    let action = if is_active {
        "activate_provider_specialization"
    } else {
        "deactivate_provider_specialization"
    };
    let _ = audit(
        &state,
        auth.user_id,
        action,
        "medical_specialization",
        Some(specialization_id),
        Some(json!({ "specialization_id": specialization_id, "is_active": is_active })),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn load_provider_staff_roles_json(
    state: &AppState,
    include_inactive: bool,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, code, name_en, name_de, name_ru, is_active, sort_order, created_at, updated_at
           FROM provider_staff_roles
           WHERE $1 OR is_active = TRUE
           ORDER BY is_active DESC, sort_order, name_en"#,
    )
    .bind(include_inactive)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to load provider staff roles");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider staff roles",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "code": row.try_get::<String, _>("code").unwrap_or_default(),
                "name_en": row.try_get::<String, _>("name_en").unwrap_or_default(),
                "name_de": row.try_get::<Option<String>, _>("name_de").unwrap_or_default(),
                "name_ru": row.try_get::<Option<String>, _>("name_ru").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect())
}

pub(super) async fn load_insurance_providers_json(
    state: &AppState,
    include_inactive: bool,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"WITH patient_insurance_options AS (
               SELECT
                   NULL::uuid AS id,
                   btrim(p.insurance_provider) AS name,
                   TRUE AS is_active,
                   NULL::timestamptz AS created_at,
                   NULL::timestamptz AS updated_at,
                   1 AS source_rank
               FROM patients p
               WHERE p.insurance_provider IS NOT NULL
                 AND btrim(p.insurance_provider) <> ''
                 AND NOT EXISTS (
                     SELECT 1
                     FROM insurance_providers ip
                     WHERE ip.normalized_name = lower(regexp_replace(btrim(p.insurance_provider), '[[:space:]]+', ' ', 'g'))
                 )
           ),
           registry_options AS (
               SELECT id, name, is_active, created_at, updated_at, 0 AS source_rank
               FROM insurance_providers
               WHERE $1 OR is_active = TRUE
           ),
           ranked_options AS (
               SELECT DISTINCT ON (lower(regexp_replace(btrim(name), '[[:space:]]+', ' ', 'g')))
                   id, name, is_active, created_at, updated_at
               FROM (
                   SELECT * FROM registry_options
                   UNION ALL
                   SELECT * FROM patient_insurance_options
               ) options
               ORDER BY lower(regexp_replace(btrim(name), '[[:space:]]+', ' ', 'g')),
                        source_rank,
                        is_active DESC,
                        name
           )
           SELECT id, name, is_active, created_at, updated_at
           FROM ranked_options
           ORDER BY is_active DESC, name"#,
    )
    .bind(include_inactive)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to load insurance providers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load insurance providers",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let name = row.try_get::<String, _>("name").unwrap_or_default();
            let id = row
                .try_get::<Option<Uuid>, _>("id")
                .ok()
                .flatten()
                .map(|id| id.to_string())
                .unwrap_or_else(|| format!("patient-insurance:{name}"));
            json!({
                "id": id,
                "name": name,
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                "created_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("created_at").ok().flatten().map(|v| v.to_rfc3339()).unwrap_or_default(),
                "updated_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("updated_at").ok().flatten().map(|v| v.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect())
}

pub(super) async fn ensure_provider_staff_role_exists(
    state: &AppState,
    code: &str,
) -> Result<(), axum::response::Response> {
    let exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM provider_staff_roles WHERE code = $1
           )"#,
    )
    .bind(code)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, role = %code, "Failed to validate provider staff role");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate provider staff role",
        )
    })?;

    if exists {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Provider staff role is invalid",
        ))
    }
}

pub(super) async fn toggle_provider_staff_role_active(
    state: AppState,
    auth: AuthUser,
    role_id: Uuid,
    is_active: bool,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    match sqlx::query(
        "UPDATE provider_staff_roles SET is_active = $2, updated_at = now() WHERE id = $1",
    )
    .bind(role_id)
    .bind(is_active)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Provider staff role not found"),
        Err(e) => {
            tracing::error!(error = %e, role_id = %role_id, "Failed to toggle provider staff role");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider staff role",
            );
        }
    }

    let action = if is_active {
        "activate_provider_staff_role"
    } else {
        "deactivate_provider_staff_role"
    };
    let _ = audit(
        &state,
        auth.user_id,
        action,
        "provider_staff_role",
        Some(role_id),
        Some(json!({ "role_id": role_id, "is_active": is_active })),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}
