//! The types of an examination the office maintains under «Специализации».

use super::*;

const MAX_NAME_CHARS: usize = 120;
const MAX_WORDS: usize = 30;

#[derive(Deserialize)]
pub(super) struct ExaminationTypeRequest {
    name_de: String,
    name_ru: String,
    #[serde(default)]
    words: Vec<String>,
    #[serde(default = "selectable_by_default")]
    selectable: bool,
}

fn selectable_by_default() -> bool {
    true
}

struct ExaminationTypeDraft {
    name_de: String,
    name_ru: String,
    words: Vec<String>,
    selectable: bool,
}

fn refused(message: &str) -> axum::response::Response {
    err(StatusCode::UNPROCESSABLE_ENTITY, message)
}

fn failed(error: impl std::fmt::Display) -> axum::response::Response {
    tracing::error!(%error, "examination types");
    err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to process examination types",
    )
}

fn checked(body: ExaminationTypeRequest) -> Result<ExaminationTypeDraft, axum::response::Response> {
    let name = |value: &str| {
        let name = value.trim().to_string();
        if name.is_empty() {
            Err(refused("Examination type name is required"))
        } else if name.chars().count() > MAX_NAME_CHARS {
            Err(refused("Examination type name is too long"))
        } else {
            Ok(name)
        }
    };
    let mut words: Vec<String> = Vec::new();
    for word in &body.words {
        let word = word.trim().to_lowercase();
        if word.is_empty() || words.contains(&word) {
            continue;
        }
        // Two letters stand in almost every title.
        if word.chars().count() < 3 || word.chars().count() > MAX_NAME_CHARS {
            return Err(refused("A word must have between 3 and 120 characters"));
        }
        words.push(word);
    }
    if words.len() > MAX_WORDS {
        return Err(refused("Too many words"));
    }
    Ok(ExaminationTypeDraft {
        name_de: name(&body.name_de)?,
        name_ru: name(&body.name_ru)?,
        words,
        selectable: body.selectable,
    })
}

/// No patient or date leaves this list, only how often a type is used.
pub(super) async fn list_examination_types(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::PatientsMedicalView)?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', kind.id, 'name_de', kind.name_de, 'name_ru', kind.name_ru,
                    'words', kind.words, 'selectable', kind.selectable,
                    'custom', kind.origin = 'custom',
                    'examination_count', (SELECT COUNT(*) FROM patient_examinations e WHERE e.kind = kind.id))
           FROM ref_examination_types kind
          ORDER BY kind.sort_order, kind.name_de",
    )
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;
    Ok(Json(json!({ "items": items })))
}

async fn begin(
    state: &AppState,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, axum::response::Response> {
    let mut tx = state.db.begin().await.map_err(failed)?;
    // One edit at a time, so that two people cannot add the same name.
    sqlx::query("LOCK TABLE ref_examination_types IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    Ok(tx)
}

async fn ensure_free(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    id: Option<&str>,
    draft: &ExaminationTypeDraft,
) -> Result<(), axum::response::Response> {
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM ref_examination_types
                        WHERE id IS DISTINCT FROM $1
                          AND (lower(name_de) = lower($2) OR lower(name_ru) = lower($3)))",
    )
    .bind(id)
    .bind(&draft.name_de)
    .bind(&draft.name_ru)
    .fetch_one(&mut **tx)
    .await
    .map_err(failed)?;
    if taken {
        return Err(err(StatusCode::CONFLICT, "Examination type already exists"));
    }
    Ok(())
}

async fn stored(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    id: &str,
) -> Result<(String, Value), axum::response::Response> {
    sqlx::query_as::<_, (String, Value)>(
        "SELECT origin, jsonb_build_object('id', id, 'name_de', name_de, 'name_ru', name_ru,
                                           'words', words, 'selectable', selectable)
           FROM ref_examination_types WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failed)?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Examination type not found"))
}

async fn finish(
    mut tx: sqlx::Transaction<'static, sqlx::Postgres>,
    action: &'static str,
    auth: &AuthUser,
    before: Value,
    after: Value,
) -> Result<(), axum::response::Response> {
    let event = audit::domain_diff_event(
        action,
        Some(auth.user_id),
        "examination_type",
        None,
        before,
        after,
    );
    audit::write_in_transaction(&mut tx, &event)
        .await
        .map_err(failed)?;
    tx.commit().await.map_err(failed)
}

pub(super) async fn create_examination_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<ExaminationTypeRequest>,
) -> Result<(StatusCode, Json<Value>), axum::response::Response> {
    auth.require_capability(Capability::ProvidersRegistry)?;
    let draft = checked(body)?;
    let mut tx = begin(&state).await?;
    ensure_free(&mut tx, None, &draft).await?;
    let id = format!("type_{}", Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO ref_examination_types (id, name_de, name_ru, words, selectable, sort_order, updated_by)
         VALUES ($1, $2, $3, $4, $5,
                 (SELECT COALESCE(MAX(sort_order), 100) + 1 FROM ref_examination_types WHERE id <> 'other'), $6)",
    )
    .bind(&id)
    .bind(&draft.name_de)
    .bind(&draft.name_ru)
    .bind(&draft.words)
    .bind(draft.selectable)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    let (_, after) = stored(&mut tx, &id).await?;
    finish(tx, "create_examination_type", &auth, json!({}), after).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

pub(super) async fn update_examination_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    Json(body): Json<ExaminationTypeRequest>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::ProvidersRegistry)?;
    let draft = checked(body)?;
    let mut tx = begin(&state).await?;
    let (_, before) = stored(&mut tx, &id).await?;
    ensure_free(&mut tx, Some(&id), &draft).await?;
    sqlx::query(
        "UPDATE ref_examination_types
            SET name_de = $2, name_ru = $3, words = $4, selectable = $5,
                updated_by = $6, updated_at = now()
          WHERE id = $1",
    )
    .bind(&id)
    .bind(&draft.name_de)
    .bind(&draft.name_ru)
    .bind(&draft.words)
    .bind(draft.selectable)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    let (_, after) = stored(&mut tx, &id).await?;
    finish(tx, "update_examination_type", &auth, before, after).await?;
    Ok(Json(json!({ "ok": true })))
}

pub(super) async fn delete_examination_type(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::ProvidersRegistry)?;
    let mut tx = begin(&state).await?;
    let (origin, before) = stored(&mut tx, &id).await?;
    if origin != "custom" {
        return Err(err(
            StatusCode::CONFLICT,
            "A shipped examination type cannot be deleted",
        ));
    }
    let used: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM patient_examinations WHERE kind = $1)")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await
            .map_err(failed)?;
    if used {
        return Err(err(
            StatusCode::CONFLICT,
            "Examination type is used by examinations",
        ));
    }
    sqlx::query("DELETE FROM ref_examination_types WHERE id = $1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    finish(tx, "delete_examination_type", &auth, before, json!({})).await?;
    Ok(Json(json!({ "ok": true })))
}
