use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use sqlx::Row;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/notifications", get(list_notifications))
        .route("/notifications/unread-count", get(unread_count))
        .route("/notifications/{id}/read", post(mark_read))
        .route("/users/online", get(online_users))
        .route("/notifications/read-all", post(mark_all_read))
}

async fn effective_notification_patient_id(
    state: &AppState,
    auth: &AuthUser,
) -> Result<Option<Uuid>, axum::response::Response> {
    if auth.role != Role::Patient {
        return Ok(None);
    }
    // Never trust a raw X-Patient-Id header without verifying the patient
    // assignment (including coming-of-age checks) on the server.
    if auth.selected_patient_id.is_none() {
        return Ok(None);
    }
    crate::routes::me::resolve_linked_patient_id(state, auth).await
}

/// `kind` is the stable code of a notification and `params` its facts; the
/// staff and patient UI word it in the viewer's language from both
/// (`frontend/src/lib/notification-copy.ts`). `title`/`body` are the English
/// fallback for rows written before `params` existed.
///
/// A risk review notice is stored without facts (never a reason or a
/// trigger); the reader, a reviewer, gets the lead's current name with it
/// (`lead_name`), so that several notices can be told apart (QA 2026-11-10,
/// E F-6). Nothing is stored: a purged lead has no name any more.
async fn list_notifications(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    let patient_scope = match effective_notification_patient_id(&state, &auth).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let can_view_lead_names =
        auth.role.can(Capability::LeadsView) || auth.role.can(Capability::RiskReview);

    match sqlx::query(
        r#"SELECT n.id, n.kind, n.title, n.body,
                  CASE
                      WHEN $3::bool AND n.kind = 'risk_review_required' AND n.entity_type = 'lead' THEN
                          COALESCE(n.params, '{}'::jsonb) || jsonb_build_object(
                              'lead_name',
                              (SELECT NULLIF(btrim(concat_ws(' ', l.first_name, l.last_name)), '')
                               FROM leads l
                               WHERE l.id = n.entity_id)
                          )
                      ELSE n.params
                  END AS params,
                  n.entity_type, n.entity_id, n.is_read, n.created_at
           FROM user_notifications n
           WHERE n.user_id = $1
             -- The portal's selected child (QA 2026-10-31, R2-C).
             AND ($2::uuid IS NULL
                  OR user_notification_patient(n.entity_type, n.entity_id) IS NULL
                  OR user_notification_patient(n.entity_type, n.entity_id) = $2)
           ORDER BY n.created_at DESC LIMIT 50"#,
    )
    .bind(auth.user_id)
    .bind(patient_scope)
    .bind(can_view_lead_names)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let data: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    serde_json::json!({
                        "id": r.try_get::<Uuid, _>("id").ok(),
                        "kind": r.try_get::<String, _>("kind").unwrap_or_default(),
                        "title": r.try_get::<String, _>("title").unwrap_or_default(),
                        "body": r.try_get::<Option<String>, _>("body").unwrap_or_default(),
                        "params": r
                            .try_get::<Option<serde_json::Value>, _>("params")
                            .unwrap_or_default(),
                        "entity_type": r
                            .try_get::<Option<String>, _>("entity_type")
                            .unwrap_or_default(),
                        "entity_id": r.try_get::<Option<Uuid>, _>("entity_id").unwrap_or_default(),
                        "is_read": r.try_get::<bool, _>("is_read").unwrap_or_default(),
                        "created_at": r
                            .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                            .ok(),
                    })
                })
                .collect();
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list notifications");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn unread_count(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    let patient_scope = match effective_notification_patient_id(&state, &auth).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let count = match sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*)
           FROM user_notifications
           WHERE user_id = $1 AND NOT is_read
             AND ($2::uuid IS NULL
                  OR user_notification_patient(entity_type, entity_id) IS NULL
                  OR user_notification_patient(entity_type, entity_id) = $2)"#,
    )
    .bind(auth.user_id)
    .bind(patient_scope)
    .fetch_one(&state.db)
    .await
    {
        Ok(count) => count,
        Err(error) => {
            tracing::error!(%error, user_id = %auth.user_id, "count unread notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to count notifications",
            );
        }
    };

    Json(serde_json::json!({ "count": count })).into_response()
}

async fn mark_read(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    let result = sqlx::query!(
        "UPDATE user_notifications SET is_read = true WHERE id = $1 AND user_id = $2",
        id,
        auth.user_id
    )
    .execute(&state.db)
    .await;
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(error) => {
            tracing::error!(%error, notification_id = %id, user_id = %auth.user_id, "mark notification read");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update notification",
            );
        }
    };
    if outcome.rows_affected() == 0 {
        return err(StatusCode::NOT_FOUND, "Notification not found");
    }
    crate::realtime::publish_notification_event(
        &state,
        auth.user_id,
        "notification.read",
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

async fn mark_all_read(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    let patient_scope = match effective_notification_patient_id(&state, &auth).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    // Only what the portal shows for the selected child (QA 2026-11-01, like the
    // list above): the other child's notices stay unread.
    if let Err(error) = sqlx::query(
        r#"UPDATE user_notifications SET is_read = true
           WHERE user_id = $1 AND NOT is_read
             AND ($2::uuid IS NULL
                  OR user_notification_patient(entity_type, entity_id) IS NULL
                  OR user_notification_patient(entity_type, entity_id) = $2)"#,
    )
    .bind(auth.user_id)
    .bind(patient_scope)
    .execute(&state.db)
    .await
    {
        tracing::error!(%error, user_id = %auth.user_id, "mark all notifications read");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update notifications",
        );
    }
    crate::realtime::publish_notification_event(
        &state,
        auth.user_id,
        "notifications.read_all",
        None,
        serde_json::json!({}),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

async fn online_users(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if auth.role == Role::Patient {
        return err(StatusCode::FORBIDDEN, "Staff access required");
    }
    let can_view_emails = auth.role.can(Capability::UsersView);
    let visible_roles: Vec<String> = if can_view_emails {
        gmed_domain::access::capabilities::STAFF_ROLES
            .iter()
            .copied()
            .filter_map(crate::access::role_db_name)
            .map(str::to_string)
            .collect()
    } else {
        gmed_domain::access::capabilities::STAFF_ROLES
            .iter()
            .copied()
            .filter(|peer_role| {
                *peer_role == auth.role
                    || super::messages::staff_roles_may_chat(auth.role, *peer_role)
            })
            .filter_map(crate::access::role_db_name)
            .map(str::to_string)
            .collect()
    };
    // Staff presence only: patients' portal sessions are excluded, and staff
    // e-mail addresses are only returned to roles holding `users.view`.
    match sqlx::query(
        r#"SELECT DISTINCT ON (tf.user_id)
                  tf.user_id, u.name AS user_name, u.email AS user_email, u.role
           FROM token_families tf
           JOIN users u ON u.id = tf.user_id
           WHERE NOT tf.is_revoked
             AND tf.last_activity_at > now() - interval '15 minutes'
             AND u.role <> 'patient'
             AND u.role = ANY($1)
             AND u.is_active
           ORDER BY tf.user_id, tf.last_activity_at DESC"#,
    )
    .bind(&visible_roles)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let data: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    let row_user_id = r.try_get::<Uuid, _>("user_id").ok();
                    let email = if can_view_emails || row_user_id == Some(auth.user_id) {
                        r.try_get::<String, _>("user_email").unwrap_or_default()
                    } else {
                        String::new()
                    };
                    serde_json::json!({
                        "user_id": row_user_id,
                        "user_name": r.try_get::<String, _>("user_name").unwrap_or_default(),
                        "user_email": email,
                        "role": r.try_get::<String, _>("role").unwrap_or_default(),
                    })
                })
                .collect();
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "online users");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({"error": status.canonical_reason().unwrap_or("error"), "message": message})),
    )
        .into_response()
}
