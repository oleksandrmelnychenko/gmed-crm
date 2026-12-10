use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::me::resolve_self_patient_id;
use crate::state::AppState;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/me/documents/{document_id}/translation-requests",
            post(create_my_document_translation_request),
        )
        .route(
            "/me/translation-requests",
            get(list_my_translation_requests),
        )
}

#[derive(Deserialize)]
struct CreatePortalTranslationRequest {
    requested_language: String,
    note: Option<String>,
}

async fn list_my_translation_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT dtr.id, dtr.document_id, dtr.patient_id, dtr.requested_language,
                  dtr.status, dtr.source_language, dtr.requested_by,
                  dtr.request_source, dtr.requested_at, dtr.completed_at,
                  dtr.translated_at, dtr.updated_at,
                  requester.name AS requested_by_name,
                  d.auto_name AS document_name,
                  d.original_filename,
                  d.art AS document_art,
                  d.category AS document_category
           FROM document_translation_requests dtr
           JOIN documents d ON d.id = dtr.document_id
           LEFT JOIN users requester ON requester.id = dtr.requested_by
           WHERE dtr.patient_id = $1
             AND dtr.requested_by = $2
             AND dtr.request_source = 'patient_portal'
             AND portal_item_visible(dtr.patient_id, 'document', dtr.document_id::text)
             AND (
                -- Open requests stay visible to the patient who made them even
                -- if the original document was un-shared meanwhile; the file
                -- itself is still guarded by the document endpoints.
                dtr.status IN ('pending', 'in_progress')
                OR (
                    d.visibility = 'patient_visible'
                    AND EXISTS (
                        SELECT 1
                        FROM document_shares ds
                        WHERE ds.document_id = d.id
                          AND ds.shared_with_user_id = $2
                          AND ds.revoked_at IS NULL
                    )
                )
             )
           ORDER BY dtr.requested_at DESC"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(translation_request_json)
                .collect::<Vec<serde_json::Value>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient translation requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load translation requests",
            )
        }
    }
}

async fn create_my_document_translation_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(document_id): Path<Uuid>,
    Json(body): Json<CreatePortalTranslationRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let requested_language = match normalize_language(&body.requested_language) {
        Some(value) => value,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Unknown translation target language",
            );
        }
    };
    let note = normalize_optional_text(body.note.as_deref());

    let document =
        match load_visible_patient_document(&state, patient_id, auth.user_id, document_id).await {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
            Err(resp) => return resp,
        };
    let prefilled_source_text = document
        .try_get::<Option<String>, _>("extracted_text")
        .unwrap_or_default();

    let request_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO document_translation_requests (
                document_id, patient_id, requested_language, status, requested_by,
                note, source_text, request_source
           ) VALUES (
                $1, $2, $3, 'pending', $4,
                $5, $6, 'patient_portal'
           )
           RETURNING id"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(requested_language)
    .bind(auth.user_id)
    .bind(note.as_deref())
    .bind(prefilled_source_text.as_deref())
    .fetch_one(&state.db)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if db_error.constraint() == Some("idx_document_translation_requests_active") =>
        {
            return translation_request_active_exists();
        }
        Err(e) => {
            tracing::error!(error = %e, document_id = %document_id, patient_id = %patient_id, "create patient translation request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create translation request",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "translation_requested_by_patient",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "request_id": request_id,
            "document_id": document_id,
            "requested_language": requested_language,
        }),
    ));

    // The request becomes a task of the patient's manager (owner
    // 2026-11-28): the work center shows it, not only the translation queue.
    let document_name = document
        .try_get::<Option<String>, _>("auto_name")
        .unwrap_or_default()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            document
                .try_get::<Option<String>, _>("original_filename")
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let task = match create_translation_request_task(
        &state,
        request_id,
        patient_id,
        &document_name,
        requested_language,
        auth.user_id,
    )
    .await
    {
        Ok(task) => task,
        Err(e) => {
            // The request stands; the translation queue still lists it.
            tracing::error!(error = %e, request_id = %request_id, "create the task of a patient translation request");
            None
        }
    };

    notify_assigned_staff(
        &state,
        patient_id,
        request_id,
        task.map(|(_, assigned_to)| assigned_to),
        "translation_request",
        "Patient requested document translation",
        "A patient submitted a translation request through the portal.",
    )
    .await;
    if let Some((task_id, assigned_to)) = task {
        crate::realtime::publish_task_event(
            &state,
            None,
            "task.created",
            task_id,
            json!({ "assigned_to": assigned_to, "status": "open" }),
        )
        .await;
    }

    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        "document.translation_requested",
        document_id,
        json!({
            "request_id": request_id,
            "patient_id": patient_id,
            "requested_language": requested_language,
            "request_source": "patient_portal",
        }),
    )
    .await;
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "translation_request.created",
        patient_id,
        json!({
            "request_id": request_id,
            "document_id": document_id,
        }),
    )
    .await;

    match load_translation_request(&state, request_id, auth.user_id).await {
        Ok(Some(row)) => {
            (StatusCode::CREATED, Json(translation_request_json(&row))).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Translation request not found"),
        Err(resp) => resp,
    }
}

async fn load_visible_patient_document(
    state: &AppState,
    patient_id: Uuid,
    user_id: Uuid,
    document_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.id, d.patient_id, d.auto_name, d.original_filename, d.art, d.category,
                  d.visibility, d.extracted_text
           FROM documents d
           WHERE d.id = $1
             AND d.patient_id = $2
             AND d.visibility = 'patient_visible'
             AND {}
             AND EXISTS (
                SELECT 1
                FROM document_shares ds
                WHERE ds.document_id = d.id
                  AND ds.shared_with_user_id = $3
                  AND ds.revoked_at IS NULL
             )"#,
        crate::routes::me::PORTAL_CURRENT_DOCUMENT_SQL
    )))
    .bind(document_id)
    .bind(patient_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, document_id = %document_id, patient_id = %patient_id, "load patient-visible document");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load document")
    })
}

async fn load_translation_request(
    state: &AppState,
    request_id: Uuid,
    user_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(
        r#"SELECT dtr.id, dtr.document_id, dtr.patient_id, dtr.requested_language,
                  dtr.status, dtr.source_language, dtr.requested_by,
                  dtr.request_source, dtr.requested_at, dtr.completed_at,
                  dtr.translated_at, dtr.updated_at,
                  requester.name AS requested_by_name,
                  d.auto_name AS document_name,
                  d.original_filename,
                  d.art AS document_art,
                  d.category AS document_category
           FROM document_translation_requests dtr
           JOIN documents d ON d.id = dtr.document_id
           LEFT JOIN users requester ON requester.id = dtr.requested_by
           WHERE dtr.id = $1
             AND dtr.requested_by = $2
             AND dtr.request_source = 'patient_portal'"#,
    )
    .bind(request_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "load patient translation request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load translation request",
        )
    })
}

/// The patient's translation request as the portal shows it: what was asked
/// for and how far it is. The staff's working data stays internal — the
/// request note (staff may rewrite it while processing), the extracted source
/// text, the draft translation and who translated it. A finished translation
/// reaches the patient only as a document released to the portal.
fn translation_request_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "document_id": row.try_get::<Uuid, _>("document_id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
        "requested_language": row.try_get::<String, _>("requested_language").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "source_language": row.try_get::<Option<String>, _>("source_language").unwrap_or_default(),
        "request_source": row.try_get::<String, _>("request_source").unwrap_or_else(|_| "patient_portal".to_string()),
        "requested_by": row.try_get::<Uuid, _>("requested_by").unwrap_or_else(|_| Uuid::nil()),
        "requested_by_name": row.try_get::<Option<String>, _>("requested_by_name").unwrap_or_default(),
        "requested_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "translated_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("translated_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "document_name": row.try_get::<Option<String>, _>("document_name").unwrap_or_default(),
        "original_filename": row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
        "document_art": row.try_get::<Option<String>, _>("document_art").unwrap_or_default(),
        "document_category": row.try_get::<Option<String>, _>("document_category").unwrap_or_default(),
    })
}

/// The target languages a patient may ask for in the portal (owner decision
/// 2026-11-10): the patient's own language — Russian, Ukrainian, English or
/// Spanish — and German for a document that came in another language. The
/// staff workspace accepts all of them (`documents.rs`,
/// `normalize_translation_source_language`); machine translation covers DE,
/// EN, RU and UK, a Spanish request is translated by hand.
fn normalize_language(value: &str) -> Option<&'static str> {
    match value.trim().to_lowercase().as_str() {
        "de" | "deu" | "ger" | "german" | "deutsch" => Some("de"),
        "en" | "eng" | "english" => Some("en"),
        "uk" | "ua" | "ukr" | "ukrainian" => Some("uk"),
        "ru" | "rus" | "russian" => Some("ru"),
        "es" | "spa" | "spanish" | "español" => Some("es"),
        _ => None,
    }
}

fn normalize_optional_text(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Title of the task of a portal translation request. German like the other
/// generated portal tasks; the task lists show it in the user's language.
fn translation_request_task_title(document_name: &str, language: &str) -> String {
    let language = language.to_uppercase();
    let name: String = document_name.trim().chars().take(180).collect();
    if name.is_empty() {
        format!("Übersetzung angefragt ({language})")
    } else {
        format!("Übersetzung angefragt: {name} ({language})")
    }
}

/// Creates the task of a translation request the patient sent from the
/// portal: assigned to the patient's manager (the earliest active
/// assignment), else to a CEO assigned to the patient, else to the first
/// CEO. The patient never authors an internal task,
/// so the assignee is also its author. Returns `(task id, assignee)`, or
/// `None` when nobody can be named.
async fn create_translation_request_task(
    state: &AppState,
    request_id: Uuid,
    patient_id: Uuid,
    document_name: &str,
    language: &str,
    actor: Uuid,
) -> Result<Option<(Uuid, Uuid)>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let assigned_to: Option<Uuid> = sqlx::query_scalar(
        r#"SELECT candidate.id
           FROM (
               SELECT manager.id, 0 AS priority, assignment.assigned_at AS since
               FROM patient_assignments assignment
               JOIN users manager ON manager.id = assignment.user_id
               WHERE assignment.patient_id = $1
                 AND assignment.revoked_at IS NULL
                 AND manager.is_active = true
                 AND manager.role = 'patient_manager'
               UNION ALL
               SELECT assigned_ceo.id, 1 AS priority, assignment.assigned_at AS since
               FROM patient_assignments assignment
               JOIN users assigned_ceo ON assigned_ceo.id = assignment.user_id
               WHERE assignment.patient_id = $1
                 AND assignment.revoked_at IS NULL
                 AND assigned_ceo.is_active = true
                 AND assigned_ceo.role = 'ceo'
               UNION ALL
               SELECT ceo.id, 2 AS priority, ceo.created_at AS since
               FROM users ceo
               WHERE ceo.is_active = true AND ceo.role = 'ceo'
           ) candidate
           ORDER BY candidate.priority, candidate.since, candidate.id
           LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(assigned_to) = assigned_to else {
        tracing::warn!(request_id = %request_id, "translation request task: nobody to assign");
        return Ok(None);
    };
    let title = translation_request_task_title(document_name, language);
    let description = format!(
        "Anfrage aus dem Patientenportal: Übersetzung des Dokuments ins {}.\n\nAnfrage öffnen: /documents/translation-requests",
        language.to_uppercase()
    );
    let task_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO tasks (
               title, description, assigned_to, assigned_by, patient_id,
               source_translation_request_id
           ) VALUES ($1, $2, $3, $3, $4, $5)
           RETURNING id"#,
    )
    .bind(&title)
    .bind(&description)
    .bind(assigned_to)
    .bind(patient_id)
    .bind(request_id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
           VALUES ($1, 'created', NULL, $2)"#,
    )
    .bind(task_id)
    .bind(json!({
        "assigned_to": assigned_to,
        "kind": "task",
        "status": "open",
        "task_audience": "internal",
        "patient_id": patient_id,
        "system": true,
        "source_translation_request_id": request_id,
    }))
    .execute(&mut *tx)
    .await?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "create_task",
            Some(actor),
            "task",
            Some(task_id),
            json!({
                "assigned_to": assigned_to,
                "patient_id": patient_id,
                "source_translation_request_id": request_id,
            }),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(Some((task_id, assigned_to)))
}

/// Syncs the Work Center task of a portal translation request when the request
/// is fulfilled, cancelled, or reopened. A request without a task (asked by
/// staff, or older than the tasks) changes nothing.
pub(crate) async fn close_translation_request_task(
    state: &AppState,
    request_id: Uuid,
    request_status: &str,
    actor: Uuid,
) {
    let (task_status, reopen) = match request_status {
        "completed" => ("completed", false),
        "cancelled" => ("cancelled", false),
        "pending" | "in_progress" => ("open", true),
        _ => return,
    };
    let updated = async {
        let mut tx = state.db.begin().await?;
        let row = if reopen {
            sqlx::query(
                r#"UPDATE tasks
                   SET status = $2,
                       completed_at = NULL,
                       updated_at = now()
                   WHERE source_translation_request_id = $1
                     AND deleted_at IS NULL
                     AND status IN ('completed', 'cancelled')
                   RETURNING id, assigned_to"#,
            )
            .bind(request_id)
            .bind(task_status)
            .fetch_optional(&mut *tx)
            .await?
        } else {
            sqlx::query(
                r#"UPDATE tasks
                   SET status = $2,
                       completed_at = CASE WHEN $2 = 'completed' THEN COALESCE(completed_at, now()) END,
                       updated_at = now()
                   WHERE source_translation_request_id = $1
                     AND deleted_at IS NULL
                     AND status NOT IN ('completed', 'cancelled')
                   RETURNING id, assigned_to"#,
            )
            .bind(request_id)
            .bind(task_status)
            .fetch_optional(&mut *tx)
            .await?
        };
        let Some(row) = row else {
            return Ok::<_, sqlx::Error>(None);
        };
        let task_id: Uuid = row.try_get("id")?;
        let assigned_to: Uuid = row.try_get("assigned_to")?;
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(task_id)
        .bind(actor)
        .bind(json!({
            "assigned_to": assigned_to,
            "status": task_status,
            "system": true,
            "source_translation_request_id": request_id,
        }))
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                if reopen {
                    "translation_request_task_reopened"
                } else {
                    "translation_request_task_closed"
                },
                Some(actor),
                "task",
                Some(task_id),
                json!({ "request_id": request_id, "status": task_status }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok(Some((task_id, assigned_to)))
    }
    .await;
    match updated {
        Ok(Some((task_id, assigned_to))) => {
            crate::realtime::publish_task_event(
                state,
                Some(actor),
                "task.status_changed",
                task_id,
                json!({ "assigned_to": assigned_to, "status": task_status }),
            )
            .await;
        }
        Ok(None) => {}
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "sync the task of a translation request");
        }
    }
}

async fn notify_assigned_staff(
    state: &AppState,
    patient_id: Uuid,
    request_id: Uuid,
    // The assignee of the request's task hears about it too (the CEO when
    // the patient has no manager).
    task_assignee: Option<Uuid>,
    kind: &str,
    title: &str,
    body: &str,
) {
    let candidates = match sqlx::query(
        r#"SELECT DISTINCT u.id, u.role
           FROM (
               SELECT pa.user_id
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $1
                 AND pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role IN ('patient_manager', 'ceo', 'teamlead_interpreter')
               UNION
               SELECT dtr.assigned_to
               FROM document_translation_requests dtr
               JOIN users u ON u.id = dtr.assigned_to
               WHERE dtr.id = $2
                 AND u.is_active = true
               UNION
               SELECT $3::uuid WHERE $3::uuid IS NOT NULL
               UNION
               SELECT tl.id AS user_id
               FROM users tl
               WHERE tl.is_active = true
                 AND tl.role = 'teamlead_interpreter'
               UNION
               -- A patient without a manager: every CEO hears about it.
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
             AND u.role <> 'patient'"#,
    )
    .bind(patient_id)
    .bind(request_id)
    .bind(task_assignee)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(_) => return,
    };

    let mut allowed_user_ids = Vec::with_capacity(candidates.len());
    for row in candidates {
        let Ok(user_id) = row.try_get::<Uuid, _>("id") else {
            continue;
        };
        let role_name = row.try_get::<String, _>("role").unwrap_or_default();
        let Some(role) = Role::parse(&role_name) else {
            continue;
        };
        if role != Role::Ceo
            && crate::access::staff_user_denied_patient_view(&state.db, user_id, role, patient_id)
                .await
                .unwrap_or(true)
        {
            continue;
        }
        allowed_user_ids.push(user_id);
    }
    if allowed_user_ids.is_empty() {
        return;
    }

    if let Ok(rows) = sqlx::query(
        // The bell names the patient and the language, like a service request.
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT recipient_id, $2, $3, $4, 'translation_request', $5, $6,
                  COALESCE((SELECT jsonb_build_object(
                              'patient_label',
                              concat_ws(' · ', p.patient_id,
                                        NULLIF(trim(concat_ws(' ', p.first_name, p.last_name)), '')),
                              'requested_language', dtr.requested_language)
                   FROM document_translation_requests dtr
                   JOIN patients p ON p.id = dtr.patient_id
                   WHERE dtr.id = $5), '{}'::jsonb)
           FROM unnest($1::uuid[]) AS recipient_id
           RETURNING id, user_id"#,
    )
    .bind(&allowed_user_ids)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(request_id)
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        for row in rows {
            let notification_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            let user_id = row
                .try_get::<Uuid, _>("user_id")
                .unwrap_or_else(|_| Uuid::nil());
            if notification_id != Uuid::nil() && user_id != Uuid::nil() {
                crate::realtime::publish_notification_event(
                    state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    json!({ "entity_type": "translation_request" }),
                )
                .await;
            }
        }
    }
}

/// 409 for a second open translation request of one document into the same
/// language, with a code the screens translate (QA 2026-11-12 E-5: the
/// portal showed the English server text). Staff requests (documents.rs)
/// answer the same way.
pub(crate) fn translation_request_active_exists() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "translation_request_active_exists",
            "message": "An active translation request already exists for this language",
        })),
    )
        .into_response()
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error").to_lowercase(),
            "message": message,
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::normalize_language;

    #[test]
    fn the_portal_takes_the_patients_languages_and_german() {
        for (input, code) in [
            ("ru", "ru"),
            ("UK", "uk"),
            ("ua", "uk"),
            ("en", "en"),
            ("es", "es"),
            (" Spanish ", "es"),
            ("de", "de"),
        ] {
            assert_eq!(normalize_language(input), Some(code), "{input}");
        }
        assert_eq!(normalize_language("fr"), None);
        assert_eq!(normalize_language(""), None);
    }
}
