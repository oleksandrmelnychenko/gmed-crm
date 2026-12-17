//! The document categories the office maintains under «Специализации».
//!
//! A category decides who may open a document, so an added one always belongs
//! to a shipped group and takes the medical mark and the access from it. The
//! medical specialties are not edited here: they follow the specialization
//! directory.

use super::*;

const MAX_NAME_CHARS: usize = 120;

#[derive(Deserialize)]
pub(super) struct CreateCategoryRequest {
    parent_key: String,
    name_de: String,
    name_ru: String,
}

#[derive(Deserialize)]
pub(super) struct UpdateCategoryRequest {
    name_de: String,
    name_ru: String,
    selectable: bool,
}

fn category_name(value: &str) -> Result<String, axum::response::Response> {
    let name = value.trim();
    if name.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Category name is required",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Category name is too long",
        ));
    }
    Ok(name.to_string())
}

fn directory_failed(error: impl std::fmt::Display) -> axum::response::Response {
    tracing::error!(%error, "document category directory");
    err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to process document categories",
    )
}

/// What a category added by the office gives its documents: its key says
/// nothing, so the type comes from the group and the access from the row.
pub(super) struct OfficeCategory {
    pub(super) group: Option<String>,
    pub(super) access: Option<String>,
}

pub(super) async fn office_category(
    state: &AppState,
    category: Option<&str>,
) -> Result<Option<OfficeCategory>, axum::response::Response> {
    let Some(category) = category else {
        return Ok(None);
    };
    sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT parent_id, access_category FROM ref_document_categories WHERE id = $1 AND origin = 'custom'",
    )
    .bind(category.trim())
    .fetch_optional(&state.db)
    .await
    .map(|row| row.map(|(group, access)| OfficeCategory { group, access }))
    .map_err(directory_failed)
}

pub(super) async fn list_category_directory(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ProvidersRegistry) {
        return resp;
    }
    let items = sqlx::query_scalar::<_, Value>(
        r#"SELECT jsonb_build_object(
                  'key', category.id,
                  'parent_key', CASE WHEN category.level = 'category' THEN NULL
                                     WHEN parent.specialization_id IS NOT NULL THEN 'medical'
                                     ELSE category.parent_id END,
                  'name_de', category.name_de,
                  'name_ru', COALESCE(category.name_ru, category.name_de),
                  'selectable', category.selectable,
                  'custom', category.origin = 'custom',
                  'document_count', (SELECT COUNT(*) FROM documents document
                                      WHERE document.category = category.id)
              )
             FROM ref_document_categories category
             LEFT JOIN ref_document_categories parent ON parent.id = category.parent_id
            WHERE category.level <> 'subcategory'
              AND category.origin <> 'legacy'
            ORDER BY category.sort_order, category.name_de"#,
    )
    .fetch_all(&state.db)
    .await;
    match items {
        Ok(items) => Json(items).into_response(),
        Err(error) => directory_failed(error),
    }
}

/// Serializes directory edits, so that two people cannot add the same name.
async fn begin_directory_edit(
    state: &AppState,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, axum::response::Response> {
    let mut tx = state.db.begin().await.map_err(directory_failed)?;
    sqlx::query("LOCK TABLE ref_document_categories IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .map_err(directory_failed)?;
    Ok(tx)
}

async fn ensure_name_is_free(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    key: Option<&str>,
    name_de: &str,
    name_ru: &str,
) -> Result<(), axum::response::Response> {
    let taken = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM ref_document_categories
                WHERE level <> 'subcategory' AND origin <> 'legacy'
                  AND id IS DISTINCT FROM $1
                  AND (lower(name_de) = lower($2) OR lower(name_ru) = lower($3))
           )"#,
    )
    .bind(key)
    .bind(name_de)
    .bind(name_ru)
    .fetch_one(&mut **tx)
    .await
    .map_err(directory_failed)?;
    if taken {
        return Err(err(StatusCode::CONFLICT, "Category already exists"));
    }
    Ok(())
}

async fn finish_directory_edit(
    mut tx: sqlx::Transaction<'static, sqlx::Postgres>,
    action: &'static str,
    auth: &AuthUser,
    before: Value,
    after: Value,
) -> Result<(), axum::response::Response> {
    let event = audit::domain_diff_event(
        action,
        Some(auth.user_id),
        "document_category",
        None,
        before,
        after,
    );
    audit::write_in_transaction(&mut tx, &event)
        .await
        .map_err(directory_failed)?;
    tx.commit().await.map_err(directory_failed)
}

async fn create_category(
    state: &AppState,
    auth: &AuthUser,
    body: CreateCategoryRequest,
) -> Result<String, axum::response::Response> {
    auth.require_capability(Capability::ProvidersRegistry)?;
    let name_de = category_name(&body.name_de)?;
    let name_ru = category_name(&body.name_ru)?;
    let mut tx = begin_directory_edit(state).await?;
    ensure_name_is_free(&mut tx, None, &name_de, &name_ru).await?;
    let key = format!("category_{}", Uuid::new_v4().simple());
    let created = sqlx::query_scalar::<_, Value>(
        r#"INSERT INTO ref_document_categories (
               id, parent_id, level, name_de, name_en, name_ru, is_medical,
               access_category, portal_group, patient_visible, short_code,
               sort_order, selectable, origin
           )
           SELECT $1, parent.id, 'type', $3, $3, $4, parent.is_medical,
                  parent.access_category, parent.portal_group, parent.patient_visible,
                  parent.short_code,
                  (SELECT COALESCE(MAX(sibling.sort_order), parent.sort_order) + 1
                     FROM ref_document_categories sibling
                    WHERE sibling.parent_id = parent.id AND sibling.level = 'type'),
                  true, 'custom'
             FROM ref_document_categories parent
            WHERE parent.id = $2 AND parent.level = 'category'
        RETURNING jsonb_build_object('key', id, 'parent_key', parent_id,
                      'name_de', name_de, 'name_ru', name_ru, 'selectable', selectable)"#,
    )
    .bind(&key)
    .bind(body.parent_key.trim())
    .bind(&name_de)
    .bind(&name_ru)
    .fetch_optional(&mut *tx)
    .await
    .map_err(directory_failed)?
    .ok_or_else(|| err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown category group"))?;
    finish_directory_edit(tx, "create_document_category", auth, json!({}), created).await?;
    Ok(key)
}

pub(super) async fn create_directory_category(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateCategoryRequest>,
) -> axum::response::Response {
    match create_category(&state, &auth, body).await {
        Ok(key) => (StatusCode::CREATED, Json(json!({ "key": key }))).into_response(),
        Err(resp) => resp,
    }
}

struct DirectoryRow {
    level: String,
    origin: String,
    snapshot: Value,
}

async fn directory_row(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    key: &str,
) -> Result<DirectoryRow, axum::response::Response> {
    sqlx::query_as::<_, (String, String, Value)>(
        r#"SELECT level, origin,
                  jsonb_build_object('key', id, 'parent_key', parent_id, 'name_de', name_de,
                      'name_ru', name_ru, 'selectable', selectable)
             FROM ref_document_categories
            WHERE id = $1 AND level <> 'subcategory' AND origin <> 'legacy'"#,
    )
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(directory_failed)?
    .map(|(level, origin, snapshot)| DirectoryRow {
        level,
        origin,
        snapshot,
    })
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Category not found"))
}

async fn update_category(
    state: &AppState,
    auth: &AuthUser,
    key: &str,
    body: UpdateCategoryRequest,
) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::ProvidersRegistry)?;
    let name_de = category_name(&body.name_de)?;
    let name_ru = category_name(&body.name_ru)?;
    let mut tx = begin_directory_edit(state).await?;
    let row = directory_row(&mut tx, key).await?;
    if row.level == "category" && !body.selectable {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A category group cannot be switched off",
        ));
    }
    ensure_name_is_free(&mut tx, Some(key), &name_de, &name_ru).await?;
    let updated = sqlx::query_scalar::<_, Value>(
        r#"UPDATE ref_document_categories
              SET name_de = $2, name_ru = $3, selectable = $4,
                  name_en = CASE WHEN origin = 'custom' THEN $2 ELSE name_en END
            WHERE id = $1
        RETURNING jsonb_build_object('key', id, 'parent_key', parent_id, 'name_de', name_de,
                      'name_ru', name_ru, 'selectable', selectable)"#,
    )
    .bind(key)
    .bind(&name_de)
    .bind(&name_ru)
    .bind(body.selectable)
    .fetch_one(&mut *tx)
    .await
    .map_err(directory_failed)?;
    finish_directory_edit(tx, "update_document_category", auth, row.snapshot, updated).await
}

pub(super) async fn update_directory_category(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(key): Path<String>,
    Json(body): Json<UpdateCategoryRequest>,
) -> axum::response::Response {
    match update_category(&state, &auth, &key, body).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(resp) => resp,
    }
}

async fn delete_category(
    state: &AppState,
    auth: &AuthUser,
    key: &str,
) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::ProvidersRegistry)?;
    let mut tx = begin_directory_edit(state).await?;
    let row = directory_row(&mut tx, key).await?;
    if row.origin != "custom" {
        return Err(err(
            StatusCode::CONFLICT,
            "A shipped category cannot be deleted",
        ));
    }
    let in_use =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM documents WHERE category = $1)")
            .bind(key)
            .fetch_one(&mut *tx)
            .await
            .map_err(directory_failed)?;
    if in_use {
        return Err(err(StatusCode::CONFLICT, "Category is used by documents"));
    }
    sqlx::query("DELETE FROM ref_document_categories WHERE id = $1")
        .bind(key)
        .execute(&mut *tx)
        .await
        .map_err(directory_failed)?;
    finish_directory_edit(
        tx,
        "delete_document_category",
        auth,
        row.snapshot,
        json!({}),
    )
    .await
}

pub(super) async fn delete_directory_category(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(key): Path<String>,
) -> axum::response::Response {
    match delete_category(&state, &auth, &key).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(resp) => resp,
    }
}
