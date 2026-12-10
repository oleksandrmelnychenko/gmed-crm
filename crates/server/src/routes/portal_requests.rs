//! Open requests patients and leads sent from their portal (owner 2026-12-10):
//! who hears about a new one, the list chips and the header count.
//!
//! "Open" is what the portal itself shows as «Запрошено»: nobody on the staff
//! side has handled the request yet.
use std::collections::HashMap;

use axum::{
    Extension, Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::get,
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{auth::middleware::AuthUser, state::AppState};

pub fn router() -> Router<AppState> {
    Router::new().route("/portal-requests/summary", get(summary))
}

/// Every open portal request of a patient: `patient_id`, `kind`, `id`, `requested_at`.
/// Kinds: `medical` / `visit` (appointment request), `service` (concierge),
/// `translation` (document translation), `privacy` (data subject request).
pub(crate) const OPEN_PATIENT_PORTAL_REQUESTS_SQL: &str = r#"
    SELECT par.patient_id,
           CASE WHEN par.appointment_type = 'medical' THEN 'medical' ELSE 'visit' END AS kind,
           par.id, par.requested_at
    FROM patient_appointment_requests par
    WHERE par.status = 'requested'
    UNION ALL
    SELECT cs.patient_id, 'service', cs.id, cs.created_at
    FROM concierge_services cs
    WHERE cs.request_source = 'patient_portal' AND cs.status = 'planned'
    UNION ALL
    SELECT dtr.patient_id, 'translation', dtr.id, dtr.created_at
    FROM document_translation_requests dtr
    WHERE dtr.request_source = 'patient_portal' AND dtr.status = 'pending'
    UNION ALL
    SELECT ppr.patient_id, 'privacy', ppr.id, ppr.created_at
    FROM patient_privacy_requests ppr
    WHERE ppr.source = 'patient_request' AND ppr.status = 'requested'"#;

/// Every open portal request of a lead (the lead cabinet offers the package
/// interest request only): `lead_id`, `kind`, `id`, `requested_at`.
pub(crate) const OPEN_LEAD_PORTAL_REQUESTS_SQL: &str = r#"
    SELECT r.lead_id, 'plan' AS kind, r.id, r.requested_at
    FROM lead_portal_plan_requests r
    JOIN tasks t ON t.id = r.task_id
    WHERE r.status = 'pending'
      AND t.status NOT IN ('completed', 'cancelled')
      AND t.deleted_at IS NULL"#;

fn request_json(row: &sqlx::postgres::PgRow) -> Option<Value> {
    Some(json!({
        "kind": row.try_get::<String, _>("kind").ok()?,
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "requested_at": row
            .try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at")
            .ok()?
            .to_rfc3339(),
    }))
}

async fn load_open_requests(
    db: &sqlx::PgPool,
    source_sql: &str,
    subject_column: &str,
    subject_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Value>>, sqlx::Error> {
    let mut by_subject: HashMap<Uuid, Vec<Value>> = HashMap::new();
    if subject_ids.is_empty() {
        return Ok(by_subject);
    }
    let sql = format!(
        "SELECT {subject_column} AS subject_id, kind, id, requested_at
         FROM ({source_sql}) open_requests
         WHERE {subject_column} = ANY($1)
         ORDER BY requested_at, id"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(subject_ids)
        .fetch_all(db)
        .await?;
    for row in rows {
        let Ok(subject_id) = row.try_get::<Uuid, _>("subject_id") else {
            continue;
        };
        if let Some(request) = request_json(&row) {
            by_subject.entry(subject_id).or_default().push(request);
        }
    }
    Ok(by_subject)
}

/// Open portal requests per patient, oldest first.
pub(crate) async fn load_open_patient_requests(
    db: &sqlx::PgPool,
    patient_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Value>>, sqlx::Error> {
    load_open_requests(
        db,
        OPEN_PATIENT_PORTAL_REQUESTS_SQL,
        "patient_id",
        patient_ids,
    )
    .await
}

/// Open portal requests per lead, oldest first.
pub(crate) async fn load_open_lead_requests(
    db: &sqlx::PgPool,
    lead_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Value>>, sqlx::Error> {
    load_open_requests(db, OPEN_LEAD_PORTAL_REQUESTS_SQL, "lead_id", lead_ids).await
}

/// Who hears about a request a patient sent from the portal: the patient's
/// active patient managers and assigned CEOs and, while no active patient
/// manager is assigned, every active CEO (like the translation request). A
/// staff member a view rule keeps away from the patient is left out.
pub(crate) async fn patient_request_recipients(
    db: &sqlx::PgPool,
    patient_id: Uuid,
    exclude_user_id: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT u.id, u.role
           FROM (
               SELECT pa.user_id
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $1
                 AND pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role IN ('patient_manager', 'ceo')
               UNION
               SELECT ceo.id
               FROM users ceo
               WHERE ceo.is_active = true
                 AND ceo.role = 'ceo'
                 AND NOT EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     JOIN users manager ON manager.id = pa.user_id
                     WHERE pa.patient_id = $1
                       AND pa.revoked_at IS NULL
                       AND manager.is_active = true
                       AND manager.role = 'patient_manager'
                 )
           ) AS recipients
           JOIN users u ON u.id = recipients.user_id
           WHERE u.is_active = true
             AND ($2::uuid IS NULL OR u.id <> $2)
           ORDER BY u.id"#,
    )
    .bind(patient_id)
    .bind(exclude_user_id)
    .fetch_all(db)
    .await?;
    let mut recipients = Vec::with_capacity(rows.len());
    for row in rows {
        let Ok(user_id) = row.try_get::<Uuid, _>("id") else {
            continue;
        };
        let role_name = row.try_get::<String, _>("role").unwrap_or_default();
        let Some(role) = Role::parse(&role_name) else {
            continue;
        };
        if role != Role::Ceo
            && crate::access::staff_user_denied_patient_view(db, user_id, role, patient_id)
                .await
                .unwrap_or(true)
        {
            continue;
        }
        recipients.push(user_id);
    }
    Ok(recipients)
}

/// `GET /portal-requests/summary`: the header count of open portal requests
/// (patients and leads) for the staff who handle them: the CEO (all) and the
/// patient manager (own patients, every lead — all managers hear about lead
/// requests).
async fn summary(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    // `patients.edit` is held by exactly the CEO and the patient manager
    // (PORTAL_REQUEST_HANDLER_ROLES in frontend/src/lib/portal-requests.ts).
    if let Err(resp) = auth.require_capability(Capability::PatientsEdit) {
        return resp;
    }
    let own_patients_only = auth.role != Role::Ceo;
    let sql = format!(
        r#"SELECT
              (SELECT COUNT(DISTINCT r.patient_id) FROM ({patients}) r
                WHERE NOT $1::bool OR EXISTS (
                    SELECT 1 FROM patient_assignments pa
                    WHERE pa.patient_id = r.patient_id AND pa.user_id = $2
                      AND pa.revoked_at IS NULL)) AS patient_subjects,
              (SELECT COUNT(*) FROM ({patients}) r
                WHERE NOT $1::bool OR EXISTS (
                    SELECT 1 FROM patient_assignments pa
                    WHERE pa.patient_id = r.patient_id AND pa.user_id = $2
                      AND pa.revoked_at IS NULL)) AS patient_requests,
              (SELECT COUNT(DISTINCT r.lead_id) FROM ({leads}) r
                JOIN leads l ON l.id = r.lead_id
                WHERE l.converted_patient_id IS NULL
                  AND l.qualification_status NOT IN ('archived', 'deleted')) AS lead_subjects,
              (SELECT COUNT(*) FROM ({leads}) r
                JOIN leads l ON l.id = r.lead_id
                WHERE l.converted_patient_id IS NULL
                  AND l.qualification_status NOT IN ('archived', 'deleted')) AS lead_requests"#,
        patients = OPEN_PATIENT_PORTAL_REQUESTS_SQL,
        leads = OPEN_LEAD_PORTAL_REQUESTS_SQL,
    );
    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(own_patients_only)
        .bind(auth.user_id)
        .fetch_one(&state.db)
        .await
    {
        Ok(row) => Json(json!({
            "patients": {
                "subjects": row.try_get::<i64, _>("patient_subjects").unwrap_or(0),
                "requests": row.try_get::<i64, _>("patient_requests").unwrap_or(0),
            },
            "leads": {
                "subjects": row.try_get::<i64, _>("lead_subjects").unwrap_or(0),
                "requests": row.try_get::<i64, _>("lead_requests").unwrap_or(0),
            },
        }))
        .into_response(),
        Err(error) => {
            tracing::error!(%error, "portal request summary");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to load open requests" })),
            )
                .into_response()
        }
    }
}
