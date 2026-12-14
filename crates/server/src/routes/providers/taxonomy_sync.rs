use super::*;

pub(super) async fn load_provider_specializations_json(
    state: &AppState,
    provider_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT ms.id, ms.code, ms.name_en, ms.name_de, ms.name_ru, ms.is_active, ms.sort_order, ps.is_primary
           FROM provider_specializations ps
           JOIN medical_specializations ms ON ms.id = ps.specialization_id
           WHERE ps.provider_id = $1
           ORDER BY ps.is_primary DESC, ms.sort_order, COALESCE(ms.name_de, ms.name_en), ms.name_en"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider specializations");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider specializations",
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
                "is_primary": row.try_get::<bool, _>("is_primary").unwrap_or(false),
            })
        })
        .collect())
}

pub(super) async fn load_provider_insurances_json(
    state: &AppState,
    provider_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT ip.id, ip.name, ip.is_active
           FROM provider_insurances pi
           JOIN insurance_providers ip ON ip.id = pi.insurance_provider_id
           WHERE pi.provider_id = $1
           ORDER BY ip.name"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider insurance providers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider insurance providers",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
            })
        })
        .collect())
}

pub(super) async fn load_provider_taxonomy_nodes_json(
    state: &AppState,
    include_inactive: bool,
    provider_type: Option<&str>,
) -> Result<serde_json::Value, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, parent_id, code, level, provider_kind, name_de, name_ru, description,
                  filter_keys, is_active, sort_order, created_at, updated_at,
                  NOT EXISTS (
                    SELECT 1
                    FROM provider_taxonomy_nodes child
                    WHERE child.parent_id = provider_taxonomy_nodes.id
                      AND ($1::bool = true OR child.is_active = true)
                  ) AS is_leaf
           FROM provider_taxonomy_nodes
           WHERE ($1::bool = true OR is_active = true)
             AND ($2::text IS NULL OR provider_kind = $2)
           ORDER BY sort_order, name_de, code"#,
    )
    .bind(include_inactive)
    .bind(provider_type)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to load provider taxonomy");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider taxonomy",
        )
    })?;

    let nodes = rows
        .iter()
        .map(|row| taxonomy_node_json(row, None))
        .collect::<Vec<_>>();
    let leaves = rows
        .iter()
        .filter(|row| row.try_get::<String, _>("level").unwrap_or_default() == "type")
        .map(|row| taxonomy_node_json(row, None))
        .collect::<Vec<_>>();

    Ok(json!({
        "nodes": nodes,
        "leaves": leaves,
    }))
}

pub(super) async fn load_provider_taxonomy_json(
    state: &AppState,
    provider_id: Uuid,
) -> Result<serde_json::Value, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT ptn.id, ptn.parent_id, ptn.code, ptn.level, ptn.provider_kind,
                  ptn.name_de, ptn.name_ru, ptn.description, ptn.filter_keys,
                  ptn.is_active, ptn.sort_order, ptn.created_at, ptn.updated_at,
                  pta.is_primary,
                  NOT EXISTS (
                    SELECT 1
                    FROM provider_taxonomy_nodes child
                    WHERE child.parent_id = ptn.id
                      AND child.is_active = true
                  ) AS is_leaf
           FROM provider_taxonomy_assignments pta
           JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
           WHERE pta.provider_id = $1
           ORDER BY pta.is_primary DESC, ptn.sort_order, ptn.name_de"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider taxonomy");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider taxonomy",
        )
    })?;

    let nodes = rows
        .iter()
        .map(|row| taxonomy_node_json(row, row.try_get::<bool, _>("is_primary").ok()))
        .collect::<Vec<_>>();
    let primary_id = rows
        .iter()
        .find(|row| row.try_get::<bool, _>("is_primary").unwrap_or(false))
        .or_else(|| rows.first())
        .and_then(|row| row.try_get::<Uuid, _>("id").ok());
    let primary_id_text = primary_id.map(|id| id.to_string());
    let primary_node = primary_id_text.as_deref().and_then(|id| {
        nodes
            .iter()
            .find(|node| node.get("id").and_then(Value::as_str) == Some(id))
            .cloned()
    });
    let taxonomy_path = match primary_id {
        Some(id) => load_taxonomy_path_json(state, id).await?,
        None => Vec::new(),
    };
    let taxonomy_node_ids = rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect::<Vec<_>>();

    let taxonomy_filter_ids = sqlx::query_scalar::<_, Uuid>(
        r#"WITH RECURSIVE assigned AS (
                SELECT taxonomy_node_id AS id
                FROM provider_taxonomy_assignments
                WHERE provider_id = $1
            ),
            chain AS (
                SELECT node.id, node.parent_id
                FROM provider_taxonomy_nodes node
                JOIN assigned a ON a.id = node.id
                UNION
                SELECT parent.id, parent.parent_id
                FROM provider_taxonomy_nodes parent
                JOIN chain c ON c.parent_id = parent.id
            )
            SELECT DISTINCT id FROM chain"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider taxonomy filter ids");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider taxonomy",
        )
    })?;

    Ok(json!({
        "taxonomy_node_id": primary_id,
        "taxonomy_node": primary_node,
        "taxonomy_path": taxonomy_path,
        "taxonomy_node_ids": taxonomy_node_ids,
        "taxonomy_filter_ids": taxonomy_filter_ids,
        "taxonomy_nodes": nodes,
    }))
}

pub(super) async fn load_taxonomy_path_json(
    state: &AppState,
    taxonomy_node_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"WITH RECURSIVE ancestors AS (
                SELECT id, parent_id, code, level, provider_kind, name_de, name_ru, description,
                       filter_keys, is_active, sort_order, created_at, updated_at, 0 AS depth
                FROM provider_taxonomy_nodes
                WHERE id = $1

                UNION ALL

                SELECT parent.id, parent.parent_id, parent.code, parent.level, parent.provider_kind,
                       parent.name_de, parent.name_ru, parent.description, parent.filter_keys,
                       parent.is_active, parent.sort_order, parent.created_at, parent.updated_at,
                       child.depth + 1
                FROM provider_taxonomy_nodes parent
                JOIN ancestors child ON child.parent_id = parent.id
            )
            SELECT id, parent_id, code, level, provider_kind, name_de, name_ru, description,
                   filter_keys, is_active, sort_order, created_at, updated_at,
                   NOT EXISTS (
                    SELECT 1
                    FROM provider_taxonomy_nodes child
                    WHERE child.parent_id = ancestors.id
                      AND child.is_active = true
                   ) AS is_leaf
            FROM ancestors
            ORDER BY depth DESC"#,
    )
    .bind(taxonomy_node_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, taxonomy_node_id = %taxonomy_node_id, "Failed to load taxonomy path");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider taxonomy",
        )
    })?;

    Ok(rows
        .iter()
        .map(|row| taxonomy_node_json(row, None))
        .collect())
}

pub(super) fn taxonomy_node_json(row: &PgRow, is_primary: Option<bool>) -> serde_json::Value {
    let name_de = row.try_get::<String, _>("name_de").unwrap_or_default();
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "parent_id": row.try_get::<Option<Uuid>, _>("parent_id").unwrap_or_default(),
        "code": row.try_get::<String, _>("code").unwrap_or_default(),
        "level": row.try_get::<String, _>("level").unwrap_or_default(),
        "provider_kind": row.try_get::<String, _>("provider_kind").unwrap_or_default(),
        "name_en": name_de.clone(),
        "name_de": name_de,
        "name_ru": row.try_get::<Option<String>, _>("name_ru").unwrap_or_default(),
        "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
        "filter_keys": row.try_get::<Vec<String>, _>("filter_keys").unwrap_or_default(),
        "is_leaf": row.try_get::<bool, _>("is_leaf").unwrap_or(false),
        "is_assignable": row.try_get::<String, _>("level").unwrap_or_default() == "type",
        "is_primary": is_primary,
        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
        "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
    })
}

pub(super) async fn load_doctor_specializations_json(
    state: &AppState,
    doctor_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT ms.id, ms.code, ms.name_en, ms.name_de, ms.name_ru, ms.is_active, ms.sort_order, ds.is_primary
           FROM provider_doctor_specializations ds
           JOIN medical_specializations ms ON ms.id = ds.specialization_id
           WHERE ds.doctor_id = $1
           ORDER BY ds.is_primary DESC, ms.sort_order, COALESCE(ms.name_de, ms.name_en), ms.name_en"#,
    )
    .bind(doctor_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, doctor_id = %doctor_id, "Failed to load doctor specializations");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load doctor specializations",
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
                "is_primary": row.try_get::<bool, _>("is_primary").unwrap_or(false),
            })
        })
        .collect())
}

pub(super) async fn load_doctor_insurances_json(
    state: &AppState,
    doctor_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT ip.id, ip.name, ip.is_active
           FROM provider_doctor_insurances di
           JOIN insurance_providers ip ON ip.id = di.insurance_provider_id
           WHERE di.doctor_id = $1
           ORDER BY ip.name"#,
    )
    .bind(doctor_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, doctor_id = %doctor_id, "Failed to load doctor insurance providers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load doctor insurance providers",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
            })
        })
        .collect())
}

pub(super) async fn sync_provider_specializations_tx(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: Uuid,
    provider_type: &str,
    values: &[String],
) -> Result<(), axum::response::Response> {
    if provider_type == "non_medical" && !values.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Specializations are only allowed for medical providers",
        ));
    }

    let specialization_ids = upsert_specialization_ids_tx(tx, values).await?;
    sqlx::query("DELETE FROM provider_specializations WHERE provider_id = $1")
        .bind(provider_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to replace provider specializations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider specializations",
            )
        })?;
    if !specialization_ids.is_empty() {
        sqlx::query(
            r#"INSERT INTO provider_specializations (provider_id, specialization_id, is_primary)
               SELECT $1, u.specialization_id, (u.ord = 1)
               FROM UNNEST($2::uuid[]) WITH ORDINALITY AS u(specialization_id, ord)
               ON CONFLICT (provider_id, specialization_id)
               DO UPDATE SET is_primary = EXCLUDED.is_primary"#,
        )
        .bind(provider_id)
        .bind(&specialization_ids)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to insert provider specializations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider specializations",
            )
        })?;
    }
    Ok(())
}

pub(super) async fn sync_provider_insurances_tx(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: Uuid,
    provider_type: &str,
    values: &[String],
) -> Result<(), axum::response::Response> {
    if provider_type == "non_medical" && !values.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Insurance providers are only allowed for medical providers",
        ));
    }

    let insurance_provider_ids = upsert_insurance_provider_ids_tx(tx, values).await?;
    sqlx::query("DELETE FROM provider_insurances WHERE provider_id = $1")
        .bind(provider_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to replace provider insurance providers");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider insurance providers",
            )
        })?;
    if !insurance_provider_ids.is_empty() {
        sqlx::query(
            r#"INSERT INTO provider_insurances (provider_id, insurance_provider_id)
               SELECT $1, u.insurance_provider_id
               FROM UNNEST($2::uuid[]) AS u(insurance_provider_id)
               ON CONFLICT (provider_id, insurance_provider_id) DO NOTHING"#,
        )
        .bind(provider_id)
        .bind(&insurance_provider_ids)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to insert provider insurance providers");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider insurance providers",
            )
        })?;
    }
    Ok(())
}

pub(super) async fn validate_provider_taxonomy_nodes(
    state: &AppState,
    provider_type: &str,
    values: &[Uuid],
) -> Result<(), axum::response::Response> {
    if values.is_empty() {
        return Ok(());
    }

    let valid_count = sqlx::query_scalar::<_, i64>(
        r#"SELECT COUNT(*)::bigint
           FROM provider_taxonomy_nodes
           WHERE id = ANY($1)
             AND provider_kind = $2
             AND level = 'type'
             AND is_active = true"#,
    )
    .bind(values)
    .bind(provider_type)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to validate provider taxonomy");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate provider taxonomy",
        )
    })?;

    if valid_count == values.len() as i64 {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Provider taxonomy node must be an active leaf for provider type",
        ))
    }
}

pub(super) async fn validate_service_taxonomy_node(
    state: &AppState,
    provider_type: &str,
    taxonomy_node_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let Some(taxonomy_node_id) = taxonomy_node_id else {
        return Ok(());
    };

    let exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM provider_taxonomy_nodes
               WHERE id = $1
                 AND provider_kind = $2
                 AND level = 'type'
                 AND is_active = true
           )"#,
    )
    .bind(taxonomy_node_id)
    .bind(provider_type)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, taxonomy_node_id = %taxonomy_node_id, "Failed to validate service taxonomy");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate service taxonomy",
        )
    })?;

    if exists {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service taxonomy node must be an active leaf for provider type",
        ))
    }
}

pub(super) async fn sync_provider_taxonomy_tx(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: Uuid,
    taxonomy_node_ids: &[Uuid],
    primary_taxonomy_node_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    sqlx::query("DELETE FROM provider_taxonomy_assignments WHERE provider_id = $1")
        .bind(provider_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to replace provider taxonomy");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider taxonomy",
            )
        })?;

    let primary = primary_taxonomy_node_id.or_else(|| taxonomy_node_ids.first().copied());
    if !taxonomy_node_ids.is_empty() {
        sqlx::query(
            r#"INSERT INTO provider_taxonomy_assignments (
                    provider_id, taxonomy_node_id, is_primary
               )
               SELECT $1, u.taxonomy_node_id, ($3::uuid IS NOT NULL AND u.taxonomy_node_id = $3::uuid)
               FROM UNNEST($2::uuid[]) AS u(taxonomy_node_id)"#,
        )
        .bind(provider_id)
        .bind(taxonomy_node_ids)
        .bind(primary)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to insert provider taxonomy");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider taxonomy",
            )
        })?;
    }

    Ok(())
}

pub(super) async fn ensure_provider_taxonomy_for_type_tx(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: Uuid,
    provider_type: &str,
) -> Result<(), axum::response::Response> {
    let has_matching_taxonomy = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM provider_taxonomy_assignments pta
               JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
               WHERE pta.provider_id = $1
                 AND ptn.provider_kind = $2
                 AND ptn.level = 'type'
           )"#,
    )
    .bind(provider_id)
    .bind(provider_type)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to validate provider taxonomy");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update provider taxonomy",
        )
    })?;

    if has_matching_taxonomy {
        return Ok(());
    }

    let default_code = default_provider_taxonomy_code(provider_type);
    let Some(default_code) = default_code else {
        return Ok(());
    };
    let taxonomy_node_id = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM provider_taxonomy_nodes
           WHERE code = $1
             AND provider_kind = $2
             AND level = 'type'
             AND is_active = true"#,
    )
    .bind(default_code)
    .bind(provider_type)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_type = %provider_type, "Failed to load default provider taxonomy");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update provider taxonomy",
        )
    })?;

    sync_provider_taxonomy_tx(tx, provider_id, &[taxonomy_node_id], Some(taxonomy_node_id)).await
}

pub(super) fn default_provider_taxonomy_code(provider_type: &str) -> Option<&'static str> {
    match provider_type {
        "medical" => Some("medical_clinics_practices_specialized_centers"),
        "non_medical" => Some("nonmedical_other"),
        _ => None,
    }
}

pub(super) async fn clear_provider_doctor_specializations_tx(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"DELETE FROM provider_doctor_specializations
           WHERE doctor_id IN (
               SELECT d.id
               FROM provider_doctors d
               WHERE d.provider_id = $1
                 AND NOT EXISTS (
                     SELECT 1
                     FROM provider_doctor_links l
                     JOIN providers p ON p.id = l.provider_id
                     WHERE l.doctor_id = d.id
                       AND l.provider_id <> $1
                       AND p.provider_type = 'medical'
                 )
           )"#,
    )
    .bind(provider_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to clear provider doctor specializations");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update doctor specializations",
        )
    })?;
    Ok(())
}

pub(super) async fn clear_provider_doctor_insurances_tx(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"DELETE FROM provider_doctor_insurances
           WHERE doctor_id IN (
               SELECT d.id
               FROM provider_doctors d
               WHERE d.provider_id = $1
                 AND NOT EXISTS (
                     SELECT 1
                     FROM provider_doctor_links l
                     JOIN providers p ON p.id = l.provider_id
                     WHERE l.doctor_id = d.id
                       AND l.provider_id <> $1
                       AND p.provider_type = 'medical'
                 )
           )"#,
    )
    .bind(provider_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to clear provider doctor insurance providers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update doctor insurance providers",
        )
    })?;
    Ok(())
}

pub(super) async fn sync_doctor_specializations_tx(
    tx: &mut Transaction<'_, Postgres>,
    doctor_id: Uuid,
    provider_type: &str,
    values: &[String],
) -> Result<(), axum::response::Response> {
    if provider_type == "non_medical" && !values.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Doctor specializations are only allowed for medical providers",
        ));
    }

    let specialization_ids = upsert_specialization_ids_tx(tx, values).await?;
    sqlx::query("DELETE FROM provider_doctor_specializations WHERE doctor_id = $1")
        .bind(doctor_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, doctor_id = %doctor_id, "Failed to replace doctor specializations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update doctor specializations",
            )
        })?;
    if !specialization_ids.is_empty() {
        sqlx::query(
            r#"INSERT INTO provider_doctor_specializations (doctor_id, specialization_id, is_primary)
               SELECT $1, u.specialization_id, (u.ord = 1)
               FROM UNNEST($2::uuid[]) WITH ORDINALITY AS u(specialization_id, ord)
               ON CONFLICT (doctor_id, specialization_id)
               DO UPDATE SET is_primary = EXCLUDED.is_primary"#,
        )
        .bind(doctor_id)
        .bind(&specialization_ids)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, doctor_id = %doctor_id, "Failed to insert doctor specializations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update doctor specializations",
            )
        })?;
    }
    Ok(())
}

pub(super) async fn sync_doctor_insurances_tx(
    tx: &mut Transaction<'_, Postgres>,
    doctor_id: Uuid,
    provider_type: &str,
    values: &[String],
) -> Result<(), axum::response::Response> {
    if provider_type == "non_medical" && !values.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Doctor insurance providers are only allowed for medical providers",
        ));
    }

    let insurance_provider_ids = upsert_insurance_provider_ids_tx(tx, values).await?;
    sqlx::query("DELETE FROM provider_doctor_insurances WHERE doctor_id = $1")
        .bind(doctor_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, doctor_id = %doctor_id, "Failed to replace doctor insurance providers");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update doctor insurance providers",
            )
        })?;
    if !insurance_provider_ids.is_empty() {
        sqlx::query(
            r#"INSERT INTO provider_doctor_insurances (doctor_id, insurance_provider_id)
               SELECT $1, u.insurance_provider_id
               FROM UNNEST($2::uuid[]) AS u(insurance_provider_id)
               ON CONFLICT (doctor_id, insurance_provider_id) DO NOTHING"#,
        )
        .bind(doctor_id)
        .bind(&insurance_provider_ids)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, doctor_id = %doctor_id, "Failed to insert doctor insurance providers");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update doctor insurance providers",
            )
        })?;
    }
    Ok(())
}

pub(super) async fn upsert_specialization_ids_tx(
    tx: &mut Transaction<'_, Postgres>,
    values: &[String],
) -> Result<Vec<Uuid>, axum::response::Response> {
    let entries: Vec<(String, String)> = values
        .iter()
        .filter_map(|value| {
            let label = value.trim();
            if label.is_empty() {
                None
            } else {
                Some((specialization_code(label), label.to_string()))
            }
        })
        .collect();
    if entries.is_empty() {
        return Ok(Vec::new());
    }

    let lookup_codes: Vec<String> = entries.iter().map(|(code, _)| code.clone()).collect();
    let lookup_labels: Vec<String> = entries.iter().map(|(_, label)| label.clone()).collect();

    let matched_rows = sqlx::query(
        r#"SELECT u.ord::bigint AS ord, matched.id
           FROM UNNEST($1::text[], $2::text[]) WITH ORDINALITY AS u(code, label, ord)
           JOIN LATERAL (
               SELECT ms.id
               FROM medical_specializations ms
               WHERE ms.deleted_at IS NULL
                 AND (
                     ms.code = u.code
                     OR lower(ms.name_en) = lower(u.label)
                     OR lower(COALESCE(ms.name_de, '')) = lower(u.label)
                     OR lower(COALESCE(ms.name_ru, '')) = lower(u.label)
                 )
               ORDER BY ms.is_active DESC, ms.sort_order, ms.name_en
               LIMIT 1
           ) matched ON TRUE"#,
    )
    .bind(&lookup_codes)
    .bind(&lookup_labels)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to resolve specializations");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update specializations",
        )
    })?;

    let mut matched_by_index: HashMap<usize, Uuid> = HashMap::with_capacity(matched_rows.len());
    for row in matched_rows {
        let ord: i64 = row.try_get("ord").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode specialization",
            )
        })?;
        let id: Uuid = row.try_get("id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode specialization",
            )
        })?;
        if let Ok(idx) = usize::try_from(ord - 1) {
            matched_by_index.insert(idx, id);
        }
    }

    let mut insert_codes: Vec<String> = Vec::new();
    let mut insert_labels: Vec<String> = Vec::new();
    let mut seen_insert_codes: HashSet<String> = HashSet::new();
    let mut lower_to_insert_code: HashMap<String, String> = HashMap::new();
    let mut entry_insert_code: HashMap<usize, String> = HashMap::new();

    for (idx, (code, label)) in entries.iter().enumerate() {
        if matched_by_index.contains_key(&idx) {
            continue;
        }
        let lower_label = label.to_lowercase();
        if let Some(existing_code) = lower_to_insert_code.get(&lower_label) {
            entry_insert_code.insert(idx, existing_code.clone());
            continue;
        }
        if seen_insert_codes.insert(code.clone()) {
            insert_codes.push(code.clone());
            insert_labels.push(label.clone());
        }
        lower_to_insert_code.insert(lower_label, code.clone());
        entry_insert_code.insert(idx, code.clone());
    }

    let mut inserted_by_code: HashMap<String, Uuid> = HashMap::with_capacity(insert_codes.len());
    if !insert_codes.is_empty() {
        let upserted_rows = sqlx::query(
            r#"INSERT INTO medical_specializations (code, name_en, name_de, name_ru, sort_order)
               SELECT u.code, u.label, u.label, u.label, 900
               FROM UNNEST($1::text[], $2::text[]) AS u(code, label)
               ON CONFLICT (code) DO UPDATE
               SET name_en = EXCLUDED.name_en,
                   name_de = COALESCE(medical_specializations.name_de, EXCLUDED.name_de),
                   name_ru = COALESCE(medical_specializations.name_ru, EXCLUDED.name_ru),
                   is_active = TRUE,
                   deleted_at = NULL,
                   updated_at = now()
               RETURNING code, id"#,
        )
        .bind(&insert_codes)
        .bind(&insert_labels)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to upsert specializations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update specializations",
            )
        })?;

        for row in upserted_rows {
            let code: String = row.try_get("code").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode specialization",
                )
            })?;
            let id: Uuid = row.try_get("id").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode specialization",
                )
            })?;
            inserted_by_code.insert(code, id);
        }
    }

    let mut ids = Vec::with_capacity(entries.len());
    for idx in 0..entries.len() {
        let id = if let Some(&id) = matched_by_index.get(&idx) {
            id
        } else if let Some(id) = entry_insert_code
            .get(&idx)
            .and_then(|code| inserted_by_code.get(code).copied())
        {
            id
        } else {
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode specialization",
            ));
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

pub(super) async fn upsert_insurance_provider_ids_tx(
    tx: &mut Transaction<'_, Postgres>,
    values: &[String],
) -> Result<Vec<Uuid>, axum::response::Response> {
    let labels: Vec<String> = values
        .iter()
        .filter_map(|value| {
            let label = value.trim();
            (!label.is_empty()).then(|| label.to_string())
        })
        .collect();
    if labels.is_empty() {
        return Ok(Vec::new());
    }

    sqlx::query_scalar::<_, Uuid>(
        r#"WITH input AS (
               SELECT
                   u.name,
                   u.ord,
                   lower(regexp_replace(btrim(u.name), '[[:space:]]+', ' ', 'g')) AS norm
               FROM UNNEST($1::text[]) WITH ORDINALITY AS u(name, ord)
           ),
           first_seen AS (
               SELECT norm, MIN(ord) AS first_ord
               FROM input
               GROUP BY norm
           ),
           dedup AS (
               SELECT DISTINCT ON (i.norm)
                   i.name,
                   i.norm,
                   f.first_ord
               FROM input i
               JOIN first_seen f ON f.norm = i.norm
               ORDER BY i.norm, i.ord DESC
           ),
           upserted AS (
               INSERT INTO insurance_providers (name)
               SELECT name FROM dedup
               ON CONFLICT (normalized_name) DO UPDATE
               SET name = EXCLUDED.name,
                   is_active = TRUE,
                   updated_at = now()
               RETURNING id, normalized_name
           )
           SELECT u.id
           FROM dedup d
           JOIN upserted u ON u.normalized_name = d.norm
           ORDER BY d.first_ord"#,
    )
    .bind(&labels)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to upsert insurance providers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update insurance providers",
        )
    })
}

pub(super) fn specialization_code(label: &str) -> String {
    let mut code = String::new();
    let mut previous_was_separator = false;
    for ch in label.trim().to_lowercase().chars() {
        if ch.is_alphanumeric() {
            code.push(ch);
            previous_was_separator = false;
        } else if !previous_was_separator {
            code.push('_');
            previous_was_separator = true;
        }
    }
    let code = code.trim_matches('_').to_string();
    if code.is_empty() {
        format!("custom_{}", Uuid::new_v4().simple())
    } else {
        code
    }
}

pub(super) fn staff_role_code(label: &str) -> String {
    specialization_code(label)
}

pub(super) fn is_unique_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|db_error| db_error.code())
        .is_some_and(|code| code == "23505")
}
