use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use sqlx::Row;
use std::collections::HashSet;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::documents::read_document_storage_bytes;
use crate::routes::patients::{
    load_patient_document_alerts_summary, patient_document_alerts_payload,
    retain_visible_document_alert_matches,
};
use crate::state::AppState;
use gmed_domain::role::Role;

/// The version of a document the portal hands out (`documents d`, QA
/// 2026-10-31): never one staff archived, and only the current one, so the
/// unsigned original is gone once the signed version is there. A draft stays:
/// staff may release one on purpose, and only a share opens it.
pub(crate) const PORTAL_CURRENT_DOCUMENT_SQL: &str = "d.status <> 'archived' \
     AND NOT EXISTS (SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id)";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me", get(get_me))
        .route("/me/export", get(export_my_data))
        .route(
            "/me/privacy-requests",
            get(list_my_privacy_requests).post(create_my_privacy_request),
        )
        .route("/me/document-alerts", get(list_my_document_alerts))
        .route("/me/documents", get(list_my_documents))
        .route("/me/documents/{id}/download", get(download_my_document))
        .route(
            "/me/documents/{id}/confirm",
            post(confirm_my_document_release),
        )
}

/// Why the password must be replaced, so the gate tells a brand-new account
/// "set your own password" instead of "your password was reset or has
/// expired" (QA E2-07): `initial` — the first sign-in of an account with the
/// password it was given (no earlier password in the history and no earlier
/// session), `reset` — an administrator reset it, `expired` — it is older
/// than the configured expiry. `None` when no change is pending.
fn password_change_reason(
    change_required: bool,
    reset_required: bool,
    first_sign_in_with_given_password: bool,
) -> Option<&'static str> {
    if !change_required {
        None
    } else if !reset_required {
        Some("expired")
    } else if first_sign_in_with_given_password {
        Some("initial")
    } else {
        Some("reset")
    }
}

async fn get_me(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    scope: Option<Extension<crate::auth::middleware::SessionScope>>,
) -> impl IntoResponse {
    let totp_enrolment_required =
        scope.is_some_and(|Extension(scope)| scope.totp_enrolment_required);
    let settings = state.settings.get().await;
    match sqlx::query(
        "SELECT id, email, name, role, created_at, phone, preferred_language,
                password_reset_required, password_changed_at,
                (CASE WHEN jsonb_typeof(password_history) = 'array'
                      THEN jsonb_array_length(password_history) ELSE 0 END)::bigint
                    AS password_history_len,
                (SELECT COUNT(*) FROM token_families family
                 WHERE family.user_id = users.id AND family.id <> $2)::bigint AS earlier_sessions
         FROM users WHERE id = $1 AND is_active = true",
    )
    .bind(auth.user_id)
    .bind(auth.family_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(u)) => {
            let has_personnel_file =
                crate::routes::personnel::has_own_file(&state, auth.user_id).await;
            let (portal_mode, lead_portal) =
                crate::routes::lead_portal_intake::me_portal(&state, &auth).await;
            let password_reset_required: bool =
                u.try_get("password_reset_required").unwrap_or(false);
            let password_changed_at: Option<chrono::DateTime<Utc>> =
                u.try_get("password_changed_at").unwrap_or_default();
            let password_change_required = crate::auth::middleware::password_change_required(
                password_reset_required,
                password_changed_at,
                settings.password_expire_days,
            );
            let password_change_reason = password_change_reason(
                password_change_required,
                password_reset_required,
                u.try_get::<i64, _>("password_history_len").unwrap_or(0) == 0
                    && u.try_get::<i64, _>("earlier_sessions").unwrap_or(0) == 0,
            );
            let today = crate::app_time::today();
            let patients = if auth.role == Role::Patient
                && !password_change_required
                && !totp_enrolment_required
            {
                match sqlx::query(sqlx::AssertSqlSafe(format!(
                    "SELECT p.id, p.patient_id, p.first_name, p.last_name, a.source,
                            {} AS has_active_subscription,
                            {} AS subscription_paused
                     FROM patient_assignments a JOIN patients p ON p.id = a.patient_id
                     WHERE a.user_id = $1 AND a.revoked_at IS NULL
                       AND p.lifecycle_status = 'active' AND p.is_active = true
                       AND NOT (a.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                                AND p.birth_date <= ($2::date - INTERVAL '18 years')::date)
                     ORDER BY p.last_name, p.first_name, p.id",
                    super::portal_subscription::ACTIVE_SUBSCRIPTION_SQL,
                    super::portal_subscription::PAUSED_SUBSCRIPTION_SQL,
                ))).bind(auth.user_id).bind(today).fetch_all(&state.db).await {
                    Ok(rows) => rows.into_iter().map(|row| serde_json::json!({
                        "id": row.get::<Uuid, _>("id"),
                        "patient_number": row.get::<String, _>("patient_id"),
                        "access_kind": if row.get::<String,_>("source") == "lead_guardian" { "guardian" } else { "self" },
                        "has_active_subscription": row.get::<bool, _>("has_active_subscription"),
                        // New actions are closed, agreed visits and the chat stay (owner 2026-11-10).
                        "subscription_paused": row.get::<bool, _>("subscription_paused"),
                        "name": format!("{} {}", row.get::<String, _>("first_name"), row.get::<String, _>("last_name")),
                    })).collect::<Vec<_>>(),
                    Err(error) => {
                        tracing::error!(%error, user_id = %auth.user_id, "load portal patients");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load linked patients");
                    }
                }
            } else {
                Vec::new()
            };
            Json(serde_json::json!({
                "id": u.try_get::<Uuid, _>("id").ok(),
                "email": u.try_get::<String, _>("email").ok(),
                "name": u.try_get::<String, _>("name").ok(),
                "role": u.try_get::<String, _>("role").ok(),
                "capabilities": auth.role.capabilities(),
                "created_at": u.try_get::<chrono::DateTime<Utc>, _>("created_at").ok(),
                "phone": u.try_get::<Option<String>, _>("phone").ok().flatten(),
                "preferred_language": u
                    .try_get::<Option<String>, _>("preferred_language")
                    .ok()
                    .flatten(),
                "password_change_required": password_change_required,
                "password_change_reason": password_change_reason,
                // The session reaches only the two-factor setup until a factor
                // is enrolled (mandatory for CEO, IT Admin and PM).
                "totp_enrolment_required": totp_enrolment_required,
                "has_personnel_file": has_personnel_file,
                // Patient logins: `lead` while the login reaches only requests
                // (the lead cabinet), else `patient`; null for staff. The
                // requests the login fills in (2026-10-03).
                "portal_mode": portal_mode,
                "lead_portal": lead_portal,
                "patients": patients,
                // Minutes without input before the browser signs out (CEO
                // setting, 0 = off); every signed-in role reads it here.
                "idle_logout_minutes": settings.idle_logout_minutes,
                // Off until the LiveKit server is configured; no call button then.
                "video_calls_enabled": state.video.is_some(),
            }))
            .into_response()
        }

        Ok(None) => {
            tracing::warn!(user_id = %auth.user_id, "JWT valid but user not found or deactivated");
            (
                StatusCode::UNAUTHORIZED,
                Json(
                    serde_json::json!({ "error": "unauthorized", "message": "Account not found" }),
                ),
            )
                .into_response()
        }

        Err(e) => {
            tracing::error!(error = %e, "DB error in /me");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "internal", "message": "An internal error occurred" })),
            )
                .into_response()
        }
    }
}

#[derive(Deserialize)]
struct CreateMyPrivacyRequestRequest {
    request_type: String,
    reason: Option<String>,
}

#[derive(Deserialize, Default)]
struct ExportMyDataQuery {
    format: Option<String>,
}

async fn list_my_privacy_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_exact_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT id, request_type, source, status, reason, due_at, retention_until,
                  requested_at, reviewed_at, executed_at,
                  CASE WHEN status IN ('rejected', 'retention_hold') THEN decision_reason END
                      AS decision_reason,
                  CASE WHEN status = 'retention_hold' THEN context->>'hold_reason' END
                      AS hold_reason
           FROM patient_privacy_requests
           WHERE patient_id = $1
           ORDER BY created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "request_type": row.try_get::<String, _>("request_type").unwrap_or_default(),
                        "source": row.try_get::<String, _>("source").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "reason": row.try_get::<Option<String>, _>("reason").unwrap_or_default(),
                        "due_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "retention_until": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("retention_until").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "requested_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "reviewed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("reviewed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "executed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("executed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        // Art. 12 Abs. 4 DSGVO: why the request was refused or
                        // put on hold. The internal review note is not shown.
                        "decision_reason": row.try_get::<Option<String>, _>("decision_reason").unwrap_or_default(),
                        // `open_business`: the erasure waits for running orders
                        // and invoices, not for a retention period (QA 2026-10-12 B2-10).
                        "hold_reason": row.try_get::<Option<String>, _>("hold_reason").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my privacy requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy requests",
            )
        }
    }
}

async fn create_my_privacy_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateMyPrivacyRequestRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_exact_role(&[Role::Patient]) {
        return resp;
    }

    let request_type = match normalize_privacy_request_type(&body.request_type) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let reason = normalize_optional(body.reason.as_deref());
    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let open_request_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM patient_privacy_requests
               WHERE patient_id = $1
                 AND request_type = $2
                 AND status IN ('requested', 'retention_hold', 'approved')
           )"#,
    )
    .bind(patient_id)
    .bind(&request_type)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);

    if open_request_exists {
        return own_privacy_request_open_exists();
    }

    let due_days = load_numeric_setting(&state, "patient_erasure_due_days", 30).await;
    let due_at = Utc::now() + Duration::days(due_days.max(1));

    // Like a request staff records, it takes a snapshot of the retention of
    // the patient's medical documentation for the review.
    let request_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_privacy_requests (
                patient_id, requested_by, request_type, source, status, reason, due_at, context,
                retention_until
           ) VALUES (
                $1, $2, $3, 'patient_request', 'requested', $4, $5, $6,
                (SELECT CASE WHEN clinical_retention_until > now()
                             THEN clinical_retention_until END
                 FROM patients WHERE id = $1)
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(&request_type)
    .bind(reason.clone())
    .bind(due_at)
    .bind(serde_json::json!({
        "created_via": "patient_self_service",
    }))
    .fetch_one(&state.db)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
            return own_privacy_request_open_exists();
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, patient_id = %patient_id, "create self privacy request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create privacy request",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "privacy_request_created",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        serde_json::json!({
            "request_id": request_id,
            "request_type": request_type,
            "source": "patient_request",
            "reason": reason,
            "due_at": due_at.to_rfc3339(),
            "created_via": "patient_self_service",
        }),
    ));

    let patient_label = load_patient_label(&state, patient_id)
        .await
        .unwrap_or_else(|| "Patient".to_string());
    let notification_title = match request_type.as_str() {
        "restriction" => format!("Patient restriction request: {patient_label}"),
        "third_party_revoke" => {
            format!("Patient third-party revoke request: {patient_label}")
        }
        _ => format!("Patient GDPR request: {patient_label}"),
    };
    let notification_body = match request_type.as_str() {
        "restriction" => format!(
            "The patient submitted a processing restriction request. Due by {}.",
            crate::app_time::local(due_at).format("%Y-%m-%d")
        ),
        "third_party_revoke" => format!(
            "The patient requested revocation of third-party sharing consents. Due by {}.",
            crate::app_time::local(due_at).format("%Y-%m-%d")
        ),
        "erasure" => format!(
            "The patient submitted an erasure request. Due by {}.",
            crate::app_time::local(due_at).format("%Y-%m-%d")
        ),
        other => format!(
            "The patient submitted a data subject request ({other}). Due by {}.",
            crate::app_time::local(due_at).format("%Y-%m-%d")
        ),
    };

    // Like every portal request: the patient's managers, every CEO while the
    // patient has no manager (owner 2026-12-10).
    let recipients =
        super::portal_requests::patient_request_recipients(&state.db, patient_id, None)
            .await
            .unwrap_or_default();
    if let Ok(notification_rows) = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           SELECT recipient_id, 'privacy_request', $2, $3, 'patient', $1, $4
           FROM unnest($5::uuid[]) AS recipient_id
           RETURNING id, user_id"#,
    )
    .bind(patient_id)
    .bind(notification_title)
    .bind(notification_body)
    .bind(serde_json::json!({
        "origin": "patient_portal",
        "request_type": request_type,
        "patient_label": patient_label,
        "due_date": crate::app_time::local(due_at).format("%Y-%m-%d").to_string(),
    }))
    .bind(&recipients)
    .fetch_all(&state.db)
    .await
    {
        for notification_row in notification_rows {
            let notification_id = notification_row
                .try_get::<Uuid, _>("id")
                .unwrap_or_else(|_| Uuid::nil());
            let user_id = notification_row
                .try_get::<Uuid, _>("user_id")
                .unwrap_or_else(|_| Uuid::nil());
            if notification_id != Uuid::nil() && user_id != Uuid::nil() {
                crate::realtime::publish_notification_event(
                    &state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "patient",
                        "entity_id": patient_id,
                    }),
                )
                .await;
            }
        }
    }

    crate::realtime::publish_privacy_request_event(
        &state,
        Some(auth.user_id),
        "privacy_request.created",
        request_id,
        serde_json::json!({
            "patient_id": patient_id,
            "request_type": request_type.clone(),
            "source": "patient_request",
            "status": "requested",
            "due_at": due_at.to_rfc3339(),
        }),
    )
    .await;

    let response = serde_json::json!({
        "id": request_id,
        "request_type": request_type,
        "source": "patient_request",
        "status": "requested",
        "reason": reason,
        "due_at": due_at.to_rfc3339(),
    });

    (StatusCode::CREATED, Json(response)).into_response()
}

async fn export_my_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ExportMyDataQuery>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_exact_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let format =
        match crate::routes::admin_compliance::parse_patient_export_format(query.format.as_deref())
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    // The patient's own download: staff-only internal notes stay out (the
    // staff handler of an Art. 15 request exports them).
    match crate::routes::admin_compliance::export_patient_data_response(
        &state,
        patient_id,
        auth.user_id,
        format,
        crate::routes::admin_compliance::PatientExportAudience::PatientPortal,
    )
    .await
    {
        Ok(response) => response,
        Err(resp) => resp,
    }
}

async fn list_my_document_alerts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_exact_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    // A cabinet staff closed (owner decision 2026-11-30) says nothing about
    // the patient's document pack: the state of a patient without rules.
    match crate::routes::patient_portal_closure::gate_for(&state, patient_id).await {
        Ok(gate) if gate.is_closed() => {
            return Json(serde_json::json!({
                "configured_rule_count": 0,
                "document_pack_complete": true,
                "stored_document_pack_complete": true,
                "out_of_sync": false,
                "required_documents": [],
                "missing_documents": [],
                "missing_count": 0,
            }))
            .into_response();
        }
        Ok(_) => {}
        Err(resp) => return resp,
    }

    let summary = match load_patient_document_alerts_summary(&state, patient_id).await {
        Ok(summary) => summary,
        Err(resp) => return resp,
    };
    let visible_document_ids = match sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.id
           FROM documents d
           WHERE d.patient_id = $1
             AND d.visibility = 'patient_visible'
             AND {PORTAL_CURRENT_DOCUMENT_SQL}
             AND portal_item_visible(d.patient_id, 'document', d.id::text)
             AND EXISTS (
                 SELECT 1
                 FROM document_shares ds
                 WHERE ds.document_id = d.id
                   AND ds.shared_with_user_id = $2
                   AND ds.revoked_at IS NULL
             )"#
    )))
    .bind(patient_id)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(document_ids) => document_ids.into_iter().collect::<HashSet<_>>(),
        Err(error) => {
            tracing::error!(error = %error, user_id = %auth.user_id, patient_id = %patient_id, "load patient-visible document alert scope");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load document alerts",
            );
        }
    };
    let mut payload = patient_document_alerts_payload(&summary);
    retain_visible_document_alert_matches(&mut payload, &visible_document_ids);
    Json(payload).into_response()
}

/// Documents released to the patient. The portal gets what was published —
/// the file, its type and source, and the release and confirmation state —
/// not the staff's working data: the document's processing notes (`notes`)
/// and the name of the staff member who released it stay internal.
async fn list_my_documents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_exact_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.id, d.patient_id, d.order_id, d.appointment_id,
                  d.auto_name, d.original_filename, d.art, d.category, d.status, d.visibility,
                  d.is_medical, d.mime_type, d.file_size, d.klinik, d.ursprung,
                  d.created_at, d.updated_at,
                  ds.id AS share_id, ds.channel, ds.requires_confirmation, ds.confirmed,
                  ds.confirmed_at, ds.shared_at,
                  -- An estimate the order no longer matches is not presented
                  -- as current (QA 2026-11-11, F4): its terms changed since,
                  -- or the quote it was made for was replaced or closed.
                  COALESCE(d.generated_template_id = 'order_cost_estimate' AND (
                      document_terms_current(d.id) IS FALSE
                      OR EXISTS (
                          SELECT 1 FROM quotes q
                          WHERE q.order_id = d.order_id
                            AND q.status IN ('superseded', 'rejected', 'expired')
                            AND q.quote_number = COALESCE(
                                d.generated_bindings->>'_quote_number',
                                (SELECT original.generated_bindings->>'_quote_number'
                                 FROM documents original
                                 WHERE original.id = d.replaces_document_id)))), false) AS outdated
           FROM documents d
           JOIN LATERAL (
                SELECT id, channel, requires_confirmation, confirmed, confirmed_at, shared_at
                FROM document_shares
                WHERE document_id = d.id
                  AND shared_with_user_id = $1
                  AND revoked_at IS NULL
                ORDER BY shared_at DESC
                LIMIT 1
           ) ds ON TRUE
           WHERE d.patient_id = $2
             AND d.visibility = 'patient_visible'
             AND {PORTAL_CURRENT_DOCUMENT_SQL}
             AND portal_item_visible(d.patient_id, 'document', d.id::text)
           ORDER BY COALESCE(ds.shared_at, d.updated_at) DESC"#
    )))
    .bind(auth.user_id)
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
                        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
                        "auto_name": row.try_get::<String, _>("auto_name").unwrap_or_default(),
                        "original_filename": crate::routes::documents::display_original_filename(
                            row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
                            &row.try_get::<String, _>("auto_name").unwrap_or_default(),
                        ),
                        "art": row.try_get::<String, _>("art").unwrap_or_default(),
                        "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "visibility": row.try_get::<String, _>("visibility").unwrap_or_default(),
                        "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
                        "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
                        "file_size": row.try_get::<Option<i64>, _>("file_size").unwrap_or_default(),
                        "klinik": row.try_get::<Option<String>, _>("klinik").unwrap_or_default(),
                        "ursprung": row.try_get::<Option<String>, _>("ursprung").unwrap_or_default(),
                        "share_id": row.try_get::<Uuid, _>("share_id").unwrap_or_else(|_| Uuid::nil()),
                        "channel": row.try_get::<Option<String>, _>("channel").unwrap_or_default(),
                        "requires_confirmation": row.try_get::<bool, _>("requires_confirmation").unwrap_or(false),
                        "confirmed": row.try_get::<bool, _>("confirmed").unwrap_or(false),
                        "confirmed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("confirmed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "shared_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("shared_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "outdated": row.try_get::<bool, _>("outdated").unwrap_or(false),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my documents");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load documents")
        }
    }
}

async fn download_my_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_exact_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let row = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.id, d.auto_name, d.original_filename, d.mime_type, d.storage_key, d.file_deleted_at
           FROM documents d
           JOIN document_shares ds
             ON ds.document_id = d.id
            AND ds.shared_with_user_id = $1
            AND ds.revoked_at IS NULL
           WHERE d.id = $2
             AND d.patient_id = $3
             AND d.visibility = 'patient_visible'
             AND {PORTAL_CURRENT_DOCUMENT_SQL}
             AND portal_item_visible(d.patient_id, 'document', d.id::text)
           ORDER BY ds.shared_at DESC
           LIMIT 1"#
    )))
    .bind(auth.user_id)
    .bind(id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, document_id = %id, "load my document");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load document");
        }
    };

    let Some(storage_key) = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
    else {
        if row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
            .unwrap_or_default()
            .is_some()
        {
            return err(StatusCode::GONE, "Document file was deleted");
        }
        return err(StatusCode::NOT_FOUND, "Document file is not stored");
    };

    let mime_type = row
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let auto_name = row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "document".to_string());
    let filename = row
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default()
        .unwrap_or_else(|| auto_name.clone());

    let data = match read_document_storage_bytes(
        id,
        storage_key.as_str(),
        Some(mime_type.as_str()),
        Some(filename.as_str()),
        Some(auto_name.as_str()),
    )
    .await
    {
        Ok(data) => data,
        Err(_) => {
            return super::contracts::coded_err(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "Document file not found on disk",
            );
        }
    };

    let disposition = crate::content_disposition::attachment(
        &crate::routes::documents::display_document_file_name(&filename, &auto_name),
    );

    state.audit_sender.try_send(audit::domain_event(
        "download_document",
        Some(auth.user_id),
        "document",
        Some(id),
        serde_json::json!({
            "patient_id": patient_id,
            "channel": "patient_portal",
        }),
    ));

    match axum::response::Response::builder()
        .header("content-type", mime_type)
        .header("content-disposition", disposition)
        .header("cache-control", "private, no-store, max-age=0")
        .header("pragma", "no-cache")
        .body(Body::from(data))
    {
        Ok(response) => response.into_response(),
        Err(error) => {
            tracing::error!(error = %error, document_id = %id, "build patient document download response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build document download",
            )
        }
    }
}

async fn confirm_my_document_release(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_exact_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let updated = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE document_shares ds
           SET confirmed = true,
               confirmed_at = COALESCE(ds.confirmed_at, now())
           FROM documents d
           WHERE ds.document_id = d.id
             AND ds.document_id = $1
             AND ds.shared_with_user_id = $2
             AND ds.revoked_at IS NULL
             AND d.patient_id = $3
             AND d.visibility = 'patient_visible'
             AND {PORTAL_CURRENT_DOCUMENT_SQL}
             AND portal_item_visible(d.patient_id, 'document', d.id::text)
           RETURNING ds.id, ds.confirmed_at"#
    )))
    .bind(id)
    .bind(auth.user_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document release not found"),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, document_id = %id, "confirm my document release");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to confirm document release",
            );
        }
    };

    let share_id = updated
        .try_get::<Uuid, _>("id")
        .unwrap_or_else(|_| Uuid::nil());
    let confirmed_at = updated
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("confirmed_at")
        .unwrap_or_default()
        .map(|value| value.to_rfc3339());

    state.audit_sender.try_send(audit::domain_event(
        "confirm_document_share",
        Some(auth.user_id),
        "document",
        Some(id),
        serde_json::json!({
            "share_id": share_id,
            "source": "patient_portal",
        }),
    ));

    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        "document.confirmed",
        id,
        serde_json::json!({
            "patient_id": patient_id,
            "share_id": share_id,
            "source": "patient_portal",
        }),
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "document_id": id,
        "share_id": share_id,
        "confirmed": true,
        "confirmed_at": confirmed_at,
    }))
    .into_response()
}

pub(crate) async fn resolve_linked_patient_id(
    state: &AppState,
    auth: &AuthUser,
) -> Result<Option<Uuid>, axum::response::Response> {
    let user_id = auth.user_id;
    let today = crate::app_time::today();
    if let Some(patient_id) = auth.selected_patient_id {
        // An explicit context never falls back to another child or to email matching.
        // Request-time coming-of-age check: guardian access expires at 00:00
        // Berlin time on the 18th birthday without waiting for the hourly job (CAB-07).
        let allowed = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                 SELECT 1 FROM patient_assignments a JOIN patients p ON p.id = a.patient_id
                 WHERE a.patient_id = $1 AND a.user_id = $2 AND a.revoked_at IS NULL
                   AND p.lifecycle_status = 'active' AND p.is_active = true
                   AND NOT (a.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                            AND p.birth_date <= ($3::date - INTERVAL '18 years')::date)
             )",
        )
        .bind(patient_id)
        .bind(user_id)
        .bind(today)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %user_id, %patient_id, "validate selected patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate linked patient",
            )
        })?;
        return if allowed {
            Ok(Some(patient_id))
        } else {
            Err(err(
                StatusCode::FORBIDDEN,
                "Selected patient is not available to this account",
            ))
        };
    }
    let rows = sqlx::query(
        r#"WITH active AS (
               SELECT a.patient_id,a.source,a.assigned_at
               FROM patient_assignments a JOIN patients p ON p.id = a.patient_id
               WHERE a.user_id=$1 AND a.revoked_at IS NULL
                 AND p.lifecycle_status = 'active' AND p.is_active = true
                 AND NOT (a.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                          AND p.birth_date <= ($2::date - INTERVAL '18 years')::date)
           )
           SELECT patient_id FROM active
           WHERE source <> 'lead_guardian'
              OR NOT EXISTS(SELECT 1 FROM active WHERE source <> 'lead_guardian')
           ORDER BY assigned_at DESC LIMIT 2"#,
    )
    .bind(user_id)
    .bind(today)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "resolve self patient id");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate linked patient",
        )
    })?;

    if rows.len() > 1 {
        return Err(err(
            StatusCode::CONFLICT,
            "Patient account is linked to multiple patient records",
        ));
    }

    if let Some(row) = rows.first() {
        let patient_id = row.try_get::<Uuid, _>("patient_id").map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "decode patient_id from assignment row");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate linked patient",
            )
        })?;
        return Ok(Some(patient_id));
    }

    // Serialize the first-run fallback per user, then re-check every predicate
    // inside the same transaction. A concurrent explicit revocation must win
    // over email matching and must never be silently reactivated.
    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "begin first patient email link");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate linked patient",
        )
    })?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 4))")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "lock first patient email link");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate linked patient",
            )
        })?;

    let active_rows = sqlx::query(
        r#"WITH active AS (
               SELECT a.patient_id,a.source,a.assigned_at
               FROM patient_assignments a JOIN patients p ON p.id = a.patient_id
               WHERE a.user_id=$1 AND a.revoked_at IS NULL
                 AND p.lifecycle_status = 'active' AND p.is_active = true
                 AND NOT (a.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                          AND p.birth_date <= ($2::date - INTERVAL '18 years')::date)
           )
           SELECT patient_id FROM active
           WHERE source <> 'lead_guardian'
              OR NOT EXISTS(SELECT 1 FROM active WHERE source <> 'lead_guardian')
           ORDER BY assigned_at DESC LIMIT 2"#,
    )
    .bind(user_id)
    .bind(today)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "recheck self patient id");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate linked patient",
        )
    })?;
    if active_rows.len() > 1 {
        return Err(err(
            StatusCode::CONFLICT,
            "Patient account is linked to multiple patient records",
        ));
    }
    if let Some(row) = active_rows.first() {
        let patient_id = row.try_get::<Uuid, _>("patient_id").map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "decode rechecked patient assignment");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate linked patient",
            )
        })?;
        return Ok(Some(patient_id));
    }

    let has_assignment_history = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM patient_assignments WHERE user_id = $1)
             OR EXISTS(SELECT 1 FROM lead_portal_access WHERE user_id = $1)
             OR EXISTS(SELECT 1 FROM leads WHERE portal_user_id = $1)",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "check patient assignment history");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate linked patient",
        )
    })?;
    if has_assignment_history {
        return Ok(None);
    }

    // Auto-link fallback only for adult patients (minors must never receive
    // an own login by email match) and only with an explicit audit row (CAB-07).
    let email_rows = sqlx::query(
        r#"SELECT p.id AS patient_id, u.name AS user_name,
                  btrim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name
           FROM users u
           JOIN patients p
             ON lower(trim(p.email)) = lower(trim(u.email))
          WHERE u.id = $1
            AND u.role = 'patient'
            AND p.is_active = true
            AND p.lifecycle_status = 'active'
            AND p.email IS NOT NULL
            AND trim(p.email) <> ''
            AND (p.birth_date IS NULL
                 OR p.birth_date <= ($2::date - INTERVAL '18 years')::date)
          ORDER BY p.created_at DESC
          LIMIT 2"#,
    )
    .bind(user_id)
    .bind(today)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "resolve self patient id via email");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate linked patient",
        )
    })?;

    if email_rows.len() > 1 {
        return Err(err(
            StatusCode::CONFLICT,
            "Patient account is linked to multiple patient records",
        ));
    }

    let Some(row) = email_rows.first() else {
        return Ok(None);
    };

    let patient_id = row.try_get::<Uuid, _>("patient_id").map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "decode patient_id from email-linked row");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate linked patient",
        )
    })?;

    if patient_id.is_nil() {
        return Ok(None);
    }
    let user_name: String = row.try_get("user_name").unwrap_or_default();
    let patient_name: String = row.try_get("patient_name").unwrap_or_default();
    if !patient_name.trim().is_empty()
        && !user_name.trim().is_empty()
        && !crate::routes::lead_portal_guardians::compatible_person_name(&user_name, &patient_name)
    {
        tracing::warn!(
            user_id = %user_id,
            patient_id = %patient_id,
            "refusing email auto-link because account name does not match patient name"
        );
        return Ok(None);
    }

    let inserted = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $2)
           ON CONFLICT (patient_id, user_id) DO NOTHING
           RETURNING patient_id"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, patient_id = %patient_id, "create first patient email link");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate linked patient",
        )
    })?;

    // A concurrent explicit assignment/revocation may have won the conflict.
    // Only an active row is accepted; a revoked conflict remains revoked.
    let confirmed = if inserted.is_some() {
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "auto_link_patient_by_email",
                Some(user_id),
                "patient",
                Some(patient_id),
                serde_json::json!({ "user_id": user_id }),
            ),
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, patient_id = %patient_id, "audit first patient email link");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate linked patient",
            )
        })?;
        Some(patient_id)
    } else {
        sqlx::query_scalar::<_, Uuid>(
        r#"SELECT patient_id
           FROM patient_assignments
           WHERE user_id = $1
             AND patient_id = $2
             AND revoked_at IS NULL"#,
        )
        .bind(user_id)
        .bind(patient_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, patient_id = %patient_id, "confirm patient email link");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate linked patient",
            )
        })?
    };
    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, patient_id = %patient_id, "commit first patient email link");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate linked patient",
        )
    })?;
    Ok(confirmed)
}

pub(crate) async fn resolve_self_patient_id(
    state: &AppState,
    auth: &AuthUser,
) -> Result<Uuid, axum::response::Response> {
    match resolve_linked_patient_id(state, auth).await? {
        Some(patient_id) => Ok(patient_id),
        None => Err(err(
            StatusCode::NOT_FOUND,
            "Linked patient record not found",
        )),
    }
}

async fn load_numeric_setting(state: &AppState, key: &str, default: i64) -> i64 {
    match sqlx::query(r#"SELECT value::TEXT AS value_text FROM system_settings WHERE key = $1"#)
        .bind(key)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row
            .try_get::<String, _>("value_text")
            .ok()
            .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
            .unwrap_or(default),
        _ => default,
    }
}

async fn load_patient_label(state: &AppState, patient_id: Uuid) -> Option<String> {
    sqlx::query(
        r#"SELECT patient_id, trim(concat_ws(' ', first_name, last_name)) AS patient_name
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|row| {
        let pid = row.try_get::<String, _>("patient_id").unwrap_or_default();
        let name = row.try_get::<String, _>("patient_name").unwrap_or_default();
        if pid.is_empty() {
            name
        } else if name.is_empty() {
            pid
        } else {
            format!("{pid} · {name}")
        }
    })
}

#[allow(clippy::result_large_err)]
fn normalize_privacy_request_type(value: &str) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();

    if matches!(
        normalized.as_str(),
        "erasure"
            | "restriction"
            | "third_party_revoke"
            | "access"
            | "rectification"
            | "portability"
            | "objection"
    ) {
        Ok(normalized)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown privacy request type",
        ))
    }
}

fn normalize_optional(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error").to_lowercase(),
            "message": message,
        })),
    )
        .into_response()
}

/// The patient already has an open request of this type; the portal says so
/// in the patient's language.
fn own_privacy_request_open_exists() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "own_privacy_request_open_exists",
            "message": "An open privacy request of this type already exists",
        })),
    )
        .into_response()
}

#[cfg(test)]
mod password_change_reason_tests {
    use super::password_change_reason;

    #[test]
    fn a_new_account_is_told_to_set_its_own_password() {
        assert_eq!(password_change_reason(false, false, true), None);
        assert_eq!(password_change_reason(true, true, true), Some("initial"));
        assert_eq!(password_change_reason(true, true, false), Some("reset"));
        assert_eq!(password_change_reason(true, false, false), Some("expired"));
    }
}
