use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::services::medication_ai_jobs::LEGACY_GOVERNANCE_REVIEW_ID;
use crate::services::medication_ai_provider::MedicationAiCapability;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin/ip-whitelist", get(list_ips).post(add_ip))
        .route("/admin/ip-whitelist/{id}/delete", post(delete_ip))
        .route("/admin/users/{user_id}/unlock", post(unlock_user))
        .route(
            "/admin/users/{user_id}/force-password-reset",
            post(force_password_reset),
        )
        .route("/admin/maintenance", post(toggle_maintenance))
        .route("/admin/health", get(system_health))
        .route("/admin/login-geo", get(login_geo_history))
        .route("/admin/audit-analytics", get(audit_analytics))
}

async fn list_ips(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    match sqlx::query!(
        "SELECT id, cidr, description, is_active, created_at FROM ip_whitelist ORDER BY created_at DESC"
    ).fetch_all(&state.db).await {
        Ok(rows) => {
            let data: Vec<serde_json::Value> = rows.into_iter().map(|r| serde_json::json!({
                "id": r.id, "cidr": r.cidr, "description": r.description,
                "is_active": r.is_active, "created_at": r.created_at,
            })).collect();
            Json(data).into_response()
        }
        Err(e) => { tracing::error!(error = %e, "list ips"); err(StatusCode::INTERNAL_SERVER_ERROR, "Failed") }
    }
}

#[derive(Deserialize)]
struct AddIpReq {
    cidr: String,
    description: Option<String>,
}

async fn add_ip(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<AddIpReq>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    // Only an IP address or a network is stored: any other text broke the
    // login check once the allow-list was on (QA 2026-11-12 E-4).
    let cidr = body.cidr.trim();
    if parse_ip_network(cidr).is_none() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": "ip_whitelist_cidr_invalid",
                "message": "Enter an IP address or a network in CIDR notation, e.g. 203.0.113.0/24",
            })),
        )
            .into_response();
    }

    match sqlx::query!(
        "INSERT INTO ip_whitelist (cidr, description, created_by) VALUES ($1, $2, $3) RETURNING id",
        cidr,
        body.description,
        auth.user_id
    )
    .fetch_one(&state.db)
    .await
    {
        Ok(r) => {
            state.audit_sender.try_send(audit::domain_event(
                "add_ip_whitelist",
                Some(auth.user_id),
                "ip_whitelist",
                Some(r.id),
                serde_json::json!({ "cidr": body.cidr }),
            ));
            crate::realtime::publish_admin_event(
                &state,
                Some(auth.user_id),
                "security.ip_whitelist_added",
                "security",
                r.id,
                serde_json::json!({ "cidr": body.cidr }),
            )
            .await;
            Json(serde_json::json!({"ok": true, "id": r.id})).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "add ip");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn delete_ip(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    match sqlx::query!("DELETE FROM ip_whitelist WHERE id = $1", id)
        .execute(&state.db)
        .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "IP whitelist entry not found"),
        Err(e) => {
            tracing::error!(error = %e, id = %id, "delete ip");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    state.audit_sender.try_send(audit::domain_event(
        "delete_ip_whitelist",
        Some(auth.user_id),
        "ip_whitelist",
        Some(id),
        serde_json::json!({}),
    ));
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "security.ip_whitelist_deleted",
        "security",
        id,
        serde_json::json!({}),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

async fn unlock_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }
    if user_id == auth.user_id {
        return err(StatusCode::FORBIDDEN, "You cannot unlock your own account");
    }
    if let Err(e) = super::users::ensure_can_act_on_account(&state, &auth, user_id).await {
        return e;
    }

    match sqlx::query(
        "UPDATE users
         SET failed_login_attempts = 0,
             locked_until = NULL,
             totp_failed_attempts = 0,
             totp_lock_level = 0
         WHERE id = $1",
    )
    .bind(user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "User not found"),
        Err(e) => {
            tracing::error!(error = %e, target = %user_id, "unlock user");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    super::users::clear_login_holds(&state, user_id).await;

    state.audit_sender.try_send(audit::domain_event(
        "unlock_user",
        Some(auth.user_id),
        "user",
        Some(user_id),
        serde_json::json!({}),
    ));

    tracing::info!(admin = %auth.user_id, target = %user_id, "User unlocked");
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "user.unlocked",
        "user",
        user_id,
        serde_json::json!({}),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

async fn force_password_reset(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }
    if user_id == auth.user_id {
        return err(
            StatusCode::FORBIDDEN,
            "You cannot force a password reset on your own account",
        );
    }
    if let Err(e) = super::users::ensure_can_act_on_account(&state, &auth, user_id).await {
        return e;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, target = %user_id, "begin force password reset tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let result = sqlx::query(
        "UPDATE users SET password_reset_required = true, updated_at = now() WHERE id = $1",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await;

    match result {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "User not found"),
        Err(error) => {
            tracing::error!(%error, target = %user_id, "Failed to force password reset");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    if let Err(error) = sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, target = %user_id, "reject pending logins on force password reset");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) =
        crate::auth::tokens::revoke_all_families_in_tx(&mut tx, user_id, "password_reset_required")
            .await
    {
        tracing::error!(%error, target = %user_id, "revoke sessions on force password reset");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "force_password_reset",
            Some(auth.user_id),
            "user",
            Some(user_id),
            serde_json::json!({}),
        ),
    )
    .await
    {
        tracing::error!(%error, target = %user_id, "audit force password reset");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, target = %user_id, "commit force password reset");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    tracing::info!(admin = %auth.user_id, target = %user_id, "Forced password reset");
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "user.force_password_reset",
        "user",
        user_id,
        serde_json::json!({}),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

#[derive(Deserialize)]
struct MaintenanceReq {
    enabled: bool,
    #[serde(default, deserialize_with = "deserialize_optional_nullable_string")]
    message: Option<Option<String>>,
}

fn deserialize_optional_nullable_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

async fn toggle_maintenance(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<MaintenanceReq>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin toggle maintenance tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let val = serde_json::Value::from(body.enabled);
    if let Err(e) = sqlx::query!(
        "UPDATE system_settings SET value = $1::JSONB, updated_by = $2, updated_at = now() WHERE key = 'maintenance_mode'",
        val, auth.user_id
    )
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "update maintenance_mode");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let updated_message = body.message.as_ref().map(|opt| {
        opt.as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    });
    if let Some(msg) = &updated_message {
        let msg_val = serde_json::Value::String(msg.clone());
        if let Err(e) = sqlx::query!(
            "UPDATE system_settings SET value = $1::JSONB, updated_by = $2, updated_at = now() WHERE key = 'maintenance_message'",
            msg_val, auth.user_id
        )
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, "update maintenance_message");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit toggle maintenance");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.settings.reload(&state.db).await;

    state.audit_sender.try_send(audit::domain_event(
        "toggle_maintenance",
        Some(auth.user_id),
        "system",
        None,
        serde_json::json!({ "enabled": body.enabled, "message": updated_message }),
    ));

    tracing::warn!(admin = %auth.user_id, maintenance = body.enabled, "Maintenance mode toggled");
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "system_setting.maintenance_toggled",
        "system_setting",
        auth.user_id,
        serde_json::json!({ "enabled": body.enabled }),
    )
    .await;
    Json(serde_json::json!({"ok": true, "maintenance_mode": body.enabled})).into_response()
}

async fn system_health(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    let db_size = sqlx::query_scalar!(
        r#"SELECT pg_size_pretty(pg_database_size(current_database())) AS "s!""#
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or_else(|_| "?".into());

    let active_connections = sqlx::query_scalar!(
        r#"SELECT count(*) AS "c!" FROM pg_stat_activity WHERE datname = current_database()"#
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let total_users = sqlx::query_scalar!(r#"SELECT count(*) AS "c!" FROM users"#)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    let active_users =
        sqlx::query_scalar!(r#"SELECT count(*) AS "c!" FROM users WHERE is_active = true"#)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
    let locked_users =
        sqlx::query_scalar!(r#"SELECT count(*) AS "c!" FROM users WHERE locked_until > now()"#)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);

    // One definition with the settings tab and the IT admin dashboard.
    let active_sessions = super::admin_settings::count_active_sessions(
        &state.db,
        super::users::can_see_portal_accounts(&auth),
    )
    .await
    .unwrap_or(0);
    let pending_logins = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM pending_logins WHERE status = 'pending' AND expires_at > now()",
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let total_patients = sqlx::query_scalar!(r#"SELECT count(*) AS "c!" FROM patients"#)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    let total_leads = sqlx::query_scalar!(r#"SELECT count(*) AS "c!" FROM leads"#)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    let total_orders = sqlx::query_scalar!(r#"SELECT count(*) AS "c!" FROM orders"#)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    let total_audit = sqlx::query_scalar!(r#"SELECT count(*) AS "c!" FROM audit_log"#)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);

    let table_sizes = sqlx::query!(
        r#"SELECT relname AS "table!", pg_size_pretty(pg_total_relation_size(relid)) AS "size!"
           FROM pg_catalog.pg_statio_user_tables ORDER BY pg_total_relation_size(relid) DESC LIMIT 10"#
    ).fetch_all(&state.db).await.unwrap_or_default();

    let tables: Vec<serde_json::Value> = table_sizes
        .into_iter()
        .map(|r| serde_json::json!({"table": r.table, "size": r.size}))
        .collect();

    let ai_provider = state.medication_ai.capability();
    let ai_queue = load_medication_ai_queue_health(&state).await;
    let ai_governance_current = state
        .medication_ai
        .governance_review_id()
        .is_some_and(|review_id| review_id != LEGACY_GOVERNANCE_REVIEW_ID);
    let ai_operational_status =
        medication_ai_operational_status(&ai_provider, &ai_queue, ai_governance_current);

    Json(serde_json::json!({
        "database": {
            "size": db_size,
            "active_connections": active_connections,
            "tables": tables,
        },
        "users": {
            "total": total_users,
            "active": active_users,
            "locked": locked_users,
        },
        "sessions": {
            "active": active_sessions,
            "pending_mfa": pending_logins,
        },
        "data": {
            "patients": total_patients,
            "leads": total_leads,
            "orders": total_orders,
            "audit_entries": total_audit,
        },
        "medication_ai": {
            "provider": ai_provider,
            "operational_status": ai_operational_status,
            "queue": ai_queue.as_json(),
        },
        "clinical_imports": load_clinical_import_health(&state).await,
    }))
    .into_response()
}

/// A parser lease (`PARSER_LEASE_SECONDS`, 1200 s in the release stack):
/// processing longer than this means the worker stopped without a result.
const CLINICAL_IMPORT_STALE_PROCESSING_SECONDS: i64 = 1200;
/// The apply stage is a few browser requests; an hour means it stopped.
const CLINICAL_IMPORT_STALE_APPLYING_SECONDS: i64 = 3600;
/// Queued this long without a claim: the parser service is not running.
const CLINICAL_IMPORT_QUEUE_ATTENTION_SECONDS: i64 = 300;

/// Queue health of the clinical document parser (owner decision 2026-09-28,
/// Q10): stuck and failed counts and the age of the oldest queued job.
async fn load_clinical_import_health(state: &AppState) -> serde_json::Value {
    let row = sqlx::query(
        r#"SELECT
               count(*) FILTER (WHERE status = 'queued')::bigint AS queued,
               count(*) FILTER (WHERE status = 'processing')::bigint AS processing,
               count(*) FILTER (
                   WHERE status = 'processing'
                     AND locked_at < now() - ($1::bigint * interval '1 second')
               )::bigint AS stale_processing,
               count(*) FILTER (
                   WHERE status = 'applying'
                     AND COALESCE(prepared_at, updated_at) < now() - ($2::bigint * interval '1 second')
               )::bigint AS stale_applying,
               count(*) FILTER (
                   WHERE status = 'failed' AND completed_at > now() - interval '24 hours'
               )::bigint AS failed_last_24h,
               count(*) FILTER (
                   WHERE status = 'failed'
                     AND error_message LIKE 'CLINICAL_DOCUMENT_PARSER_ATTEMPTS_EXHAUSTED%'
                     AND completed_at > now() - interval '24 hours'
               )::bigint AS attempts_exhausted_last_24h,
               count(*) FILTER (WHERE status = 'processing' AND attempts > 1)::bigint AS retried_processing,
               EXTRACT(EPOCH FROM now() - min(created_at) FILTER (WHERE status = 'queued'))::bigint
                   AS oldest_queued_seconds
           FROM clinical_document_imports
           WHERE deleted_at IS NULL"#,
    )
    .bind(CLINICAL_IMPORT_STALE_PROCESSING_SECONDS)
    .bind(CLINICAL_IMPORT_STALE_APPLYING_SECONDS)
    .fetch_one(&state.db)
    .await;
    let row = match row {
        Ok(row) => row,
        Err(error) => {
            tracing::warn!(%error, "clinical import health");
            return serde_json::json!({ "available": false, "operational_status": "unavailable" });
        }
    };
    let count = |name: &str| row.try_get::<i64, _>(name).unwrap_or(0);
    let oldest_queued_seconds = row
        .try_get::<Option<i64>, _>("oldest_queued_seconds")
        .unwrap_or_default();
    let attention = count("stale_processing") > 0
        || count("stale_applying") > 0
        || count("failed_last_24h") > 0
        || oldest_queued_seconds
            .is_some_and(|seconds| seconds > CLINICAL_IMPORT_QUEUE_ATTENTION_SECONDS);
    let operational_status = if attention { "attention" } else { "healthy" };
    serde_json::json!({
        "available": true,
        "operational_status": operational_status,
        "queued": count("queued"),
        "processing": count("processing"),
        "stale_processing": count("stale_processing"),
        "retried_processing": count("retried_processing"),
        "stale_applying": count("stale_applying"),
        "failed_last_24h": count("failed_last_24h"),
        "attempts_exhausted_last_24h": count("attempts_exhausted_last_24h"),
        "oldest_queued_seconds": oldest_queued_seconds,
        "max_attempts": 3,
    })
}

#[derive(Default)]
struct MedicationAiQueueHealth {
    available: bool,
    total: i64,
    requested: i64,
    processing: i64,
    ready: i64,
    failed: i64,
    stale_processing: i64,
    ready_last_24h: i64,
    failed_last_24h: i64,
    lease_recovered_last_24h: i64,
    lease_exhausted_last_24h: i64,
    oldest_requested_seconds: Option<i64>,
    last_ready_at: Option<String>,
    last_failed_at: Option<String>,
    last_lease_recovery_at: Option<String>,
    last_lease_exhausted_at: Option<String>,
}

impl MedicationAiQueueHealth {
    fn as_json(&self) -> serde_json::Value {
        serde_json::json!({
            "available": self.available,
            "total": self.total,
            "requested": self.requested,
            "processing": self.processing,
            "ready": self.ready,
            "failed": self.failed,
            "stale_processing": self.stale_processing,
            "ready_last_24h": self.ready_last_24h,
            "failed_last_24h": self.failed_last_24h,
            "lease_recovered_last_24h": self.lease_recovered_last_24h,
            "lease_exhausted_last_24h": self.lease_exhausted_last_24h,
            "oldest_requested_seconds": self.oldest_requested_seconds,
            "last_ready_at": self.last_ready_at,
            "last_failed_at": self.last_failed_at,
            "last_lease_recovery_at": self.last_lease_recovery_at,
            "last_lease_exhausted_at": self.last_lease_exhausted_at,
        })
    }
}

async fn load_medication_ai_queue_health(state: &AppState) -> MedicationAiQueueHealth {
    let result = sqlx::query(
        r#"WITH queue AS (
               SELECT count(*)::bigint AS total,
                  count(*) FILTER (WHERE status = 'requested')::bigint AS requested,
                  count(*) FILTER (WHERE status = 'processing')::bigint AS processing,
                  count(*) FILTER (WHERE status = 'ready')::bigint AS ready,
                  count(*) FILTER (WHERE status = 'failed')::bigint AS failed,
                  count(*) FILTER (
                      WHERE status = 'processing' AND lease_until <= clock_timestamp()
                  )::bigint AS stale_processing,
                  count(*) FILTER (
                      WHERE status = 'ready' AND completed_at >= now() - interval '24 hours'
                  )::bigint AS ready_last_24h,
                  count(*) FILTER (
                      WHERE status = 'failed' AND completed_at >= now() - interval '24 hours'
                  )::bigint AS failed_last_24h,
                  extract(epoch FROM (
                      clock_timestamp() - min(available_at) FILTER (
                          WHERE status = 'requested' AND available_at <= clock_timestamp()
                      )
                  ))::bigint AS oldest_requested_seconds,
                  max(completed_at) FILTER (WHERE status = 'ready') AS last_ready_at,
                  max(completed_at) FILTER (WHERE status = 'failed') AS last_failed_at
               FROM medication_ai_analyses
           ), lease_events AS (
               SELECT count(*) FILTER (
                          WHERE reason_code = 'worker_lease_expired'
                            AND created_at >= now() - interval '24 hours'
                      )::bigint AS lease_recovered_last_24h,
                      count(*) FILTER (
                          WHERE reason_code = 'worker_lease_exhausted'
                            AND created_at >= now() - interval '24 hours'
                      )::bigint AS lease_exhausted_last_24h,
                      max(created_at) FILTER (
                          WHERE reason_code = 'worker_lease_expired'
                      ) AS last_lease_recovery_at,
                      max(created_at) FILTER (
                          WHERE reason_code = 'worker_lease_exhausted'
                      ) AS last_lease_exhausted_at
               FROM medication_ai_analysis_events
               WHERE reason_code IN ('worker_lease_expired', 'worker_lease_exhausted')
           )
           SELECT queue.*, lease_events.*
           FROM queue CROSS JOIN lease_events"#,
    )
    .fetch_one(&state.db)
    .await;

    match result {
        Ok(row) => MedicationAiQueueHealth {
            available: true,
            total: row.get("total"),
            requested: row.get("requested"),
            processing: row.get("processing"),
            ready: row.get("ready"),
            failed: row.get("failed"),
            stale_processing: row.get("stale_processing"),
            ready_last_24h: row.get("ready_last_24h"),
            failed_last_24h: row.get("failed_last_24h"),
            lease_recovered_last_24h: row.get("lease_recovered_last_24h"),
            lease_exhausted_last_24h: row.get("lease_exhausted_last_24h"),
            oldest_requested_seconds: row.get("oldest_requested_seconds"),
            last_ready_at: row
                .get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_ready_at")
                .map(|value| value.to_rfc3339()),
            last_failed_at: row
                .get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_failed_at")
                .map(|value| value.to_rfc3339()),
            last_lease_recovery_at: row
                .get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_lease_recovery_at")
                .map(|value| value.to_rfc3339()),
            last_lease_exhausted_at: row
                .get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_lease_exhausted_at")
                .map(|value| value.to_rfc3339()),
        },
        Err(error) => {
            tracing::error!(error = %error, "load medication AI queue health");
            MedicationAiQueueHealth::default()
        }
    }
}

fn medication_ai_operational_status(
    provider: &MedicationAiCapability,
    queue: &MedicationAiQueueHealth,
    governance_review_current: bool,
) -> &'static str {
    if !queue.available {
        return "unavailable";
    }
    if !provider.external_calls_enabled {
        return provider.status;
    }
    if !governance_review_current {
        return "blocked";
    }
    if queue.stale_processing > 0
        || queue.lease_recovered_last_24h > 0
        || queue.failed_last_24h > 0
        || queue
            .oldest_requested_seconds
            .is_some_and(|seconds| seconds > 120)
    {
        return "attention";
    }
    "healthy"
}

async fn login_geo_history(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    // Sign-ins of patient and lead portal logins are patient data: only a
    // role that sees patients lists them (QA E-05).
    match sqlx::query(
        r#"SELECT tf.id, tf.user_id, u.name AS user_name, u.email AS user_email,
                  tf.ip_address, tf.user_agent, tf.geo_data,
                  tf.created_at, tf.last_activity_at, tf.is_revoked
           FROM token_families tf
           JOIN users u ON u.id = tf.user_id
           WHERE ($1::bool OR u.role <> 'patient')
           ORDER BY tf.created_at DESC LIMIT 100"#,
    )
    .bind(super::users::can_see_portal_accounts(&auth))
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let data: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    serde_json::json!({
                        "id": r.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "user_id": r.try_get::<Uuid, _>("user_id").unwrap_or_default(),
                        "user_name": r.try_get::<String, _>("user_name").unwrap_or_default(),
                        "user_email": r.try_get::<String, _>("user_email").unwrap_or_default(),
                        "ip_address": r.try_get::<Option<String>, _>("ip_address").unwrap_or_default(),
                        "user_agent": r.try_get::<Option<String>, _>("user_agent").unwrap_or_default(),
                        "geo_data": r.try_get::<Option<serde_json::Value>, _>("geo_data").unwrap_or_default(),
                        "created_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok(),
                        "last_activity_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("last_activity_at").ok(),
                        "is_revoked": r.try_get::<bool, _>("is_revoked").unwrap_or(false),
                    })
                })
                .collect();
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "login geo");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn audit_analytics(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminSecurity) {
        return e;
    }

    let summary = match sqlx::query(
        r#"SELECT
                count(*) FILTER (
                    WHERE action = 'login_failure'
                      AND created_at >= now() - interval '24 hours'
                ) AS failed_logins_24h,
                count(*) FILTER (
                    WHERE action = 'login_blocked'
                      AND created_at >= now() - interval '24 hours'
                ) AS blocked_logins_24h,
                count(*) FILTER (
                    WHERE action = 'refresh_token_theft'
                      AND created_at >= now() - interval '30 days'
                ) AS token_theft_30d,
                count(*) FILTER (
                    WHERE created_at >= now() - interval '7 days'
                      AND COALESCE(context->>'is_ceo_access', 'false') = 'true'
                ) AS executive_sensitive_access_7d,
                count(*) FILTER (
                    WHERE created_at >= now() - interval '7 days'
                      AND entity_type IN ('patient', 'document', 'message_conversation', 'message_attachment')
                      AND action <> 'http_request'
                      AND (
                            EXTRACT(HOUR FROM created_at AT TIME ZONE 'Europe/Berlin') >= 22
                         OR EXTRACT(HOUR FROM created_at AT TIME ZONE 'Europe/Berlin') < 6
                      )
                ) AS off_hours_sensitive_access_7d
           FROM audit_log"#,
    )
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => serde_json::json!({
            "failed_logins_24h": row.try_get::<i64, _>("failed_logins_24h").unwrap_or(0),
            "blocked_logins_24h": row.try_get::<i64, _>("blocked_logins_24h").unwrap_or(0),
            "token_theft_30d": row.try_get::<i64, _>("token_theft_30d").unwrap_or(0),
            "executive_sensitive_access_7d": row.try_get::<i64, _>("executive_sensitive_access_7d").unwrap_or(0),
            "off_hours_sensitive_access_7d": row.try_get::<i64, _>("off_hours_sensitive_access_7d").unwrap_or(0),
        }),
        Err(e) => {
            tracing::error!(error = %e, "load audit analytics summary");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load audit analytics",
            );
        }
    };

    // Without full access (the IT admin) the lists below follow the activity
    // log: patient and lead logins stay anonymous and business payloads stay
    // redacted (QA E-45, E2-01).
    let full_access = auth.role.has_full_access();
    let recent_events = match sqlx::query(
        r#"SELECT al.id, al.user_id, al.action, al.entity_type, al.entity_id, al.context,
                  al.ip_address, al.created_at,
                  u.name AS user_name, u.role AS user_role,
                  COALESCE(target.role = 'patient', false) AS target_is_portal
           FROM audit_log al
           LEFT JOIN users u ON u.id = al.user_id
           LEFT JOIN users target
                  ON al.entity_type IN ('user', 'auth') AND target.id = al.entity_id
           WHERE al.action IN ('login_failure', 'login_blocked', 'refresh_token_theft', 'refresh_family_revoked')
              OR COALESCE(al.context->>'is_ceo_access', 'false') = 'true'
              OR (
                    al.entity_type IN ('patient', 'document', 'message_conversation', 'message_attachment')
                AND al.action <> 'http_request'
                AND (
                        EXTRACT(HOUR FROM al.created_at AT TIME ZONE 'Europe/Berlin') >= 22
                     OR EXTRACT(HOUR FROM al.created_at AT TIME ZONE 'Europe/Berlin') < 6
                )
              )
           ORDER BY al.created_at DESC
           LIMIT 25"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows
            .into_iter()
            .map(|row| {
                let action = row.try_get::<String, _>("action").unwrap_or_default();
                let entity_type = row.try_get::<String, _>("entity_type").unwrap_or_default();
                let user_role = row
                    .try_get::<Option<String>, _>("user_role")
                    .unwrap_or_default();
                let target_is_portal = row.try_get::<bool, _>("target_is_portal").unwrap_or(false);
                // Patient and lead logins stay anonymous and non-technical
                // contexts stay redacted without full access (QA E-45).
                let actor_hidden = !full_access && user_role.as_deref() == Some("patient");
                let raw_context = row
                    .try_get::<Option<serde_json::Value>, _>("context")
                    .unwrap_or_default()
                    .unwrap_or_else(|| serde_json::json!({}));
                let (method, route) = suspicious_event_route(&action, &raw_context);
                let status = raw_context
                    .get("status")
                    .and_then(serde_json::Value::as_i64);
                let is_ceo_access = raw_context
                    .get("is_ceo_access")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let context = super::admin_settings::visible_activity_context(
                    full_access,
                    Some(entity_type.as_str()),
                    target_is_portal,
                    Some(raw_context),
                )
                .unwrap_or_else(|| serde_json::json!({}));
                // The record a portal login touched is its own account or
                // file: hidden together with the actor.
                // A business record (patient, document, conversation) is
                // named by no id either: the IT admin has no patient access,
                // and the redacted context already hides it (QA final-C S3-C4
                // 2026-11-13).
                let business_record = !super::admin_settings::TECHNICAL_AUDIT_ENTITY_TYPES
                    .contains(&entity_type.as_str());
                let entity_id = if actor_hidden
                    || (!full_access && (target_is_portal || business_record))
                {
                    None
                } else {
                    row.try_get::<Option<Uuid>, _>("entity_id").unwrap_or_default()
                };
                // `reason_code` is what the UI translates; `reason` stays the
                // English fallback for older clients.
                let (reason_code, reason) = if action == "refresh_token_theft" {
                    ("token_theft", "Refresh token theft detected")
                } else if action == "login_blocked" {
                    ("login_blocked", "Blocked login attempt")
                } else if action == "login_failure" {
                    ("login_failure", "Failed login attempt")
                } else if action == "refresh_family_revoked" {
                    (
                        "revoked_session_refresh",
                        "Refresh attempted on revoked session family",
                    )
                } else if is_ceo_access {
                    (
                        "executive_access",
                        "Executive access to sensitive communication surface",
                    )
                } else {
                    ("off_hours_read", "Off-hours sensitive read")
                };

                serde_json::json!({
                    "id": row.try_get::<i64, _>("id").unwrap_or_default(),
                    "user_id": if actor_hidden { None } else { row.try_get::<Option<Uuid>, _>("user_id").unwrap_or_default() },
                    "user_name": if actor_hidden { None } else { row.try_get::<Option<String>, _>("user_name").unwrap_or_default() },
                    "user_role": user_role,
                    "action": action,
                    "entity_type": entity_type,
                    "entity_id": entity_id,
                    "reason_code": reason_code,
                    "reason": reason,
                    "method": method,
                    "route": route,
                    "status": status,
                    "ip_hash": row.try_get::<Option<String>, _>("ip_address").unwrap_or_default(),
                    "created_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                        .map(|value| value.to_rfc3339())
                        .unwrap_or_default(),
                    "context": context,
                })
            })
            .collect::<Vec<_>>(),
        Err(e) => {
            tracing::error!(error = %e, "load audit analytics suspicious events");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load audit analytics",
            );
        }
    };

    // Patient and lead logins reading their own files are one anonymous row
    // for a reader without full access: no name, no account id (QA E2-01).
    let top_sensitive_readers = match sqlx::query(
        r#"SELECT CASE WHEN $1::bool OR u.role <> 'patient' THEN al.user_id END AS user_id,
                  CASE WHEN $1::bool OR u.role <> 'patient' THEN u.name END AS user_name,
                  u.role AS user_role,
                  count(*) AS event_count,
                  count(DISTINCT al.entity_id) AS distinct_entities
           FROM audit_log al
           JOIN users u ON u.id = al.user_id
           WHERE al.user_id IS NOT NULL
             AND al.created_at >= now() - interval '24 hours'
             AND (
                    COALESCE(al.context->>'is_ceo_access', 'false') = 'true'
                 OR (
                        al.entity_type IN ('patient', 'document', 'message_conversation', 'message_attachment')
                    AND al.action <> 'http_request'
                 )
             )
           GROUP BY 1, 2, 3
           ORDER BY event_count DESC, distinct_entities DESC, user_name NULLS LAST
           LIMIT 10"#,
    )
    .bind(full_access)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows
            .into_iter()
            .map(|row| {
                serde_json::json!({
                    "user_id": row.try_get::<Option<Uuid>, _>("user_id").unwrap_or_default(),
                    "user_name": row.try_get::<Option<String>, _>("user_name").unwrap_or_default(),
                    "user_role": row.try_get::<String, _>("user_role").unwrap_or_default(),
                    "event_count": row.try_get::<i64, _>("event_count").unwrap_or(0),
                    "distinct_entities": row.try_get::<i64, _>("distinct_entities").unwrap_or(0),
                })
            })
            .collect::<Vec<_>>(),
        Err(e) => {
            tracing::error!(error = %e, "load audit analytics top readers");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load audit analytics",
            );
        }
    };

    Json(serde_json::json!({
        "summary": summary,
        "recent_suspicious_events": recent_events,
        "top_sensitive_readers": top_sensitive_readers,
    }))
    .into_response()
}

/// The request behind a suspicious event: the matched route the audit
/// middleware recorded, or — for sign-in events, which are written before a
/// session exists and carry no route — the sign-in endpoint they come from
/// (QA E2-06).
fn suspicious_event_route(
    action: &str,
    context: &serde_json::Value,
) -> (Option<String>, Option<String>) {
    let text = |key: &str| {
        context
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    if let Some(route) = text("route") {
        return (text("method"), Some(route));
    }
    let route = match action {
        "login_failure" | "login_blocked"
            if text("reason").is_some_and(|reason| reason.starts_with("totp_")) =>
        {
            "/api/v1/auth/totp"
        }
        "login_failure" | "login_blocked" => "/api/v1/auth/login",
        "refresh_token_theft" | "refresh_family_revoked" => "/api/v1/auth/refresh",
        _ => return (None, None),
    };
    (Some("POST".to_string()), Some(route.to_string()))
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

/// An IP allow-list entry as address and prefix length: "203.0.113.7"
/// (a single address), "203.0.113.0/24" or "2001:db8::/32". `None` for any
/// other text. Host bits under the prefix are allowed, as Postgres `inet`
/// allows them.
pub(crate) fn parse_ip_network(raw: &str) -> Option<(std::net::IpAddr, u8)> {
    let raw = raw.trim();
    let (address, prefix) = match raw.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix)),
        None => (raw, None),
    };
    let address: std::net::IpAddr = address.parse().ok()?;
    let max_prefix: u8 = if address.is_ipv4() { 32 } else { 128 };
    let prefix = match prefix {
        None => max_prefix,
        Some(text) => {
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let value: u8 = text.parse().ok()?;
            if value > max_prefix {
                return None;
            }
            value
        }
    };
    Some((address, prefix))
}

/// Whether `ip` lies in the network (same address family only, as the
/// Postgres `<<=` operator).
pub(crate) fn ip_in_network(ip: std::net::IpAddr, network: (std::net::IpAddr, u8)) -> bool {
    use std::net::IpAddr;
    let (net, prefix) = network;
    match (ip, net) {
        (IpAddr::V4(ip), IpAddr::V4(net)) => {
            let mask: u32 = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - u32::from(prefix))
            };
            (u32::from(ip) & mask) == (u32::from(net) & mask)
        }
        (IpAddr::V6(ip), IpAddr::V6(net)) => {
            let mask: u128 = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - u32::from(prefix))
            };
            (u128::from(ip) & mask) == (u128::from(net) & mask)
        }
        _ => false,
    }
}

#[cfg(test)]
mod ip_network_tests {
    use super::{ip_in_network, parse_ip_network};

    #[test]
    fn accepts_addresses_and_networks_only() {
        for valid in [
            "203.0.113.7",
            "203.0.113.0/24",
            " 10.0.0.1/8 ",
            "0.0.0.0/0",
            "2001:db8::/32",
            "::1",
        ] {
            assert!(parse_ip_network(valid).is_some(), "{valid}");
        }
        for invalid in [
            "",
            "abc.def",
            "203.0.113.0/33",
            "203.0.113.0/",
            "203.0.113/24",
            "2001:db8::/129",
            "10.0.0.1/-1",
            "10.0.0.1/+8",
            "1.2.3.4 5",
        ] {
            assert!(parse_ip_network(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn matches_like_postgres_contained_or_equal() {
        let ip = |text: &str| -> std::net::IpAddr { text.parse().unwrap() };
        let net = |text: &str| parse_ip_network(text).unwrap();
        assert!(ip_in_network(ip("203.0.113.7"), net("203.0.113.0/24")));
        assert!(!ip_in_network(ip("203.0.114.7"), net("203.0.113.0/24")));
        assert!(ip_in_network(ip("203.0.113.7"), net("203.0.113.7")));
        assert!(!ip_in_network(ip("203.0.113.8"), net("203.0.113.7")));
        assert!(ip_in_network(ip("8.8.8.8"), net("0.0.0.0/0")));
        assert!(ip_in_network(ip("2001:db8::1"), net("2001:db8::/32")));
        assert!(!ip_in_network(ip("2001:db9::1"), net("2001:db8::/32")));
        assert!(!ip_in_network(ip("203.0.113.7"), net("::/0")));
    }
}

#[cfg(test)]
mod suspicious_event_route_tests {
    use super::suspicious_event_route;
    use serde_json::json;

    #[test]
    fn recorded_route_wins() {
        assert_eq!(
            suspicious_event_route(
                "read_patient",
                &json!({ "method": "GET", "route": "/api/v1/patients/{id}" })
            ),
            (
                Some("GET".to_string()),
                Some("/api/v1/patients/{id}".to_string())
            )
        );
    }

    #[test]
    fn sign_in_events_name_their_endpoint() {
        let login = |action, context| suspicious_event_route(action, &context).1;
        assert_eq!(
            login("login_failure", json!({ "reason": "unknown_email" })).as_deref(),
            Some("/api/v1/auth/login")
        );
        assert_eq!(
            login("login_blocked", json!({ "reason": "throttled" })).as_deref(),
            Some("/api/v1/auth/login")
        );
        assert_eq!(
            login("login_failure", json!({ "reason": "totp_mismatch" })).as_deref(),
            Some("/api/v1/auth/totp")
        );
        assert_eq!(
            login("refresh_family_revoked", json!({})).as_deref(),
            Some("/api/v1/auth/refresh")
        );
        assert_eq!(login("view_message_conversation", json!({})), None);
    }
}

#[cfg(test)]
mod medication_ai_health_tests {
    use super::*;

    fn provider(status: &'static str, enabled: bool) -> MedicationAiCapability {
        MedicationAiCapability {
            kind: if enabled { "openai" } else { "none" },
            status,
            external_calls_enabled: enabled,
            reason_code: status,
            model: enabled.then(|| "gpt-test".to_string()),
        }
    }

    #[test]
    fn disabled_provider_is_not_reported_as_an_incident() {
        let queue = MedicationAiQueueHealth {
            available: true,
            ..Default::default()
        };
        assert_eq!(
            medication_ai_operational_status(&provider("disabled", false), &queue, false),
            "disabled"
        );
    }

    #[test]
    fn ready_provider_reports_queue_failures_and_expired_leases() {
        let failed = MedicationAiQueueHealth {
            available: true,
            failed_last_24h: 1,
            ..Default::default()
        };
        assert_eq!(
            medication_ai_operational_status(&provider("ready", true), &failed, true),
            "attention"
        );
        let stale = MedicationAiQueueHealth {
            available: true,
            stale_processing: 1,
            ..Default::default()
        };
        assert_eq!(
            medication_ai_operational_status(&provider("ready", true), &stale, true),
            "attention"
        );
        let recovered = MedicationAiQueueHealth {
            available: true,
            lease_recovered_last_24h: 1,
            ..Default::default()
        };
        assert_eq!(
            medication_ai_operational_status(&provider("ready", true), &recovered, true),
            "attention"
        );
        let delayed = MedicationAiQueueHealth {
            available: true,
            oldest_requested_seconds: Some(121),
            ..Default::default()
        };
        assert_eq!(
            medication_ai_operational_status(&provider("ready", true), &delayed, true),
            "attention"
        );
    }

    #[test]
    fn clean_ready_provider_is_healthy_and_database_failure_is_visible() {
        let clean = MedicationAiQueueHealth {
            available: true,
            ..Default::default()
        };
        assert_eq!(
            medication_ai_operational_status(&provider("ready", true), &clean, true),
            "healthy"
        );
        assert_eq!(
            medication_ai_operational_status(
                &provider("ready", true),
                &MedicationAiQueueHealth::default(),
                true,
            ),
            "unavailable"
        );
        assert_eq!(
            medication_ai_operational_status(&provider("ready", true), &clean, false),
            "blocked"
        );
    }

    #[test]
    fn maintenance_request_distinguishes_omitted_vs_cleared_message() {
        let omitted: MaintenanceReq = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert_eq!(omitted.message, None);

        let nulled: MaintenanceReq =
            serde_json::from_str(r#"{"enabled": false, "message": null}"#).unwrap();
        assert_eq!(nulled.message, Some(None));

        let empty: MaintenanceReq =
            serde_json::from_str(r#"{"enabled": false, "message": ""}"#).unwrap();
        assert_eq!(empty.message, Some(Some(String::new())));
    }
}
