//! The category and the names of a laboratory analyte, the same for all patients.
//!
//! The usual analytes are known to the program (`lab-categories.ts`); the table
//! holds what the office decided otherwise.

use super::*;

const CATEGORIES: &[&str] = &[
    "blood",
    "diffRelative",
    "diffAbsolute",
    "clotting",
    "electrolytes",
    "kidney",
    "diabetes",
    "lipids",
    "liver",
    "protein",
    "pancreas",
    "thyroid",
    "iron",
    "tumour",
    "hormones",
    "inflammation",
    "vitamins",
    "heart",
    "antibodies",
    "allergy",
    "infection",
    "urine",
];
const KINDS: &[&str] = &["share", "amount", "urine"];
const MAX_NAME_CHARS: usize = 200;

#[derive(Deserialize)]
pub(super) struct SetLabCategoryRequest {
    analyte_name: String,
    kind: String,
    /// `None` returns to what the program knows.
    category: Option<String>,
}

fn directory_failed(error: impl std::fmt::Display) -> axum::response::Response {
    tracing::error!(%error, "laboratory category directory");
    err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to process laboratory categories",
    )
}

/// As the browser writes it: single spaces, lower case.
fn analyte_key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The decisions of the office, sent along with every list of results.
pub(super) async fn lab_category_decisions(pool: &sqlx::PgPool) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('analyte_key', analyte_key, 'kind', kind, 'category', category)
           FROM ref_lab_analyte_categories ORDER BY analyte_key, kind",
    )
    .fetch_all(pool)
    .await
}

/// What the office decided about the analytes, as every list of results carries it.
pub(super) struct LabDirectory {
    pub(super) categories: Vec<Value>,
    pub(super) aliases: Vec<Value>,
    pub(super) units: Vec<Value>,
}

/// The categories, the joined names and the units.
pub(super) async fn lab_directory(pool: &sqlx::PgPool) -> Result<LabDirectory, sqlx::Error> {
    let aliases = sqlx::query_scalar(
        "SELECT jsonb_build_object('alias_key', alias_key, 'alias_name', alias_name,
                                   'target_name', target_name, 'built_in', built_in)
           FROM ref_lab_analyte_aliases ORDER BY alias_key",
    )
    .fetch_all(pool)
    .await?;
    let units = sqlx::query_scalar(
        "SELECT jsonb_build_object('analyte_key', analyte_key, 'unit', unit)
           FROM ref_lab_analyte_units ORDER BY analyte_key",
    )
    .fetch_all(pool)
    .await?;
    Ok(LabDirectory {
        categories: lab_category_decisions(pool).await?,
        aliases,
        units,
    })
}

/// Every analyte in use with the headings the documents gave it. No patient,
/// value or date leaves this list.
pub(super) async fn list_lab_analytes(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    let items = sqlx::query_scalar::<_, Value>(
        r#"SELECT jsonb_build_object('analyte_name', lab_analyte_name(used.analyte_name),
                      'document_analyte_name', used.analyte_name,
                      'unit', used.unit, 'panel', used.panel, 'result_count', used.results)
             FROM (SELECT analyte_name, unit, panel, count(*) AS results
                     FROM patient_lab_results
                    WHERE deleted_at IS NULL
                    GROUP BY analyte_name, unit, panel
                    ORDER BY lower(analyte_name), unit, panel
                    LIMIT 20000) used"#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(directory_failed)?;
    let directory = lab_directory(&state.db).await.map_err(directory_failed)?;
    Ok(Json(json!({
        "items": items, "categories": directory.categories,
        "aliases": directory.aliases, "units": directory.units,
    })))
}

pub(super) async fn set_lab_category(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<SetLabCategoryRequest>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    let key = analyte_key(&body.analyte_name);
    if key.is_empty() || key.chars().count() > MAX_NAME_CHARS {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Analyte name is required",
        ));
    }
    let category = body.category.as_deref();
    if !KINDS.contains(&body.kind.as_str())
        || category.is_some_and(|value| !CATEGORIES.contains(&value))
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown laboratory category",
        ));
    }
    let mut tx = state.db.begin().await.map_err(directory_failed)?;
    let before: Option<String> = sqlx::query_scalar(
        "SELECT category FROM ref_lab_analyte_categories
          WHERE analyte_key = $1 AND kind = $2 FOR UPDATE",
    )
    .bind(&key)
    .bind(&body.kind)
    .fetch_optional(&mut *tx)
    .await
    .map_err(directory_failed)?;
    if before.as_deref() != category {
        match category {
            Some(category) => sqlx::query(
                "INSERT INTO ref_lab_analyte_categories (analyte_key, kind, category, updated_by)
                     VALUES ($1, $2, $3, $4)
                     ON CONFLICT (analyte_key, kind) DO UPDATE
                        SET category = EXCLUDED.category, updated_by = EXCLUDED.updated_by,
                            updated_at = now()",
            )
            .bind(&key)
            .bind(&body.kind)
            .bind(category)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await,
            None => {
                sqlx::query(
                    "DELETE FROM ref_lab_analyte_categories WHERE analyte_key = $1 AND kind = $2",
                )
                .bind(&key)
                .bind(&body.kind)
                .execute(&mut *tx)
                .await
            }
        }
        .map_err(directory_failed)?;
        let event = audit::domain_diff_event(
            "set_lab_analyte_category",
            Some(auth.user_id),
            "lab_analyte_category",
            None,
            json!({ "analyte": key, "kind": body.kind, "category": before }),
            json!({ "analyte": key, "kind": body.kind, "category": category }),
        );
        audit::write_in_transaction(&mut tx, &event)
            .await
            .map_err(directory_failed)?;
        tx.commit().await.map_err(directory_failed)?;
    }
    let decisions = lab_category_decisions(&state.db)
        .await
        .map_err(directory_failed)?;
    Ok(Json(json!({ "categories": decisions })))
}

#[derive(Deserialize)]
pub(super) struct JoinLabAnalytesRequest {
    analyte_names: Vec<String>,
    target_name: String,
}

#[derive(Deserialize)]
pub(super) struct SplitLabAnalyteRequest {
    alias_name: String,
}

async fn alias_state(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(jsonb_object_agg(alias_name, target_name), '{}'::jsonb)
           FROM ref_lab_analyte_aliases",
    )
    .fetch_one(&mut **tx)
    .await
}

/// Several names are one analyte: in every card, and in every document to come.
pub(super) async fn join_lab_analytes(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<JoinLabAnalytesRequest>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    let refuse = |message: &str| err(StatusCode::UNPROCESSABLE_ENTITY, message);
    let target = body.target_name.trim().to_string();
    let target_key = analyte_key(&target);
    let mut names: Vec<(String, String)> = body
        .analyte_names
        .iter()
        .map(|name| (analyte_key(name), name.trim().to_string()))
        .collect();
    names.sort();
    names.dedup_by(|a, b| a.0 == b.0);
    if names.len() < 2 || names.len() > 50 {
        return Err(refuse("Choose between 2 and 50 lab tests to merge"));
    }
    if names
        .iter()
        .any(|(key, _)| key.is_empty() || key.chars().count() > MAX_NAME_CHARS)
    {
        return Err(refuse("Analyte name is required"));
    }
    // The office may also give the joined lab test a name of its own.
    if target_key.is_empty() || target_key.chars().count() > MAX_NAME_CHARS {
        return Err(refuse("target_name is required"));
    }
    let aliases: Vec<String> = names
        .into_iter()
        .filter(|(key, _)| *key != target_key)
        .map(|(_, name)| name)
        .collect();

    let mut tx = state.db.begin().await.map_err(directory_failed)?;
    // One change at a time: a name that is a target must never be an alias too.
    sqlx::query("LOCK TABLE ref_lab_analyte_aliases IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .map_err(directory_failed)?;
    let before = alias_state(&mut tx).await.map_err(directory_failed)?;
    sqlx::query("DELETE FROM ref_lab_analyte_aliases WHERE alias_key = lab_analyte_key($1)")
        .bind(&target)
        .execute(&mut *tx)
        .await
        .map_err(directory_failed)?;
    // Names joined earlier with one of these follow it.
    sqlx::query(
        "UPDATE ref_lab_analyte_aliases
            SET target_name = $1, updated_by = $3, updated_at = now(), built_in = false
          WHERE lab_analyte_key(target_name)
                IN (SELECT lab_analyte_key(name) FROM unnest($2::text[]) AS name)",
    )
    .bind(&target)
    .bind(&aliases)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(directory_failed)?;
    sqlx::query(
        "INSERT INTO ref_lab_analyte_aliases (alias_key, alias_name, target_name, updated_by)
         SELECT DISTINCT ON (lab_analyte_key(name)) lab_analyte_key(name), name, $1, $3
           FROM unnest($2::text[]) AS name
         ON CONFLICT (alias_key) DO UPDATE
            SET target_name = EXCLUDED.target_name, updated_by = EXCLUDED.updated_by,
                updated_at = now(), built_in = false",
    )
    .bind(&target)
    .bind(&aliases)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(directory_failed)?;
    sqlx::query(
        "DELETE FROM ref_lab_analyte_own_names
          WHERE name_key IN (SELECT lab_analyte_key(name) FROM unnest($1::text[]) AS name)",
    )
    .bind(&aliases)
    .execute(&mut *tx)
    .await
    .map_err(directory_failed)?;
    finish_alias_change(&state, tx, &auth, "join_lab_analytes", before).await
}

/// Takes one name out of a joined analyte again.
pub(super) async fn split_lab_analyte(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<SplitLabAnalyteRequest>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    let mut tx = state.db.begin().await.map_err(directory_failed)?;
    let before = alias_state(&mut tx).await.map_err(directory_failed)?;
    let removed =
        sqlx::query("DELETE FROM ref_lab_analyte_aliases WHERE alias_key = lab_analyte_key($1)")
            .bind(&body.alias_name)
            .execute(&mut *tx)
            .await
            .map_err(directory_failed)?;
    // A spelling joined by itself has no rule to remove, but may be taken out as well.
    let joined_by_spelling: bool = sqlx::query_scalar("SELECT lab_analyte_name($1) <> $1")
        .bind(&body.alias_name)
        .fetch_one(&mut *tx)
        .await
        .map_err(directory_failed)?;
    if removed.rows_affected() == 0 && !joined_by_spelling {
        return Err(err(StatusCode::NOT_FOUND, "Lab test name not found"));
    }
    // Similar spellings are joined by themselves; this one now stands for itself.
    sqlx::query(
        "INSERT INTO ref_lab_analyte_own_names (name_key, updated_by)
         VALUES (lab_analyte_key($1), $2) ON CONFLICT (name_key) DO NOTHING",
    )
    .bind(&body.alias_name)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(directory_failed)?;
    finish_alias_change(&state, tx, &auth, "split_lab_analyte", before).await
}

async fn finish_alias_change(
    state: &AppState,
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    auth: &AuthUser,
    action: &str,
    before: Value,
) -> Result<Json<Value>, axum::response::Response> {
    let after = alias_state(&mut tx).await.map_err(directory_failed)?;
    let (before, after) = changed_aliases(before, after);
    let event = audit::domain_diff_event(
        action,
        Some(auth.user_id),
        "lab_analyte_name",
        None,
        before,
        after,
    );
    audit::write_in_transaction(&mut tx, &event)
        .await
        .map_err(directory_failed)?;
    tx.commit().await.map_err(directory_failed)?;
    directory_response(state).await
}

/// Only what changed goes into the audit trail, not the whole directory.
fn changed_aliases(before: Value, after: Value) -> (Value, Value) {
    let (Value::Object(mut before), Value::Object(mut after)) = (before, after) else {
        return (Value::Null, Value::Null);
    };
    let same: Vec<String> = before
        .iter()
        .filter(|(name, target)| after.get(*name) == Some(*target))
        .map(|(name, _)| name.clone())
        .collect();
    for name in same {
        before.remove(&name);
        after.remove(&name);
    }
    (Value::Object(before), Value::Object(after))
}

async fn directory_response(state: &AppState) -> Result<Json<Value>, axum::response::Response> {
    let directory = lab_directory(&state.db).await.map_err(directory_failed)?;
    Ok(Json(json!({
        "categories": directory.categories,
        "aliases": directory.aliases, "units": directory.units,
    })))
}

#[derive(Deserialize)]
pub(super) struct SetLabUnitRequest {
    analyte_name: String,
    /// `None`: every result in the unit of its document again.
    unit: Option<String>,
}

/// The unit an analyte is shown in, in every card. No stored result changes.
pub(super) async fn set_lab_unit(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<SetLabUnitRequest>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    let key = analyte_key(&body.analyte_name);
    if key.is_empty() || key.chars().count() > MAX_NAME_CHARS {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Analyte name is required",
        ));
    }
    let unit = body
        .unit
        .as_deref()
        .map(str::trim)
        .filter(|unit| !unit.is_empty());
    if unit.is_some_and(|unit| unit.chars().count() > 40) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Unit is too long"));
    }
    let mut tx = state.db.begin().await.map_err(directory_failed)?;
    let before: Option<String> = sqlx::query_scalar(
        "SELECT unit FROM ref_lab_analyte_units WHERE analyte_key = $1 FOR UPDATE",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(directory_failed)?;
    if before.as_deref() != unit {
        match unit {
            Some(unit) => {
                sqlx::query(
                    "INSERT INTO ref_lab_analyte_units (analyte_key, unit, updated_by)
                     VALUES ($1, $2, $3)
                     ON CONFLICT (analyte_key) DO UPDATE
                        SET unit = EXCLUDED.unit, updated_by = EXCLUDED.updated_by, updated_at = now()",
                )
                .bind(&key)
                .bind(unit)
                .bind(auth.user_id)
                .execute(&mut *tx)
                .await
            }
            None => {
                sqlx::query("DELETE FROM ref_lab_analyte_units WHERE analyte_key = $1")
                    .bind(&key)
                    .execute(&mut *tx)
                    .await
            }
        }
        .map_err(directory_failed)?;
        let event = audit::domain_diff_event(
            "set_lab_analyte_unit",
            Some(auth.user_id),
            "lab_analyte_unit",
            None,
            json!({ "analyte": key, "unit": before }),
            json!({ "analyte": key, "unit": unit }),
        );
        audit::write_in_transaction(&mut tx, &event)
            .await
            .map_err(directory_failed)?;
        tx.commit().await.map_err(directory_failed)?;
    }
    directory_response(&state).await
}
