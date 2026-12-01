use axum::{
    Json, Router,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/access-policies", get(list_policies))
        .route("/access-policies/update", post(update_policy))
        .route("/access-policies/reset", post(reset_entity))
}

#[derive(Serialize)]
struct PolicyResponse {
    id: Uuid,
    role: String,
    entity_type: String,
    field_name: String,
    access_level: String,
    condition_type: Option<String>,
    is_system_locked: bool,
}

#[derive(Deserialize)]
struct ListQuery {
    entity_type: Option<String>,
    role: Option<String>,
}

#[derive(Deserialize)]
struct UpdatePolicyRequest {
    role: String,
    entity_type: String,
    field_name: String,
    access_level: String,
    condition_type: Option<String>,
}

#[derive(Deserialize)]
struct ResetRequest {
    entity_type: String,
}

const VALID_ACCESS_LEVELS: &[&str] = &["full", "masked", "hidden", "conditional"];

/// Clinical fields of the patient record that interpreters never see, under
/// any assignment (owner rule 2026-09-28; QA E-42 2026-10-11).
const INTERPRETER_CLOSED_CLINICAL_FIELDS: &[&str] =
    &["diagnosis", "medications", "allergies", "vitals"];

/// Whether a policy change would open a clinical field to an interpreter role.
/// Refused regardless of the row's lock flag.
fn opens_clinical_record_to_interpreters(
    role: &str,
    entity_type: &str,
    field_name: &str,
    access_level: &str,
) -> bool {
    matches!(role, "interpreter" | "teamlead_interpreter")
        && entity_type == "patient"
        && INTERPRETER_CLOSED_CLINICAL_FIELDS.contains(&field_name)
        && access_level != "hidden"
}
const VALID_CONDITIONS: &[&str] = &["assigned_appointment", "freigegeben", "own_data"];

type DefaultPatientPolicy = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    bool,
);

const DEFAULT_PATIENT_POLICIES: &[DefaultPatientPolicy] = &[
    ("patient_manager", "name", "full", None, false),
    ("patient_manager", "birth_date", "full", None, false),
    ("patient_manager", "phone", "full", None, false),
    ("patient_manager", "email", "full", None, false),
    ("patient_manager", "nationality", "full", None, false),
    ("patient_manager", "languages", "full", None, false),
    ("patient_manager", "insurance", "full", None, false),
    ("patient_manager", "diagnosis", "full", None, false),
    ("patient_manager", "medications", "full", None, false),
    ("patient_manager", "allergies", "full", None, false),
    ("patient_manager", "vitals", "full", None, false),
    ("patient_manager", "internal_notes", "full", None, false),
    ("patient_manager", "travel_data", "full", None, false),
    ("patient_manager", "functional_labels", "full", None, false),
    ("teamlead_interpreter", "name", "full", None, false),
    ("teamlead_interpreter", "birth_date", "full", None, false),
    ("teamlead_interpreter", "phone", "full", None, false),
    ("teamlead_interpreter", "email", "full", None, false),
    ("teamlead_interpreter", "nationality", "full", None, false),
    ("teamlead_interpreter", "languages", "full", None, false),
    ("teamlead_interpreter", "insurance", "hidden", None, false),
    // The clinical record is closed to interpreters under any assignment
    // (owner rule 2026-09-28): hidden and system locked (QA E-42).
    ("teamlead_interpreter", "diagnosis", "hidden", None, true),
    ("teamlead_interpreter", "medications", "hidden", None, true),
    ("teamlead_interpreter", "allergies", "hidden", None, true),
    ("teamlead_interpreter", "vitals", "hidden", None, true),
    (
        "teamlead_interpreter",
        "internal_notes",
        "hidden",
        None,
        false,
    ),
    ("teamlead_interpreter", "travel_data", "full", None, false),
    (
        "teamlead_interpreter",
        "functional_labels",
        "full",
        None,
        false,
    ),
    ("interpreter", "name", "full", None, false),
    ("interpreter", "birth_date", "full", None, false),
    ("interpreter", "phone", "full", None, false),
    ("interpreter", "email", "masked", None, false),
    ("interpreter", "nationality", "full", None, false),
    ("interpreter", "languages", "full", None, false),
    ("interpreter", "insurance", "hidden", None, false),
    ("interpreter", "diagnosis", "hidden", None, true),
    ("interpreter", "medications", "hidden", None, true),
    ("interpreter", "allergies", "hidden", None, true),
    ("interpreter", "vitals", "hidden", None, true),
    ("interpreter", "internal_notes", "hidden", None, false),
    ("interpreter", "travel_data", "hidden", None, false),
    ("interpreter", "functional_labels", "full", None, false),
    ("concierge", "name", "full", None, false),
    ("concierge", "birth_date", "full", None, false),
    ("concierge", "phone", "full", None, false),
    ("concierge", "email", "full", None, false),
    ("concierge", "nationality", "full", None, false),
    ("concierge", "languages", "full", None, false),
    ("concierge", "insurance", "hidden", None, false),
    ("concierge", "diagnosis", "hidden", None, true),
    ("concierge", "medications", "hidden", None, true),
    ("concierge", "allergies", "hidden", None, true),
    ("concierge", "vitals", "hidden", None, true),
    ("concierge", "internal_notes", "hidden", None, false),
    ("concierge", "travel_data", "full", None, false),
    ("concierge", "functional_labels", "full", None, false),
    ("billing", "name", "full", None, false),
    ("billing", "birth_date", "full", None, false),
    ("billing", "phone", "full", None, false),
    ("billing", "email", "full", None, false),
    ("billing", "nationality", "full", None, false),
    ("billing", "languages", "hidden", None, false),
    ("billing", "insurance", "full", None, false),
    ("billing", "diagnosis", "hidden", None, true),
    ("billing", "medications", "hidden", None, true),
    ("billing", "allergies", "hidden", None, true),
    ("billing", "vitals", "hidden", None, true),
    ("billing", "internal_notes", "hidden", None, false),
    ("billing", "travel_data", "hidden", None, false),
    ("billing", "functional_labels", "hidden", None, false),
    ("sales", "name", "hidden", None, false),
    ("sales", "birth_date", "hidden", None, false),
    ("sales", "phone", "hidden", None, false),
    ("sales", "email", "hidden", None, false),
    ("sales", "nationality", "hidden", None, false),
    ("sales", "languages", "hidden", None, false),
    ("sales", "insurance", "hidden", None, false),
    ("sales", "diagnosis", "hidden", None, true),
    ("sales", "medications", "hidden", None, true),
    ("sales", "allergies", "hidden", None, true),
    ("sales", "vitals", "hidden", None, true),
    ("sales", "internal_notes", "hidden", None, false),
    ("sales", "travel_data", "hidden", None, false),
    ("sales", "functional_labels", "hidden", None, false),
    ("it_admin", "name", "hidden", None, true),
    ("it_admin", "birth_date", "hidden", None, true),
    ("it_admin", "phone", "hidden", None, true),
    ("it_admin", "email", "hidden", None, true),
    ("it_admin", "nationality", "hidden", None, true),
    ("it_admin", "languages", "hidden", None, true),
    ("it_admin", "insurance", "hidden", None, true),
    ("it_admin", "diagnosis", "hidden", None, true),
    ("it_admin", "medications", "hidden", None, true),
    ("it_admin", "allergies", "hidden", None, true),
    ("it_admin", "vitals", "hidden", None, true),
    ("it_admin", "internal_notes", "hidden", None, true),
    ("it_admin", "travel_data", "hidden", None, true),
    ("it_admin", "functional_labels", "hidden", None, true),
    ("patient", "name", "conditional", Some("freigegeben"), false),
    (
        "patient",
        "birth_date",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "phone",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "email",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "nationality",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "languages",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "insurance",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "diagnosis",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "medications",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "allergies",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    (
        "patient",
        "vitals",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    ("patient", "internal_notes", "hidden", None, true),
    (
        "patient",
        "travel_data",
        "conditional",
        Some("freigegeben"),
        false,
    ),
    ("patient", "functional_labels", "hidden", None, false),
    ("ceo_assistant", "name", "full", None, false),
    ("ceo_assistant", "birth_date", "full", None, false),
    ("ceo_assistant", "phone", "full", None, false),
    ("ceo_assistant", "email", "full", None, false),
    ("ceo_assistant", "nationality", "full", None, false),
    ("ceo_assistant", "languages", "full", None, false),
    // The CEO Assistant reads everything, the clinical record and the medical
    // PDFs included (`patients.medical.view`), and changes nothing (no
    // `patients.edit` / `patients.medical.edit`; owner decision 2026-10-11).
    // The matrix shows that read access, system locked, so it cannot be
    // narrowed or widened into something the server does not do.
    ("ceo_assistant", "insurance", "full", None, true),
    ("ceo_assistant", "diagnosis", "full", None, true),
    ("ceo_assistant", "medications", "full", None, true),
    ("ceo_assistant", "allergies", "full", None, true),
    ("ceo_assistant", "vitals", "full", None, true),
    ("ceo_assistant", "internal_notes", "full", None, true),
    ("ceo_assistant", "travel_data", "full", None, false),
    ("ceo_assistant", "functional_labels", "full", None, true),
];

type DefaultPolicyColumns = (
    Vec<String>,
    Vec<String>,
    Vec<String>,
    Vec<Option<String>>,
    Vec<bool>,
);

/// `DEFAULT_PATIENT_POLICIES` as parallel columns for a single `UNNEST`
/// round-trip: per-row INSERTs took ~16s through the DEV tunnel.
fn default_patient_policy_columns() -> DefaultPolicyColumns {
    let mut roles: Vec<String> = Vec::with_capacity(DEFAULT_PATIENT_POLICIES.len());
    let mut fields: Vec<String> = Vec::with_capacity(DEFAULT_PATIENT_POLICIES.len());
    let mut levels: Vec<String> = Vec::with_capacity(DEFAULT_PATIENT_POLICIES.len());
    let mut conditions: Vec<Option<String>> = Vec::with_capacity(DEFAULT_PATIENT_POLICIES.len());
    let mut locks: Vec<bool> = Vec::with_capacity(DEFAULT_PATIENT_POLICIES.len());
    for &(role, field_name, access_level, condition_type, is_system_locked) in
        DEFAULT_PATIENT_POLICIES
    {
        roles.push(role.to_string());
        fields.push(field_name.to_string());
        levels.push(access_level.to_string());
        conditions.push(condition_type.map(str::to_string));
        locks.push(is_system_locked);
    }
    (roles, fields, levels, conditions, locks)
}

async fn ensure_patient_policy_defaults(
    state: &AppState,
    updated_by: Uuid,
) -> Result<u64, sqlx::Error> {
    let (roles, fields, levels, conditions, locks) = default_patient_policy_columns();

    let result = sqlx::query(
        r#"
        INSERT INTO field_access_policies (
            role,
            entity_type,
            field_name,
            access_level,
            condition_type,
            is_system_locked,
            updated_by,
            updated_at
        )
        SELECT t.role, 'patient', t.field_name, t.access_level, t.condition_type, t.is_system_locked, $6, now()
        FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::bool[])
            AS t(role, field_name, access_level, condition_type, is_system_locked)
        ON CONFLICT (role, entity_type, field_name) DO NOTHING
        "#,
    )
    .bind(&roles)
    .bind(&fields)
    .bind(&levels)
    .bind(&conditions)
    .bind(&locks)
    .bind(updated_by)
    .execute(&state.db)
    .await?;
    Ok(result.rows_affected())
}

async fn list_policies(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListQuery>,
) -> impl IntoResponse {
    auth.require_capability(Capability::AdminSecurity)?;

    let entity_filter = query.entity_type.as_deref();
    let role_filter = query.role.as_deref();

    if entity_filter == Some("patient") {
        match ensure_patient_policy_defaults(&state, auth.user_id).await {
            Ok(restored) if restored > 0 => {
                tracing::warn!(restored, "Repaired missing patient access policy defaults");
            }
            Ok(_) => {}
            Err(e) => {
                tracing::error!(error = %e, "Failed to repair patient access policy defaults");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to repair patient access policy defaults",
                ));
            }
        }
    }

    let rows = sqlx::query!(
        "SELECT id, role, entity_type, field_name, access_level, condition_type, is_system_locked
         FROM field_access_policies
         WHERE ($1::text IS NULL OR entity_type = $1)
           AND ($2::text IS NULL OR role = $2)
         ORDER BY entity_type, role, field_name",
        entity_filter,
        role_filter
    )
    .fetch_all(&state.db)
    .await;

    match rows {
        Ok(rows) => {
            let mut policies = Vec::with_capacity(rows.len());
            for r in rows {
                policies.push(PolicyResponse {
                    id: r.id,
                    role: r.role,
                    entity_type: r.entity_type,
                    field_name: r.field_name,
                    access_level: r.access_level,
                    condition_type: r.condition_type,
                    is_system_locked: r.is_system_locked,
                });
            }
            Ok(Json(policies))
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to list access policies");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list policies",
            ))
        }
    }
}

async fn update_policy(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<UpdatePolicyRequest>,
) -> impl IntoResponse {
    auth.require_capability(Capability::AdminSecurity)?;

    if !VALID_ACCESS_LEVELS.contains(&body.access_level.as_str()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid access level",
        ));
    }

    if let Some(ref cond) = body.condition_type
        && !VALID_CONDITIONS.contains(&cond.as_str())
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid condition type",
        ));
    }

    if body.access_level == "conditional" && body.condition_type.is_none() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Conditional access requires condition_type",
        ));
    }

    if opens_clinical_record_to_interpreters(
        &body.role,
        &body.entity_type,
        &body.field_name,
        &body.access_level,
    ) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "This field is locked by a system rule and cannot be changed",
        ));
    }

    let locked = sqlx::query_scalar!(
        r#"SELECT is_system_locked AS "locked!" FROM field_access_policies
         WHERE role = $1 AND entity_type = $2 AND field_name = $3"#,
        body.role,
        body.entity_type,
        body.field_name
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "DB error");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Database error")
    })?;

    match locked {
        Some(true) => {
            return Err(err(
                StatusCode::FORBIDDEN,
                "This field is locked by a system rule and cannot be changed",
            ));
        }
        None => {
            return Err(err(StatusCode::NOT_FOUND, "Policy not found"));
        }
        Some(false) => {}
    }

    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, "Failed to begin policy update transaction");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update policy")
    })?;

    // The cell before the change, for the activity log ("old → new", QA
    // 2026-11-12 S3-3). A failed read only leaves the old side empty.
    let previous = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT access_level, condition_type FROM field_access_policies
         WHERE role = $1 AND entity_type = $2 AND field_name = $3
         FOR UPDATE",
    )
    .bind(&body.role)
    .bind(&body.entity_type)
    .bind(&body.field_name)
    .fetch_optional(&mut *tx)
    .await
    .unwrap_or_else(|e| {
        tracing::warn!(error = %e, "Read the access policy before its update");
        None
    });

    let result = sqlx::query!(
        "UPDATE field_access_policies
         SET access_level = $4, condition_type = $5, updated_by = $6, updated_at = now()
         WHERE role = $1 AND entity_type = $2 AND field_name = $3 AND NOT is_system_locked
         RETURNING id",
        body.role,
        body.entity_type,
        body.field_name,
        body.access_level,
        body.condition_type,
        auth.user_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to update policy");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update policy")
    })?;

    let Some(row) = result else {
        return Err(err(
            StatusCode::NOT_FOUND,
            "Policy not found or system locked",
        ));
    };

    // Audit in the same transaction so the matrix never changes without its row.
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "update_access_policy",
            Some(auth.user_id),
            "field_access_policy",
            Some(row.id),
            serde_json::json!({
                "new_value": {
                    "role": body.role,
                    "entity_type": body.entity_type,
                    "field_name": body.field_name,
                    "access_level": body.access_level,
                    "condition_type": body.condition_type,
                },
                "previous_value": previous.map(|(access_level, condition_type)| serde_json::json!({
                    "access_level": access_level,
                    "condition_type": condition_type,
                })),
            }),
        ),
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to audit access policy update");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update policy")
    })?;

    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, "Failed to commit policy update");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update policy")
    })?;

    tracing::info!(
        by = %auth.user_id,
        role = %body.role,
        entity = %body.entity_type,
        field = %body.field_name,
        level = %body.access_level,
        "Access policy updated"
    );
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "access_policy.updated",
        "access_policy",
        row.id,
        serde_json::json!({
            "role": body.role,
            "entity_type": body.entity_type,
            "field_name": body.field_name,
        }),
    )
    .await;

    Ok(Json(serde_json::json!({"ok": true})))
}

async fn reset_entity(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<ResetRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    if body.entity_type != "patient" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only patient access policies can be reset",
        );
    }

    let (roles, fields, levels, conditions, locks) = default_patient_policy_columns();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "Failed to reset policies: begin");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reset policies",
            );
        }
    };

    // How many editable cells differ from the defaults right now: the audit
    // row names what the reset actually changed (QA 2026-11-12 E-3).
    let changed = match sqlx::query_scalar::<_, i64>(
        r#"
        SELECT count(*)
        FROM field_access_policies p
        LEFT JOIN UNNEST($2::text[], $3::text[], $4::text[], $5::text[])
            AS t(role, field_name, access_level, condition_type)
          ON t.role = p.role AND t.field_name = p.field_name
        WHERE p.entity_type = $1
          AND NOT p.is_system_locked
          AND (
            t.role IS NULL
            OR p.access_level IS DISTINCT FROM t.access_level
            OR p.condition_type IS DISTINCT FROM t.condition_type
          )
        "#,
    )
    .bind(&body.entity_type)
    .bind(&roles)
    .bind(&fields)
    .bind(&levels)
    .bind(&conditions)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(changed) => changed,
        Err(e) => {
            tracing::error!(error = %e, "Failed to reset policies: count changes");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reset policies",
            );
        }
    };

    let result = sqlx::query(
        r#"
        WITH deleted AS (
            DELETE FROM field_access_policies
            WHERE entity_type = $1 AND NOT is_system_locked
            RETURNING 1
        )
        INSERT INTO field_access_policies (
            role,
            entity_type,
            field_name,
            access_level,
            condition_type,
            is_system_locked,
            updated_by,
            updated_at
        )
        SELECT t.role, $1, t.field_name, t.access_level, t.condition_type, t.is_system_locked, $2, now()
        FROM UNNEST($3::text[], $4::text[], $5::text[], $6::text[], $7::bool[])
            AS t(role, field_name, access_level, condition_type, is_system_locked)
        ON CONFLICT (role, entity_type, field_name) DO UPDATE
        SET access_level = EXCLUDED.access_level,
            condition_type = EXCLUDED.condition_type,
            is_system_locked = EXCLUDED.is_system_locked,
            updated_by = EXCLUDED.updated_by,
            updated_at = now()
        "#,
    )
    .bind(&body.entity_type)
    .bind(auth.user_id)
    .bind(&roles)
    .bind(&fields)
    .bind(&levels)
    .bind(&conditions)
    .bind(&locks)
    .execute(&mut *tx)
    .await;

    let restored = match result {
        Ok(r) => r.rows_affected(),
        Err(e) => {
            tracing::error!(error = %e, "Failed to reset policies");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reset policies",
            );
        }
    };

    // The reset is an access change like a single cell edit: it is audited in
    // the same transaction, so the matrix never changes without its row.
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "reset_access_policies",
            Some(auth.user_id),
            "field_access_policy",
            None,
            serde_json::json!({
                "entity_type": body.entity_type,
                "restored": restored,
                "changed": changed,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, "Failed to reset policies: audit");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reset policies",
        );
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "Failed to reset policies: commit");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reset policies",
        );
    }

    tracing::info!(by = %auth.user_id, entity = %body.entity_type, restored, changed, "Access policies reset to defaults");
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "access_policy.reset",
        "access_policy",
        auth.user_id,
        serde_json::json!({
            "entity_type": body.entity_type,
            "restored": restored,
            "changed": changed,
        }),
    )
    .await;
    StatusCode::NO_CONTENT.into_response()
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_PATIENT_POLICIES, INTERPRETER_CLOSED_CLINICAL_FIELDS,
        opens_clinical_record_to_interpreters,
    };
    use std::collections::{BTreeSet, HashSet};

    #[test]
    fn interpreters_never_get_the_clinical_record() {
        for role in ["interpreter", "teamlead_interpreter"] {
            for field in INTERPRETER_CLOSED_CLINICAL_FIELDS {
                let policy = DEFAULT_PATIENT_POLICIES
                    .iter()
                    .find(|p| p.0 == role && p.1 == *field)
                    .expect("default policy");
                assert_eq!(policy.2, "hidden", "{policy:?}");
                assert!(policy.4, "must be system locked: {policy:?}");
                for level in ["full", "masked", "conditional"] {
                    assert!(opens_clinical_record_to_interpreters(
                        role, "patient", field, level
                    ));
                }
                assert!(!opens_clinical_record_to_interpreters(
                    role, "patient", field, "hidden"
                ));
            }
        }
        assert!(!opens_clinical_record_to_interpreters(
            "patient_manager",
            "patient",
            "diagnosis",
            "full"
        ));
        assert!(!opens_clinical_record_to_interpreters(
            "interpreter",
            "patient",
            "languages",
            "full"
        ));
    }

    const PATIENT_FIELDS: &[&str] = &[
        "name",
        "birth_date",
        "phone",
        "email",
        "nationality",
        "languages",
        "insurance",
        "diagnosis",
        "medications",
        "allergies",
        "vitals",
        "internal_notes",
        "travel_data",
        "functional_labels",
    ];

    #[test]
    fn every_matrix_role_covers_every_patient_field_exactly_once() {
        let roles: BTreeSet<&str> = DEFAULT_PATIENT_POLICIES.iter().map(|p| p.0).collect();
        assert_eq!(
            roles.iter().copied().collect::<Vec<_>>(),
            [
                "billing",
                "ceo_assistant",
                "concierge",
                "interpreter",
                "it_admin",
                "patient",
                "patient_manager",
                "sales",
                "teamlead_interpreter",
            ],
            "ceo stays implicit full and is never a matrix row"
        );
        let mut seen = HashSet::new();
        for policy in DEFAULT_PATIENT_POLICIES {
            assert!(PATIENT_FIELDS.contains(&policy.1), "{policy:?}");
            assert!(seen.insert((policy.0, policy.1)), "duplicate {policy:?}");
        }
        assert_eq!(seen.len(), roles.len() * PATIENT_FIELDS.len());
    }

    #[test]
    fn ceo_assistant_reads_every_field_and_the_matrix_cannot_hide_it() {
        use gmed_domain::access::capabilities::Capability;
        use gmed_domain::role::Role;

        let assistant: Vec<_> = DEFAULT_PATIENT_POLICIES
            .iter()
            .filter(|p| p.0 == "ceo_assistant")
            .collect();
        assert_eq!(assistant.len(), PATIENT_FIELDS.len());
        for policy in &assistant {
            assert_eq!(
                policy.2, "full",
                "the assistant reads everything: {policy:?}"
            );
            assert_eq!(policy.3, None, "{policy:?}");
        }
        for field in INTERPRETER_CLOSED_CLINICAL_FIELDS.iter().chain(&[
            "insurance",
            "internal_notes",
            "functional_labels",
        ]) {
            let policy = assistant
                .iter()
                .find(|p| p.1 == *field)
                .expect("default policy");
            assert!(policy.4, "must be system locked: {policy:?}");
        }
        // The role reads and writes nothing.
        assert!(Role::CeoAssistant.can(Capability::PatientsMedicalView));
        assert!(!Role::CeoAssistant.can(Capability::PatientsMedicalEdit));
        assert!(!Role::CeoAssistant.can(Capability::PatientsEdit));
    }

    #[test]
    fn it_admin_column_is_hidden_and_system_locked_for_every_field() {
        let it_admin: Vec<_> = DEFAULT_PATIENT_POLICIES
            .iter()
            .filter(|p| p.0 == "it_admin")
            .collect();
        assert_eq!(it_admin.len(), PATIENT_FIELDS.len());
        for policy in it_admin {
            assert_eq!(policy.2, "hidden", "{policy:?}");
            assert_eq!(policy.3, None, "{policy:?}");
            assert!(policy.4, "it_admin must not be editable: {policy:?}");
        }
    }
}
