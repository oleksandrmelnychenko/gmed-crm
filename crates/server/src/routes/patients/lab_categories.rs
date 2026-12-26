//! The category of a laboratory analyte, the same for all patients.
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

/// Every analyte in use with the headings the documents gave it. No patient,
/// value or date leaves this list.
pub(super) async fn list_lab_analytes(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    let items = sqlx::query_scalar::<_, Value>(
        r#"SELECT jsonb_build_object('analyte_name', analyte_name, 'unit', unit,
                      'panel', panel, 'result_count', count(*))
             FROM patient_lab_results
            WHERE deleted_at IS NULL
            GROUP BY analyte_name, unit, panel
            ORDER BY lower(analyte_name), unit, panel
            LIMIT 20000"#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(directory_failed)?;
    let decisions = lab_category_decisions(&state.db)
        .await
        .map_err(directory_failed)?;
    Ok(Json(json!({ "items": items, "categories": decisions })))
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
