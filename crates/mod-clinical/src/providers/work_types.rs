use super::*;

#[derive(Deserialize)]
pub(super) struct ListSpecializationWorkTypesQuery {
    pub(super) include_inactive: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct UpsertSpecializationWorkTypeDescriptionRequest {
    pub(super) id: Option<Uuid>,
    pub(super) language_code: String,
    pub(super) body: String,
    pub(super) sort_order: Option<i32>,
    pub(super) is_active: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct UpsertSpecializationWorkTypeRequest {
    pub(super) code: Option<String>,
    pub(super) specialization_ids: Option<Vec<Uuid>>,
    pub(super) name_de: String,
    pub(super) name_ru: String,
    pub(super) name_en: Option<String>,
    pub(super) name_es: Option<String>,
    pub(super) min_price_eur: Decimal,
    pub(super) max_price_eur: Decimal,
    pub(super) duration_hours: Option<i32>,
    pub(super) sort_order: Option<i32>,
    pub(super) is_active: Option<bool>,
    pub(super) descriptions: Vec<UpsertSpecializationWorkTypeDescriptionRequest>,
}

pub(super) async fn list_specialization_work_types(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(specialization_id): Path<Uuid>,
    Query(query): Query<ListSpecializationWorkTypesQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersView) {
        return e;
    }

    match load_specialization_work_types_json(
        &state,
        specialization_id,
        query.include_inactive.unwrap_or(false),
        None,
    )
    .await
    {
        Ok(items) if work_type_prices_hidden(auth.role) => Json(
            items
                .into_iter()
                .map(without_work_type_prices)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Ok(items) => Json(items).into_response(),
        Err(response) => response,
    }
}

pub(super) async fn get_specialization_work_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((specialization_id, work_type_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersView) {
        return e;
    }

    match load_specialization_work_types_json(&state, specialization_id, true, Some(work_type_id))
        .await
    {
        Ok(mut items) => match items.pop() {
            Some(item) if work_type_prices_hidden(auth.role) => {
                Json(without_work_type_prices(item)).into_response()
            }
            Some(item) => Json(item).into_response(),
            None => err(StatusCode::NOT_FOUND, "Specialization work type not found"),
        },
        Err(response) => response,
    }
}

pub(super) async fn create_specialization_work_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(specialization_id): Path<Uuid>,
    Json(body): Json<UpsertSpecializationWorkTypeRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    let work_type = match normalize_specialization_work_type_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let code = work_type
        .code
        .clone()
        .unwrap_or_else(|| specialization_code(&work_type.name_de));
    if code.len() > 120 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Work type code is too long",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to begin specialization work type create");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create specialization work type",
            );
        }
    };
    if let Err(response) = ensure_specialization_exists_tx(&mut tx, specialization_id).await {
        return response;
    }

    let row = match sqlx::query(
        r#"INSERT INTO medical_specialization_work_types (
                specialization_id,
                code,
                name_de,
                name_ru,
                name_en,
                name_es,
                min_price_eur,
                max_price_eur,
                duration_hours,
                sort_order,
                is_active
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
           RETURNING id"#,
    )
    .bind(specialization_id)
    .bind(&code)
    .bind(&work_type.name_de)
    .bind(&work_type.name_ru)
    .bind(&work_type.name_en)
    .bind(&work_type.name_es)
    .bind(work_type.min_price_eur)
    .bind(work_type.max_price_eur)
    .bind(work_type.duration_hours)
    .bind(work_type.sort_order)
    .bind(work_type.is_active)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) if is_unique_violation(&e) => {
            return err(
                StatusCode::CONFLICT,
                "Specialization work type code already exists",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, code = %code, "Failed to create specialization work type");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create specialization work type",
            );
        }
    };
    let work_type_id = match row.try_get::<Uuid, _>("id") {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to decode specialization work type");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create specialization work type",
            );
        }
    };

    if let Err(response) =
        sync_specialization_work_type_assignments_tx(&mut tx, work_type_id, &[specialization_id])
            .await
    {
        return response;
    }
    if let Err(response) = sync_specialization_work_type_descriptions_tx(
        &mut tx,
        work_type_id,
        &work_type.descriptions,
    )
    .await
    {
        return response;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to commit specialization work type create");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create specialization work type",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "create_provider_specialization_work_type",
        "medical_specialization_work_type",
        Some(work_type_id),
        Some(json!({
            "specialization_id": specialization_id,
            "code": code,
            "description_count": work_type.descriptions.len(),
        })),
    )
    .await;

    match load_specialization_work_types_json(&state, specialization_id, true, Some(work_type_id))
        .await
    {
        Ok(mut items) => match items.pop() {
            Some(item) => (StatusCode::CREATED, Json(item)).into_response(),
            None => err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load created specialization work type",
            ),
        },
        Err(response) => response,
    }
}

pub(super) async fn update_specialization_work_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((specialization_id, work_type_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpsertSpecializationWorkTypeRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    let work_type = match normalize_specialization_work_type_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to begin specialization work type update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specialization work type",
            );
        }
    };

    let current_primary_specialization_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT wt.specialization_id
           FROM medical_specialization_work_types wt
           JOIN medical_specialization_work_type_assignments assignment
             ON assignment.work_type_id = wt.id
            AND assignment.specialization_id = $2
           WHERE wt.id = $1
             AND wt.deleted_at IS NULL
           FOR UPDATE OF wt"#,
    )
    .bind(work_type_id)
    .bind(specialization_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => {
            return err(StatusCode::NOT_FOUND, "Specialization work type not found");
        }
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to lock specialization work type");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specialization work type",
            );
        }
    };

    let specialization_ids = match work_type.specialization_ids.clone() {
        Some(ids) => ids,
        None => match sqlx::query_scalar::<_, Uuid>(
            r#"SELECT specialization_id
               FROM medical_specialization_work_type_assignments
               WHERE work_type_id = $1
               ORDER BY specialization_id"#,
        )
        .bind(work_type_id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(ids) if !ids.is_empty() => ids,
            Ok(_) => vec![current_primary_specialization_id],
            Err(e) => {
                tracing::error!(error = %e, work_type_id = %work_type_id, "Failed to load specialization work type assignments");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update specialization work type",
                );
            }
        },
    };
    let primary_specialization_id =
        if specialization_ids.contains(&current_primary_specialization_id) {
            current_primary_specialization_id
        } else {
            specialization_ids[0]
        };
    if let Err(response) =
        sync_specialization_work_type_assignments_tx(&mut tx, work_type_id, &specialization_ids)
            .await
    {
        return response;
    }

    match sqlx::query(
        r#"UPDATE medical_specialization_work_types
           SET specialization_id = $2,
               code = COALESCE($3, code),
               name_de = $4,
               name_ru = $5,
               name_en = $6,
               name_es = $7,
               min_price_eur = $8,
               max_price_eur = $9,
               duration_hours = $10,
               sort_order = $11,
               is_active = $12,
               updated_at = now()
           WHERE id = $1
             AND deleted_at IS NULL"#,
    )
    .bind(work_type_id)
    .bind(primary_specialization_id)
    .bind(&work_type.code)
    .bind(&work_type.name_de)
    .bind(&work_type.name_ru)
    .bind(&work_type.name_en)
    .bind(&work_type.name_es)
    .bind(work_type.min_price_eur)
    .bind(work_type.max_price_eur)
    .bind(work_type.duration_hours)
    .bind(work_type.sort_order)
    .bind(work_type.is_active)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => {
            return err(StatusCode::NOT_FOUND, "Specialization work type not found");
        }
        Err(e) if is_unique_violation(&e) => {
            return err(
                StatusCode::CONFLICT,
                "Specialization work type code already exists",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to update specialization work type");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specialization work type",
            );
        }
    }

    if let Err(response) = sync_specialization_work_type_descriptions_tx(
        &mut tx,
        work_type_id,
        &work_type.descriptions,
    )
    .await
    {
        return response;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to commit specialization work type update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update specialization work type",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider_specialization_work_type",
        "medical_specialization_work_type",
        Some(work_type_id),
        Some(json!({
            "source_specialization_id": specialization_id,
            "specialization_ids": specialization_ids,
            "description_count": work_type.descriptions.len(),
        })),
    )
    .await;

    match load_specialization_work_types_json(
        &state,
        primary_specialization_id,
        true,
        Some(work_type_id),
    )
    .await
    {
        Ok(mut items) => match items.pop() {
            Some(item) => Json(item).into_response(),
            None => err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load updated specialization work type",
            ),
        },
        Err(response) => response,
    }
}

pub(super) async fn activate_specialization_work_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((specialization_id, work_type_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    toggle_specialization_work_type_active(state, auth, specialization_id, work_type_id, true).await
}

pub(super) async fn deactivate_specialization_work_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((specialization_id, work_type_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    toggle_specialization_work_type_active(state, auth, specialization_id, work_type_id, false)
        .await
}

pub(super) async fn toggle_specialization_work_type_active(
    state: AppState,
    auth: AuthUser,
    specialization_id: Uuid,
    work_type_id: Uuid,
    is_active: bool,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    match sqlx::query(
        r#"UPDATE medical_specialization_work_types wt
           SET is_active = $3,
               updated_at = now()
           WHERE wt.id = $1
             AND wt.deleted_at IS NULL
             AND EXISTS (
                 SELECT 1
                 FROM medical_specialization_work_type_assignments assignment
                 WHERE assignment.work_type_id = wt.id
                   AND assignment.specialization_id = $2
             )"#,
    )
    .bind(work_type_id)
    .bind(specialization_id)
    .bind(is_active)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Specialization work type not found"),
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to toggle specialization work type");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specialization work type",
            );
        }
    }

    let action = if is_active {
        "activate_provider_specialization_work_type"
    } else {
        "deactivate_provider_specialization_work_type"
    };
    let _ = audit(
        &state,
        auth.user_id,
        action,
        "medical_specialization_work_type",
        Some(work_type_id),
        Some(json!({
            "specialization_id": specialization_id,
            "work_type_id": work_type_id,
            "is_active": is_active,
        })),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn delete_specialization_work_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((specialization_id, work_type_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to begin specialization work type delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete specialization work type",
            );
        }
    };
    match sqlx::query(
        r#"UPDATE medical_specialization_work_types wt
           SET is_active = FALSE,
               deleted_at = now(),
               updated_at = now()
           WHERE wt.id = $1
             AND wt.deleted_at IS NULL
             AND EXISTS (
                 SELECT 1
                 FROM medical_specialization_work_type_assignments assignment
                 WHERE assignment.work_type_id = wt.id
                   AND assignment.specialization_id = $2
             )"#,
    )
    .bind(work_type_id)
    .bind(specialization_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => {
            return err(StatusCode::NOT_FOUND, "Specialization work type not found");
        }
        Err(e) => {
            tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to delete specialization work type");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete specialization work type",
            );
        }
    }
    if let Err(e) = sqlx::query(
        r#"UPDATE medical_specialization_work_type_descriptions
           SET is_active = FALSE,
               deleted_at = now(),
               updated_at = now()
           WHERE work_type_id = $1
             AND deleted_at IS NULL"#,
    )
    .bind(work_type_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to delete specialization work type descriptions");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete specialization work type",
        );
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, specialization_id = %specialization_id, work_type_id = %work_type_id, "Failed to commit specialization work type delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete specialization work type",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "delete_provider_specialization_work_type",
        "medical_specialization_work_type",
        Some(work_type_id),
        Some(json!({ "specialization_id": specialization_id })),
    )
    .await;

    Json(json!({ "ok": true, "id": work_type_id })).into_response()
}

pub(super) async fn load_specialization_work_types_json(
    state: &AppState,
    specialization_id: Uuid,
    include_inactive: bool,
    work_type_id: Option<Uuid>,
) -> Result<Vec<Value>, axum::response::Response> {
    let specialization_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM medical_specializations
               WHERE id = $1 AND deleted_at IS NULL
           )"#,
    )
    .bind(specialization_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to validate specialization");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load specialization work types",
        )
    })?;
    if !specialization_exists {
        return Err(err(StatusCode::NOT_FOUND, "Specialization not found"));
    }

    let rows = sqlx::query(
        r#"SELECT
               wt.id,
               wt.specialization_id,
               wt.code,
               wt.name_de,
               wt.name_ru,
               wt.name_en,
               wt.name_es,
               wt.min_price_eur,
               wt.max_price_eur,
               wt.duration_hours,
               wt.sort_order,
               wt.is_active,
               wt.created_at,
               wt.updated_at,
               ARRAY(
                   SELECT all_assignments.specialization_id
                   FROM medical_specialization_work_type_assignments all_assignments
                   WHERE all_assignments.work_type_id = wt.id
                   ORDER BY all_assignments.specialization_id
               ) AS specialization_ids
           FROM medical_specialization_work_types wt
           JOIN medical_specialization_work_type_assignments assignment
             ON assignment.work_type_id = wt.id
            AND assignment.specialization_id = $1
           WHERE wt.deleted_at IS NULL
             AND ($2 OR wt.is_active = TRUE)
             AND ($3::uuid IS NULL OR wt.id = $3)
           ORDER BY wt.is_active DESC, wt.sort_order, wt.name_de, wt.id"#,
    )
    .bind(specialization_id)
    .bind(include_inactive)
    .bind(work_type_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to load specialization work types");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load specialization work types",
        )
    })?;

    let work_type_ids = rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect::<Vec<_>>();
    let description_rows = if work_type_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query(
            r#"SELECT
                   id,
                   work_type_id,
                   language_code,
                   body,
                   sort_order,
                   is_active,
                   created_at,
                   updated_at
               FROM medical_specialization_work_type_descriptions
               WHERE work_type_id = ANY($1)
                 AND deleted_at IS NULL
                 AND ($2 OR is_active = TRUE)
               ORDER BY work_type_id, is_active DESC, sort_order, language_code, id"#,
        )
        .bind(&work_type_ids)
        .bind(include_inactive)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to load specialization work type descriptions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load specialization work types",
            )
        })?
    };

    let mut descriptions_by_work_type: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for row in description_rows {
        let Ok(description_id) = row.try_get::<Uuid, _>("id") else {
            continue;
        };
        let Ok(parent_work_type_id) = row.try_get::<Uuid, _>("work_type_id") else {
            continue;
        };
        descriptions_by_work_type
            .entry(parent_work_type_id)
            .or_default()
            .push(json!({
                "id": description_id,
                "work_type_id": parent_work_type_id,
                "language_code": row.try_get::<String, _>("language_code").unwrap_or_default(),
                "body": row.try_get::<String, _>("body").unwrap_or_default(),
                "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                "created_at": row
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default(),
                "updated_at": row
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default(),
            }));
    }

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let id = row.try_get::<Uuid, _>("id").ok()?;
            Some(json!({
                "id": id,
                "specialization_id": row
                    .try_get::<Uuid, _>("specialization_id")
                    .unwrap_or(specialization_id),
                "specialization_ids": row
                    .try_get::<Vec<Uuid>, _>("specialization_ids")
                    .unwrap_or_else(|_| vec![specialization_id]),
                "code": row.try_get::<String, _>("code").unwrap_or_default(),
                "name_de": row.try_get::<String, _>("name_de").unwrap_or_default(),
                "name_ru": row.try_get::<String, _>("name_ru").unwrap_or_default(),
                "name_en": row.try_get::<Option<String>, _>("name_en").unwrap_or_default(),
                "name_es": row.try_get::<Option<String>, _>("name_es").unwrap_or_default(),
                "min_price_eur": row
                    .try_get::<Decimal, _>("min_price_eur")
                    .map(normalized_money_string)
                    .unwrap_or_else(|_| "0.00".to_string()),
                "max_price_eur": row
                    .try_get::<Decimal, _>("max_price_eur")
                    .map(normalized_money_string)
                    .unwrap_or_else(|_| "0.00".to_string()),
                "duration_hours": row.try_get::<i32, _>("duration_hours").unwrap_or(1),
                "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                "created_at": row
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default(),
                "updated_at": row
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default(),
                "descriptions": descriptions_by_work_type.remove(&id).unwrap_or_default(),
            }))
        })
        .collect())
}

pub(super) async fn ensure_specialization_exists_tx(
    tx: &mut Transaction<'_, Postgres>,
    specialization_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM medical_specializations
               WHERE id = $1 AND deleted_at IS NULL
           )"#,
    )
    .bind(specialization_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, specialization_id = %specialization_id, "Failed to validate specialization");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate specialization",
        )
    })?;
    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Specialization not found"));
    }
    Ok(())
}

pub(super) async fn sync_specialization_work_type_assignments_tx(
    tx: &mut Transaction<'_, Postgres>,
    work_type_id: Uuid,
    specialization_ids: &[Uuid],
) -> Result<(), axum::response::Response> {
    if specialization_ids.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Work type must belong to at least one specialization",
        ));
    }

    let existing_count = sqlx::query_scalar::<_, i64>(
        r#"SELECT COUNT(*)
           FROM medical_specializations
           WHERE id = ANY($1)
             AND deleted_at IS NULL"#,
    )
    .bind(specialization_ids)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, work_type_id = %work_type_id, "Failed to validate specialization work type assignments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update specialization work type assignments",
        )
    })?;
    if existing_count != i64::try_from(specialization_ids.len()).unwrap_or(i64::MAX) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "One or more specializations are unavailable",
        ));
    }

    sqlx::query(
        r#"DELETE FROM medical_specialization_work_type_assignments
           WHERE work_type_id = $1
             AND NOT (specialization_id = ANY($2))"#,
    )
    .bind(work_type_id)
    .bind(specialization_ids)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, work_type_id = %work_type_id, "Failed to remove specialization work type assignments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update specialization work type assignments",
        )
    })?;

    sqlx::query(
        r#"INSERT INTO medical_specialization_work_type_assignments (
                work_type_id,
                specialization_id
           )
           SELECT $1, assignment.specialization_id
           FROM UNNEST($2::uuid[]) AS assignment(specialization_id)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(work_type_id)
    .bind(specialization_ids)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, work_type_id = %work_type_id, "Failed to create specialization work type assignments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update specialization work type assignments",
        )
    })?;

    Ok(())
}

pub(super) async fn sync_specialization_work_type_descriptions_tx(
    tx: &mut Transaction<'_, Postgres>,
    work_type_id: Uuid,
    descriptions: &[SpecializationWorkTypeDescriptionPayload],
) -> Result<(), axum::response::Response> {
    let mut update_positions: HashMap<Uuid, usize> = HashMap::new();
    let mut update_entries: Vec<(Uuid, &SpecializationWorkTypeDescriptionPayload)> = Vec::new();
    let mut insert_entries: Vec<&SpecializationWorkTypeDescriptionPayload> = Vec::new();

    for description in descriptions {
        if let Some(description_id) = description.id {
            if let Some(&pos) = update_positions.get(&description_id) {
                update_entries[pos].1 = description;
            } else {
                update_positions.insert(description_id, update_entries.len());
                update_entries.push((description_id, description));
            }
        } else {
            insert_entries.push(description);
        }
    }

    let mut retained_ids = Vec::with_capacity(update_entries.len() + insert_entries.len());

    if !update_entries.is_empty() {
        let mut ids: Vec<Uuid> = Vec::with_capacity(update_entries.len());
        let mut language_codes: Vec<String> = Vec::with_capacity(update_entries.len());
        let mut bodies: Vec<String> = Vec::with_capacity(update_entries.len());
        let mut sort_orders: Vec<i32> = Vec::with_capacity(update_entries.len());
        let mut is_actives: Vec<bool> = Vec::with_capacity(update_entries.len());

        for (description_id, description) in &update_entries {
            ids.push(*description_id);
            language_codes.push(description.language_code.clone());
            bodies.push(description.body.clone());
            sort_orders.push(description.sort_order);
            is_actives.push(description.is_active);
        }

        let updated_ids = sqlx::query_scalar::<_, Uuid>(
            r#"UPDATE medical_specialization_work_type_descriptions AS d
               SET language_code = u.language_code,
                   body = u.body,
                   sort_order = u.sort_order,
                   is_active = u.is_active,
                   updated_at = now()
               FROM UNNEST($2::uuid[], $3::text[], $4::text[], $5::int4[], $6::bool[])
                    AS u(id, language_code, body, sort_order, is_active)
               WHERE d.id = u.id
                 AND d.work_type_id = $1
                 AND d.deleted_at IS NULL
               RETURNING d.id"#,
        )
        .bind(work_type_id)
        .bind(&ids)
        .bind(&language_codes)
        .bind(&bodies)
        .bind(&sort_orders)
        .bind(&is_actives)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, work_type_id = %work_type_id, "Failed to update specialization work type descriptions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specialization work type descriptions",
            )
        })?;

        if updated_ids.len() != ids.len() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Work type description does not belong to this work type",
            ));
        }
        retained_ids.extend(updated_ids);
    }

    if !insert_entries.is_empty() {
        let mut language_codes: Vec<String> = Vec::with_capacity(insert_entries.len());
        let mut bodies: Vec<String> = Vec::with_capacity(insert_entries.len());
        let mut sort_orders: Vec<i32> = Vec::with_capacity(insert_entries.len());
        let mut is_actives: Vec<bool> = Vec::with_capacity(insert_entries.len());

        for description in &insert_entries {
            language_codes.push(description.language_code.clone());
            bodies.push(description.body.clone());
            sort_orders.push(description.sort_order);
            is_actives.push(description.is_active);
        }

        let inserted_ids = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO medical_specialization_work_type_descriptions (
                   work_type_id,
                   language_code,
                   body,
                   sort_order,
                   is_active
               )
               SELECT $1, u.language_code, u.body, u.sort_order, u.is_active
               FROM UNNEST($2::text[], $3::text[], $4::int4[], $5::bool[])
                    AS u(language_code, body, sort_order, is_active)
               RETURNING id"#,
        )
        .bind(work_type_id)
        .bind(&language_codes)
        .bind(&bodies)
        .bind(&sort_orders)
        .bind(&is_actives)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, work_type_id = %work_type_id, "Failed to create specialization work type descriptions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specialization work type descriptions",
            )
        })?;
        retained_ids.extend(inserted_ids);
    }

    sqlx::query(
        r#"UPDATE medical_specialization_work_type_descriptions
           SET is_active = FALSE,
               deleted_at = now(),
               updated_at = now()
           WHERE work_type_id = $1
             AND deleted_at IS NULL
             AND NOT (id = ANY($2::uuid[]))"#,
    )
    .bind(work_type_id)
    .bind(&retained_ids)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, work_type_id = %work_type_id, "Failed to remove stale specialization work type descriptions");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update specialization work type descriptions",
        )
    })?;

    Ok(())
}

pub(super) fn normalized_money_string(value: Decimal) -> String {
    money::cents_string(value)
}
