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

/// Effective portal patient filter for `user_notifications`:
/// - Staff users: `(false, vec![])` (no portal patient filter).
/// - Portal users with `x-patient-id`: `(true, vec![validated_patient_id])`.
/// - Portal users without `x-patient-id`: `(true, active_non_expired_patient_ids)`
///   so multi-child and coming-of-age (18+) boundaries are enforced even when
///   no `x-patient-id` header is sent.
async fn effective_notification_patient_filter(
    state: &AppState,
    auth: &AuthUser,
) -> Result<(bool, Vec<Uuid>), axum::response::Response> {
    if auth.role != Role::Patient {
        return Ok((false, Vec::new()));
    }
    if auth.selected_patient_id.is_some() {
        let Some(pid) = crate::routes::me::resolve_linked_patient_id(state, auth).await? else {
            return Ok((true, Vec::new()));
        };
        // A cabinet staff closed shows none of the patient's notifications
        // (owner decision 2026-11-30).
        if crate::routes::patient_portal_closure::gate_for(state, pid)
            .await?
            .is_closed()
        {
            return Ok((true, Vec::new()));
        }
        return Ok((true, vec![pid]));
    }
    let today = crate::app_time::today();
    let active_patient_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT pa.patient_id
           FROM patient_assignments pa
           JOIN patients p ON p.id = pa.patient_id
           WHERE pa.user_id = $1
             AND pa.revoked_at IS NULL
             AND p.is_active = true
             AND p.lifecycle_status = 'active'
             AND NOT (
                 pa.source = 'lead_guardian'
                 AND p.birth_date IS NOT NULL
                 AND p.birth_date <= ($2::date - INTERVAL '18 years')::date
             )
             AND NOT EXISTS (
                 SELECT 1 FROM patient_portal_closures closure
                 WHERE closure.patient_id = pa.patient_id
             )"#,
    )
    .bind(auth.user_id)
    .bind(today)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, user_id = %auth.user_id, "resolve active linked patients for notifications");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load notifications",
        )
    })?;
    Ok((true, active_patient_ids))
}

/// The notification's patient: stamped on the row, from the source chat
/// message, or from the entity it points at.
const NOTIFICATION_PATIENT_SQL: &str = "COALESCE(n.patient_id, (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id), user_notification_patient(n.entity_type, n.entity_id))";

/// Staff readers: a notice whose patient the reader's explicit rules now deny
/// is hidden from the list, the unread count and both read marks — it names
/// the patient and what happened to them (security review 2026-12-11, F-035,
/// F-067, F-089, F-118). `TRUE` for portal logins (the portal filter covers
/// them) and for the CEO.
async fn staff_patient_not_denied_sql(
    state: &AppState,
    auth: &AuthUser,
) -> Result<String, axum::response::Response> {
    if auth.role == Role::Patient {
        return Ok("TRUE".to_string());
    }
    crate::routes::patients::patient_not_denied_sql(state, auth, NOTIFICATION_PATIENT_SQL).await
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
    let (enforce_patient_filter, allowed_patient_ids) =
        match effective_notification_patient_filter(&state, &auth).await {
            Ok(filter) => filter,
            Err(resp) => return resp,
        };
    let can_view_lead_names =
        auth.role.can(Capability::LeadsView) || auth.role.can(Capability::RiskReview);
    let not_denied = match staff_patient_not_denied_sql(&state, &auth).await {
        Ok(sql) => sql,
        Err(resp) => return resp,
    };
    let list_sql = r#"SELECT n.id, n.kind, n.title, n.body,
                  CASE
                      WHEN $4::bool AND n.kind = 'risk_review_required' AND n.entity_type = 'lead' THEN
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
           LEFT JOIN direct_messages dm ON dm.id = n.source_message_id
           WHERE n.user_id = $1
             -- Portal patient isolation: selected child or active non-expired children.
             -- Patient-scoped entity types whose underlying row was deleted and
             -- carry no stamped patient_id fail closed instead of leaking across children.
             AND (NOT $2::bool
                  OR (
                      COALESCE(
                          n.patient_id,
                          dm.patient_id,
                          user_notification_patient(n.entity_type, n.entity_id)
                      ) IS NULL
                      AND COALESCE(n.entity_type, '') NOT IN (
                          'patient', 'recommendation', 'appointment', 'appointment_request',
                          'document', 'invoice', 'order', 'case', 'concierge_service',
                          'privacy_request', 'feedback', 'translation_request',
                          'patient_service_package', 'service_package', 'message_peer'
                      )
                  )
                  OR COALESCE(
                      n.patient_id,
                      dm.patient_id,
                      user_notification_patient(n.entity_type, n.entity_id)
                  ) = ANY($3::uuid[]))
             AND /*staff_patient_not_denied*/TRUE
           ORDER BY n.created_at DESC LIMIT 50"#
        .replace("/*staff_patient_not_denied*/TRUE", &not_denied);
    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&list_sql))
        .bind(auth.user_id)
        .bind(enforce_patient_filter)
        .bind(&allowed_patient_ids)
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
    let (enforce_patient_filter, allowed_patient_ids) =
        match effective_notification_patient_filter(&state, &auth).await {
            Ok(filter) => filter,
            Err(resp) => return resp,
        };
    let not_denied = match staff_patient_not_denied_sql(&state, &auth).await {
        Ok(sql) => sql,
        Err(resp) => return resp,
    };
    let count_sql = r#"SELECT count(*)
           FROM user_notifications n
           LEFT JOIN direct_messages dm ON dm.id = n.source_message_id
           WHERE n.user_id = $1 AND NOT n.is_read
             AND (NOT $2::bool
                  OR (
                      COALESCE(
                          n.patient_id,
                          dm.patient_id,
                          user_notification_patient(n.entity_type, n.entity_id)
                      ) IS NULL
                      AND COALESCE(n.entity_type, '') NOT IN (
                          'patient', 'recommendation', 'appointment', 'appointment_request',
                          'document', 'invoice', 'order', 'case', 'concierge_service',
                          'privacy_request', 'feedback', 'translation_request',
                          'patient_service_package', 'service_package', 'message_peer'
                      )
                  )
                  OR COALESCE(
                      n.patient_id,
                      dm.patient_id,
                      user_notification_patient(n.entity_type, n.entity_id)
                  ) = ANY($3::uuid[]))
             AND /*staff_patient_not_denied*/TRUE"#
        .replace("/*staff_patient_not_denied*/TRUE", &not_denied);
    let count = match sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe::<&str>(&count_sql))
        .bind(auth.user_id)
        .bind(enforce_patient_filter)
        .bind(&allowed_patient_ids)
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
    let (enforce_patient_filter, allowed_patient_ids) =
        match effective_notification_patient_filter(&state, &auth).await {
            Ok(filter) => filter,
            Err(resp) => return resp,
        };
    let not_denied = match staff_patient_not_denied_sql(&state, &auth).await {
        Ok(sql) => sql,
        Err(resp) => return resp,
    };
    let mark_sql = r#"UPDATE user_notifications n
           SET is_read = true
           WHERE n.id = $1
             AND n.user_id = $2
             AND (NOT $3::bool
                  OR (
                      COALESCE(
                          n.patient_id,
                          (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id),
                          user_notification_patient(n.entity_type, n.entity_id)
                      ) IS NULL
                      AND COALESCE(n.entity_type, '') NOT IN (
                          'patient', 'recommendation', 'appointment', 'appointment_request',
                          'document', 'invoice', 'order', 'case', 'concierge_service',
                          'privacy_request', 'feedback', 'translation_request',
                          'patient_service_package', 'service_package', 'message_peer'
                      )
                  )
                  OR COALESCE(
                      n.patient_id,
                      (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id),
                      user_notification_patient(n.entity_type, n.entity_id)
                  ) = ANY($4::uuid[]))
             AND /*staff_patient_not_denied*/TRUE"#
        .replace("/*staff_patient_not_denied*/TRUE", &not_denied);
    let result = sqlx::query(sqlx::AssertSqlSafe::<&str>(&mark_sql))
        .bind(id)
        .bind(auth.user_id)
        .bind(enforce_patient_filter)
        .bind(&allowed_patient_ids)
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
    let (enforce_patient_filter, allowed_patient_ids) =
        match effective_notification_patient_filter(&state, &auth).await {
            Ok(filter) => filter,
            Err(resp) => return resp,
        };
    // Only what the portal shows for the selected child (or active non-expired
    // children when none is selected): other/expired children's notices stay untouched.
    let not_denied = match staff_patient_not_denied_sql(&state, &auth).await {
        Ok(sql) => sql,
        Err(resp) => return resp,
    };
    let mark_all_sql = r#"UPDATE user_notifications n
           SET is_read = true
           WHERE n.user_id = $1 AND NOT n.is_read
             AND (NOT $2::bool
                  OR (
                      COALESCE(
                          n.patient_id,
                          (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id),
                          user_notification_patient(n.entity_type, n.entity_id)
                      ) IS NULL
                      AND COALESCE(n.entity_type, '') NOT IN (
                          'patient', 'recommendation', 'appointment', 'appointment_request',
                          'document', 'invoice', 'order', 'case', 'concierge_service',
                          'privacy_request', 'feedback', 'translation_request',
                          'patient_service_package', 'service_package', 'message_peer'
                      )
                  )
                  OR COALESCE(
                      n.patient_id,
                      (SELECT dm.patient_id FROM direct_messages dm WHERE dm.id = n.source_message_id),
                      user_notification_patient(n.entity_type, n.entity_id)
                  ) = ANY($3::uuid[]))
             AND /*staff_patient_not_denied*/TRUE"#
        .replace("/*staff_patient_not_denied*/TRUE", &not_denied);
    if let Err(error) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&mark_all_sql))
        .bind(auth.user_id)
        .bind(enforce_patient_filter)
        .bind(&allowed_patient_ids)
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
                    let role = r.try_get::<String, _>("role").unwrap_or_default();
                    let can_chat =
                        crate::auth::middleware::parse_role(&role).is_some_and(|peer_role| {
                            crate::routes::messages::staff_roles_may_chat(auth.role, peer_role)
                        });
                    serde_json::json!({
                        "user_id": row_user_id,
                        "user_name": r.try_get::<String, _>("user_name").unwrap_or_default(),
                        "user_email": email,
                        "role": role,
                        "can_chat": can_chat,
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
