//! «Passwort vergessen?» on the sign-in page (owner 2026-12-09).
//!
//! A lead, a patient or a parent who cannot sign in asks for new access with
//! the e-mail of the login. The CEO and the patient managers get a
//! notification on the lead or the patient and issue a new one-time password
//! there (`POST /leads/{id}/portal-account`, `POST /patients/{id}/portal-account`,
//! a parent's on the child's request); the dialog then e-mails it at once.
//! A new password closes the request (trigger on `users.password_hash`).
//! The answer is the same whether or not the address has a login, so the
//! page tells nobody who is a client.
//! Staff logins are never matched: staff ask the IT admin.

use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::post};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit;
use crate::mail::coded;
use crate::routes::lead_portal_account::normalize_portal_email;
use crate::routes::lead_portal_intake::OWN_LOGIN_CLOSED_SQL;
use crate::state::AppState;

/// Kind of the staff notification; the frontend words it.
pub(crate) const ACCESS_REQUESTED_NOTICE: &str = "portal_access_requested";

/// An open request newer than this gets no second round of notifications.
const REPEAT_WINDOW_HOURS: i32 = 12;

pub fn public_router() -> Router<AppState> {
    Router::new().route("/auth/access-request", post(request_access))
}

#[derive(Deserialize)]
struct AccessRequestBody {
    email: String,
}

/// Locks the matching active portal user row (never staff) using the
/// expression of `idx_users_email_lower` (`lower(btrim(email))`).
const USER_LOOKUP_SQL: &str = r#"
    SELECT id FROM users
    WHERE lower(btrim(email)) = $1 AND role = 'patient' AND is_active
    FOR UPDATE"#;

/// Where a portal login's password is reset: its patient record, its own
/// adult unconverted lead, or — for a parent — the child's request, also once
/// converted (as long as the converted child patient is not deleted; the
/// parents' passwords are reset on the request, `lead_portal_guardians`).
/// `scope_patient_id` scopes recipient managers to the patient (including a
/// converted child patient for a parent's login).
fn access_targets_sql() -> String {
    format!(
        r#"
    SELECT 'patient'::text AS entity, pa.patient_id AS id, p.patient_id AS number,
           pa.patient_id AS scope_patient_id
    FROM patient_assignments pa
    JOIN patients p ON p.id = pa.patient_id
    WHERE pa.user_id = $1 AND pa.revoked_at IS NULL AND pa.source <> 'lead_guardian'
      AND p.lifecycle_status NOT IN ('deleted', 'prospective')
    UNION
    SELECT 'lead'::text, l.id, NULL::text, NULL::uuid
    FROM leads l
    WHERE l.portal_user_id = $1 AND l.converted_patient_id IS NULL
      AND l.qualification_status <> 'deleted'
      AND NOT {OWN_LOGIN_CLOSED_SQL}
    UNION
    SELECT 'lead'::text, l.id, NULL::text, l.converted_patient_id
    FROM lead_portal_access a
    JOIN leads l ON l.id = a.lead_id
    LEFT JOIN patients cp ON cp.id = l.converted_patient_id
    WHERE a.user_id = $1 AND a.kind = 'guardian' AND a.revoked_at IS NULL
      AND l.qualification_status <> 'deleted'
      AND (l.converted_patient_id IS NULL OR cp.lifecycle_status <> 'deleted')
    LIMIT 10"#
    )
}

/// Who may issue the new password: every CEO, and the patient managers on
/// the patient (`$1`, including a converted child patient for a parent's
/// login; all patient managers for an unconverted lead or a patient without
/// an assigned manager).
const ACCESS_RECIPIENTS_SQL: &str = r#"
    WITH assigned AS (
        SELECT u.id FROM patient_assignments pa
        JOIN users u ON u.id = pa.user_id
        WHERE $1::uuid IS NOT NULL AND pa.patient_id = $1::uuid AND pa.revoked_at IS NULL
          AND u.is_active AND u.role = 'patient_manager'
    )
    SELECT id FROM users WHERE is_active AND role = 'ceo'
    UNION SELECT id FROM assigned
    UNION SELECT id FROM users
    WHERE is_active AND role = 'patient_manager' AND NOT EXISTS (SELECT 1 FROM assigned)"#;

/// `POST /auth/access-request` `{email}`: always `202 {status: "received"}`
/// for a well-formed address.
async fn request_access(
    State(state): State<AppState>,
    Json(body): Json<AccessRequestBody>,
) -> axum::response::Response {
    let Some(email) = normalize_portal_email(Some(body.email.as_str())) else {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "email_invalid",
            "A valid e-mail address is required",
        );
    };
    match record_request(&state, &email).await {
        Ok(stored) => {
            for (recipient, notification_id, entity, entity_id) in stored {
                crate::realtime::publish_notification_event(
                    &state,
                    recipient,
                    "notification.created",
                    Some(notification_id),
                    json!({ "entity_type": entity, "entity_id": entity_id }),
                )
                .await;
            }
        }
        Err(error) => {
            // The requester learns nothing either way; staff see the log.
            tracing::error!(%error, "portal access request");
        }
    }
    (StatusCode::ACCEPTED, Json(json!({ "status": "received" }))).into_response()
}

/// Stores the request and the notifications; returns what to publish.
async fn record_request(
    state: &AppState,
    email: &str,
) -> Result<Vec<(Uuid, Uuid, String, Uuid)>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    // The row lock serialises two requests of the same login.
    let user_id: Option<Uuid> = sqlx::query_scalar(USER_LOOKUP_SQL)
        .bind(email)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(user_id) = user_id else {
        return Ok(Vec::new());
    };
    let recent: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM portal_access_requests
         WHERE user_id = $1 AND resolved_at IS NULL
           AND created_at > now() - make_interval(hours => $2))",
    )
    .bind(user_id)
    .bind(REPEAT_WINDOW_HOURS)
    .fetch_one(&mut *tx)
    .await?;
    if recent {
        return Ok(Vec::new());
    }
    // `number`: the patient number (PT-…) the notice's link filters the list by.
    // `scope_patient_id`: the patient whose assigned managers are notified.
    let targets: Vec<(String, Uuid, Option<String>, Option<Uuid>)> =
        sqlx::query_as(sqlx::AssertSqlSafe(access_targets_sql()))
            .bind(user_id)
            .fetch_all(&mut *tx)
            .await?;
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query("INSERT INTO portal_access_requests (user_id) VALUES ($1)")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    let mut stored = Vec::new();
    for (entity, entity_id, number, scope_patient_id) in &targets {
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "portal_access_requested",
                None,
                entity.as_str(),
                Some(*entity_id),
                json!({ "portal_user_id": user_id }),
            ),
        )
        .await?;
        let recipients: Vec<Uuid> = sqlx::query_scalar(ACCESS_RECIPIENTS_SQL)
            .bind(scope_patient_id)
            .fetch_all(&mut *tx)
            .await?;
        for recipient in recipients {
            let notification_id: Uuid = sqlx::query_scalar(
                "INSERT INTO user_notifications
                     (user_id, kind, title, body, entity_type, entity_id, params)
                 VALUES ($1, $2, 'Client asks for new access',
                         'A client cannot sign in and asks for a new password.', $3, $4, $5)
                 RETURNING id",
            )
            .bind(recipient)
            .bind(ACCESS_REQUESTED_NOTICE)
            .bind(entity)
            .bind(entity_id)
            .bind(json!({ "patient_number": number }))
            .fetch_one(&mut *tx)
            .await?;
            stored.push((recipient, notification_id, entity.clone(), *entity_id));
        }
    }
    tx.commit().await?;
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_lookup_uses_the_trimmed_case_insensitive_index_for_active_patients_only() {
        assert!(USER_LOOKUP_SQL.contains("lower(btrim(email)) = $1"));
        assert!(USER_LOOKUP_SQL.contains("role = 'patient'"));
        assert!(USER_LOOKUP_SQL.contains("is_active"));
        assert!(USER_LOOKUP_SQL.contains("FOR UPDATE"));
    }

    #[test]
    fn access_targets_exclude_closed_minor_logins_and_deleted_converted_children() {
        let sql = access_targets_sql();
        assert!(
            sql.contains(&format!("AND NOT {OWN_LOGIN_CLOSED_SQL}")),
            "minor own logins must not open unclosable access requests: {sql}"
        );
        assert!(
            sql.contains("LEFT JOIN patients cp ON cp.id = l.converted_patient_id"),
            "converted guardian leads must join the child patient: {sql}"
        );
        assert!(
            sql.contains("l.converted_patient_id IS NULL OR cp.lifecycle_status <> 'deleted'"),
            "deleted converted child patients must be excluded: {sql}"
        );
        assert!(
            sql.contains("SELECT 'lead'::text, l.id, NULL::text, l.converted_patient_id"),
            "converted guardian targets must carry scope_patient_id: {sql}"
        );
    }

    #[test]
    fn access_recipients_scope_assigned_managers_by_target_patient_id() {
        assert!(ACCESS_RECIPIENTS_SQL.contains("$1::uuid IS NOT NULL"));
        assert!(ACCESS_RECIPIENTS_SQL.contains("pa.patient_id = $1::uuid"));
        assert!(ACCESS_RECIPIENTS_SQL.contains("role = 'ceo'"));
        assert!(ACCESS_RECIPIENTS_SQL.contains("role = 'patient_manager'"));
    }
}
