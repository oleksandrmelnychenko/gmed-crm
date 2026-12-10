#![allow(clippy::result_large_err)]

use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::me::resolve_self_patient_id;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me/recommendations", get(list_my_recommendations))
        .route(
            "/me/recommendations/{recommendation_id}/decision",
            post(create_my_recommendation_decision),
        )
        .route(
            "/me/recommendations/{recommendation_id}/appointment-request",
            post(create_my_recommendation_appointment_request),
        )
        .route(
            "/patients/{patient_id}/recommendations",
            get(list_patient_recommendations).post(create_patient_recommendation),
        )
        .route(
            "/patients/{patient_id}/recommendations/{recommendation_id}/update",
            post(update_patient_recommendation),
        )
        .route(
            "/patients/{patient_id}/recommendations/{recommendation_id}/delete",
            post(delete_patient_recommendation),
        )
}

#[derive(Deserialize)]
struct CreateRecommendationRequest {
    title: String,
    description: Option<String>,
    recommendation_type: Option<String>,
    source_doctor_id: Option<Uuid>,
    source_appointment_id: Option<Uuid>,
    source_document_id: Option<Uuid>,
    source_order_id: Option<Uuid>,
    due_at: Option<String>,
    priority: Option<String>,
    portal_visible: Option<bool>,
    recommended_on: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    reminder_lead_days: Option<i32>,
    reminder_at: Option<String>,
    lifecycle_status: Option<String>,
    outcome_note: Option<String>,
    outcome_at: Option<String>,
    note_intern: Option<String>,
}

#[derive(Deserialize)]
struct UpdateRecommendationRequest {
    title: Option<String>,
    description: Option<String>,
    recommendation_type: Option<String>,
    source_doctor_id: Option<Uuid>,
    source_appointment_id: Option<Uuid>,
    source_document_id: Option<Uuid>,
    source_order_id: Option<Uuid>,
    /// Absent: the due date stays. `null` or an empty text: the due date is
    /// removed (the staff form sends `null` for an emptied date field).
    #[serde(default, deserialize_with = "deserialize_sent_field")]
    due_at: Option<Option<String>>,
    priority: Option<String>,
    status: Option<String>,
    portal_visible: Option<bool>,
    recommended_on: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    reminder_lead_days: Option<i32>,
    reminder_at: Option<String>,
    lifecycle_status: Option<String>,
    outcome_note: Option<String>,
    outcome_at: Option<String>,
    note_intern: Option<String>,
}

/// A field that tells "not sent" (`None`) from "sent as `null`"
/// (`Some(None)`).
fn deserialize_sent_field<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct RecommendationDecisionRequest {
    decision: String,
    note: Option<String>,
}

#[derive(Deserialize, Default)]
struct RecommendationAppointmentRequest {
    note: Option<String>,
    /// The cabinet's language (`ru`, `de`): the request text the patient
    /// re-reads in the portal is written in it. German without it.
    language: Option<String>,
}

/// The recommendation type as the portal names it, for the «specialty or
/// topic» of the visit request made from a recommendation.
fn recommendation_type_label(kind: &str, russian: bool) -> &'static str {
    match (kind, russian) {
        ("consultation", true) => "Консультация",
        ("consultation", false) => "Konsultation",
        ("lab_test", true) => "Лабораторный анализ",
        ("lab_test", false) => "Laboranalyse",
        ("imaging", true) => "Визуализация",
        ("imaging", false) => "Bildgebung",
        ("document", true) => "Документ",
        ("document", false) => "Dokument",
        ("medication_review", true) => "Проверка назначений",
        ("medication_review", false) => "Medikationsprüfung",
        ("other", true) => "Другое",
        ("other", false) => "Sonstiges",
        (_, true) => "Контрольный визит",
        (_, false) => "Kontrolltermin",
    }
}

/// Reason, notes and topic of the visit request made from a recommendation,
/// in the cabinet's language (global QA 2026-11-10: a Russian cabinet showed
/// «Empfehlung: …» and the topic «follow up»).
fn recommendation_request_texts(
    title: &str,
    recommendation_type: &str,
    note: Option<&str>,
    russian: bool,
) -> (String, String, &'static str) {
    let reason = if russian {
        format!("Рекомендация: {title}")
    } else {
        format!("Empfehlung: {title}")
    };
    let notes = match (note, russian) {
        (Some(value), true) => format!("Примечание: {value}"),
        (Some(value), false) => format!("Anmerkung: {value}"),
        (None, true) => "Создано из рекомендации в портале пациента.".to_string(),
        (None, false) => "Aus einer Empfehlung im Patientenportal erstellt.".to_string(),
    };
    (
        reason,
        notes,
        recommendation_type_label(recommendation_type, russian),
    )
}

async fn list_patient_recommendations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    // Recommendations are part of the clinical record: the CEO, the assigned
    // Patient Manager and, read-only, the CEO Assistant (reads everything,
    // QA E-41 2026-10-11). The technical admin has no patient data.
    if let Err(resp) = auth.require_any_role(&[Role::Ceo, Role::CeoAssistant, Role::PatientManager])
    {
        return resp;
    }
    if auth.role == Role::CeoAssistant {
        // The assistant reads every patient unless an explicit deny rule
        // closes this one (canonical patient check).
        match super::patients::has_patient_access(&state, &auth, patient_id).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(resp) => return resp,
        }
    } else if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }

    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&recommendation_select_sql(
        "WHERE pr.patient_id = $1",
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(recommendation_json)
                .collect::<Vec<serde_json::Value>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient recommendations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recommendations",
            )
        }
    }
}

async fn create_patient_recommendation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<CreateRecommendationRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return resp;
    }
    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id).await {
        return resp;
    }
    if let Err(resp) = ensure_patient_exists(&state, patient_id).await {
        return resp;
    }
    // Art. 18 DSGVO: a recommendation is clinical data (QA 2026-11-01).
    if let Err(resp) = super::patients::ensure_patient_processing_allows(
        &state,
        patient_id,
        "creating a recommendation",
    )
    .await
    {
        return resp;
    }

    let title = match normalize_required_text(&body.title, "Recommendation title is required") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let recommendation_type =
        match normalize_recommendation_type(body.recommendation_type.as_deref()) {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let priority = match normalize_priority(body.priority.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let due_at = match parse_due_at(body.due_at) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let description = normalize_optional_text(body.description.as_deref());
    let portal_visible = body.portal_visible.unwrap_or(true);
    let lifecycle_status = match body.lifecycle_status.as_deref() {
        Some(value) => match normalize_lifecycle_status(value) {
            Ok(value) => value,
            Err(resp) => return resp,
        },
        None => "aktiv",
    };
    // A recommendation created with a clinical outcome starts in the matching
    // status (one lifecycle, see `lifecycle_for_status`).
    let initial_status = status_for_lifecycle(lifecycle_status, "active");
    let recommended_on = match validate_optional_date(body.recommended_on.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_from = match validate_optional_date(body.valid_from.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_to = match validate_optional_date(body.valid_to.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = validate_period(valid_from.as_deref(), valid_to.as_deref()) {
        return resp;
    }
    let reminder_at = match validate_optional_date(body.reminder_at.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let outcome_at = match validate_optional_date(body.outcome_at.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let reminder_lead_days = match validate_lead_days(body.reminder_lead_days) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let outcome_note = normalize_optional_text(body.outcome_note.as_deref());
    let note_intern = normalize_optional_text(body.note_intern.as_deref());

    if let Err(resp) = validate_sources(
        &state,
        patient_id,
        body.source_doctor_id,
        body.source_appointment_id,
        body.source_document_id,
        body.source_order_id,
    )
    .await
    {
        return resp;
    }

    // The recommendation and its task (a dated instruction is tracked as a
    // task, owner 2026-11-28) are written together or not at all.
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "begin create recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create recommendation",
            );
        }
    };
    let recommendation_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_recommendations (
                patient_id, title, description, recommendation_type,
                source_doctor_id, source_appointment_id, source_document_id, source_order_id,
                due_at, priority, status, portal_visible,
                recommended_on, valid_from, valid_to, reminder_lead_days, reminder_at,
                lifecycle_status, outcome_note, outcome_at, note_intern,
                created_by, updated_by
           ) VALUES (
                $1, $2, $3, $4,
                $5, $6, $7, $8,
                $9, $10, $22, $11,
                $12, $13, $14, $15, $16,
                $17, $18, $19, $20,
                $21, $21
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(&title)
    .bind(description.as_deref())
    .bind(&recommendation_type)
    .bind(body.source_doctor_id)
    .bind(body.source_appointment_id)
    .bind(body.source_document_id)
    .bind(body.source_order_id)
    .bind(due_at)
    .bind(&priority)
    .bind(portal_visible)
    .bind(recommended_on.as_deref())
    .bind(valid_from.as_deref())
    .bind(valid_to.as_deref())
    .bind(reminder_lead_days)
    .bind(reminder_at.as_deref())
    .bind(lifecycle_status)
    .bind(outcome_note.as_deref())
    .bind(outcome_at.as_deref())
    .bind(note_intern.as_deref())
    .bind(auth.user_id)
    .bind(initial_status)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "create recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create recommendation",
            );
        }
    };
    let task_change = match apply_recommendation_task_plan(
        &mut tx,
        recommendation_id,
        recommendation_task_plan(None, (initial_status, due_at.map(crate::app_time::date_of))),
        auth.user_id,
        true,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, %recommendation_id, "create the task of a recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create recommendation",
            );
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, "commit create recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create recommendation",
        );
    }
    publish_recommendation_task_change(&state, auth.user_id, true, task_change).await;

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_created",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "recommendation_id": recommendation_id,
            "recommendation_type": recommendation_type,
            "portal_visible": portal_visible,
        }),
    ));

    // A recommendation hidden from the portal is internal; the patient is not
    // told about it.
    if portal_visible {
        notify_patient_users(
            &state,
            patient_id,
            recommendation_id,
            "recommendation",
            "New recommendation",
            &title,
            &json!({ "title": title }),
        )
        .await;
    }

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.created",
        patient_id,
        json!({
            "recommendation_id": recommendation_id,
            "portal_visible": portal_visible,
        }),
    )
    .await;

    match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => (StatusCode::CREATED, Json(recommendation_json(&row))).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => resp,
    }
}

async fn update_patient_recommendation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, recommendation_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateRecommendationRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return resp;
    }
    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id).await {
        return resp;
    }

    // Art. 18 DSGVO: a recommendation is clinical data (QA 2026-11-01).
    if let Err(resp) = super::patients::ensure_patient_processing_allows(
        &state,
        patient_id,
        "changing a recommendation",
    )
    .await
    {
        return resp;
    }

    let current = match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => return resp,
    };
    let current_patient_id = current
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    if current_patient_id != patient_id {
        return err(StatusCode::NOT_FOUND, "Recommendation not found");
    }

    if let Err(resp) = validate_sources(
        &state,
        patient_id,
        body.source_doctor_id,
        body.source_appointment_id,
        body.source_document_id,
        body.source_order_id,
    )
    .await
    {
        return resp;
    }

    let title = match body.title.as_deref() {
        Some(value) => match normalize_required_text(value, "Recommendation title is required") {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let description = body
        .description
        .as_deref()
        .map(str::trim)
        .map(|value| value.to_string());
    let recommendation_type = match body.recommendation_type.as_deref() {
        Some(_) => match normalize_recommendation_type(body.recommendation_type.as_deref()) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let priority = match body.priority.as_deref() {
        Some(_) => match normalize_priority(body.priority.as_deref()) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let status = match body.status.as_deref() {
        Some(value) => match normalize_status(value) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let lifecycle_status = match body.lifecycle_status.as_deref() {
        Some(value) => match normalize_lifecycle_status(value) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    // A sent due date replaces the stored one, also with "none"; a field
    // that was not sent keeps it.
    let current_due_at = current
        .try_get::<Option<DateTime<Utc>>, _>("due_at")
        .unwrap_or_default();
    let (due_at_sent, due_at) = match body.due_at {
        Some(value) => match parse_due_at(value) {
            Ok(value) => (true, value),
            Err(resp) => return resp,
        },
        None => (false, None),
    };
    let current_due_day = current_due_at.map(crate::app_time::date_of);
    let next_due_day = if due_at_sent {
        due_at.map(crate::app_time::date_of)
    } else {
        current_due_day
    };
    // A due date on another day is reminded again (the two due reminders).
    let due_day_changed = next_due_day != current_due_day;
    let recommended_on = match validate_optional_date(body.recommended_on.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_from = match validate_optional_date(body.valid_from.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let valid_to = match validate_optional_date(body.valid_to.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    // Either end may stay as stored: the period is checked as it will read.
    let stored_date = |column: &str| {
        current
            .try_get::<Option<String>, _>(column)
            .unwrap_or_default()
    };
    if let Err(resp) = validate_period(
        valid_from
            .clone()
            .or_else(|| stored_date("valid_from"))
            .as_deref(),
        valid_to
            .clone()
            .or_else(|| stored_date("valid_to"))
            .as_deref(),
    ) {
        return resp;
    }
    let reminder_at = match validate_optional_date(body.reminder_at.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let outcome_at = match validate_optional_date(body.outcome_at.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let reminder_lead_days = match validate_lead_days(body.reminder_lead_days) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let outcome_note = normalize_optional_text(body.outcome_note.as_deref());
    let note_intern = normalize_optional_text(body.note_intern.as_deref());
    let current_status = current.try_get::<String, _>("status").unwrap_or_default();
    let current_lifecycle = current
        .try_get::<String, _>("lifecycle_status")
        .unwrap_or_default();
    let (next_status, next_lifecycle) = match resolve_recommendation_state(
        &current_status,
        &current_lifecycle,
        status,
        lifecycle_status,
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "begin update recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update recommendation",
            );
        }
    };
    if let Err(e) = sqlx::query(
        r#"UPDATE patient_recommendations
           SET title = COALESCE($3, title),
               description = COALESCE($4, description),
               recommendation_type = COALESCE($5, recommendation_type),
               source_doctor_id = COALESCE($6, source_doctor_id),
               source_appointment_id = COALESCE($7, source_appointment_id),
               source_document_id = COALESCE($8, source_document_id),
               source_order_id = COALESCE($9, source_order_id),
               due_at = CASE WHEN $24::bool THEN $10::timestamptz ELSE due_at END,
               due_lead_reminder_sent_at = CASE
                   WHEN $25::bool THEN NULL ELSE due_lead_reminder_sent_at
               END,
               due_day_reminder_sent_at = CASE
                   WHEN $25::bool THEN NULL ELSE due_day_reminder_sent_at
               END,
               priority = COALESCE($11, priority),
               status = $12,
               portal_visible = COALESCE($13, portal_visible),
               recommended_on = COALESCE($14, recommended_on),
               valid_from = COALESCE($15, valid_from),
               valid_to = COALESCE($16, valid_to),
               reminder_lead_days = COALESCE($17, reminder_lead_days),
               reminder_at = COALESCE($18, reminder_at),
               lifecycle_status = $19,
               outcome_note = COALESCE($20, outcome_note),
               outcome_at = COALESCE($21, outcome_at),
               note_intern = COALESCE($22, note_intern),
               updated_by = $23
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(title.as_deref())
    .bind(description.as_deref())
    .bind(recommendation_type.as_deref())
    .bind(body.source_doctor_id)
    .bind(body.source_appointment_id)
    .bind(body.source_document_id)
    .bind(body.source_order_id)
    .bind(due_at)
    .bind(priority.as_deref())
    .bind(&next_status)
    .bind(body.portal_visible)
    .bind(recommended_on.as_deref())
    .bind(valid_from.as_deref())
    .bind(valid_to.as_deref())
    .bind(reminder_lead_days)
    .bind(reminder_at.as_deref())
    .bind(&next_lifecycle)
    .bind(outcome_note.as_deref())
    .bind(outcome_at.as_deref())
    .bind(note_intern.as_deref())
    .bind(auth.user_id)
    .bind(due_at_sent)
    .bind(due_day_changed)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "update recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update recommendation",
        );
    }
    // The task follows the recommendation: opened with a due date, moved
    // with it, closed when the date goes or the recommendation is no longer
    // open. A task the staff closed by hand is not opened again by a save
    // that changes neither.
    let task_change = match apply_recommendation_task_plan(
        &mut tx,
        recommendation_id,
        recommendation_task_plan(
            Some((current_status.as_str(), current_due_day)),
            (next_status.as_str(), next_due_day),
        ),
        auth.user_id,
        true,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "update the task of a recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update recommendation",
            );
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "commit update recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update recommendation",
        );
    }
    publish_recommendation_task_change(&state, auth.user_id, true, task_change).await;

    // If staff closed or hid the recommendation, cancel any linked open
    // appointment request so it cannot permanently block future requests.
    let next_portal_visible = body.portal_visible.unwrap_or_else(|| {
        current
            .try_get::<bool, _>("portal_visible")
            .unwrap_or(false)
    });
    if (matches!(
        next_status.as_str(),
        "cancelled" | "superseded" | "completed"
    ) || !next_portal_visible)
        && let Some(request_id) = current
            .try_get::<Option<Uuid>, _>("appointment_request_id")
            .unwrap_or_default()
    {
        let response = super::appointments::cancel_open_appointment_request(
            &state, &auth, request_id, None, None, false,
        )
        .await;
        if response.status().is_server_error() {
            tracing::error!(%recommendation_id, %request_id, "cancel open request of closed/hidden recommendation");
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_updated",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "recommendation_id": recommendation_id,
            "from_status": current_status,
            "status": next_status,
            "from_lifecycle_status": current_lifecycle,
            "lifecycle_status": next_lifecycle,
        }),
    ));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.updated",
        patient_id,
        json!({ "recommendation_id": recommendation_id }),
    )
    .await;

    match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => {
            // One notice per save, and only for what the patient can see
            // (owner decision 2026-11-10).
            if let Some((kind, title, body)) = patient_change_notice(&current, &row) {
                let recommendation_title = row.try_get::<String, _>("title").unwrap_or_default();
                notify_patient_users(
                    &state,
                    patient_id,
                    recommendation_id,
                    kind,
                    title,
                    body,
                    &json!({ "title": recommendation_title }),
                )
                .await;
            }
            Json(recommendation_json(&row)).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => resp,
    }
}

async fn delete_patient_recommendation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, recommendation_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return resp;
    }
    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id).await {
        return resp;
    }
    // Art. 18 DSGVO: a recommendation is clinical data (QA 2026-11-01).
    if let Err(resp) = super::patients::ensure_patient_processing_allows(
        &state,
        patient_id,
        "deleting a recommendation",
    )
    .await
    {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "begin delete recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete recommendation",
            );
        }
    };
    // The open task of the recommendation is cancelled, not deleted: it
    // stays in the task history, without the link to the removed row. A
    // recommendation of another patient is not found below, and the
    // transaction is dropped with this change.
    let task_change = match apply_recommendation_task_plan(
        &mut tx,
        recommendation_id,
        RecommendationTaskPlan::Close("cancelled"),
        auth.user_id,
        true,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "cancel the task of a deleted recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete recommendation",
            );
        }
    };
    let deleted = match sqlx::query(
        "DELETE FROM patient_recommendations WHERE id = $1 AND patient_id = $2
         RETURNING title, portal_visible, appointment_request_id",
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(deleted) => deleted,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "delete recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete recommendation",
            );
        }
    };

    let Some(deleted) = deleted else {
        return err(StatusCode::NOT_FOUND, "Recommendation not found");
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, recommendation_id = %recommendation_id, "commit delete recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete recommendation",
        );
    }
    publish_recommendation_task_change(&state, auth.user_id, true, task_change).await;
    if let Some(request_id) = deleted
        .try_get::<Option<Uuid>, _>("appointment_request_id")
        .unwrap_or_default()
    {
        let response = super::appointments::cancel_open_appointment_request(
            &state, &auth, request_id, None, None, false,
        )
        .await;
        if response.status().is_server_error() {
            tracing::error!(%recommendation_id, %request_id, "cancel open request of deleted recommendation");
        }
    }
    // A recommendation the patient saw in the portal is gone: told once.
    let portal_visible = deleted
        .try_get::<bool, _>("portal_visible")
        .unwrap_or(false);
    if portal_visible {
        let recommendation_title = deleted.try_get::<String, _>("title").unwrap_or_default();
        notify_patient_users(
            &state,
            patient_id,
            recommendation_id,
            "recommendation_withdrawn",
            "Recommendation withdrawn",
            "A recommendation was withdrawn by your care team.",
            &json!({ "title": recommendation_title }),
        )
        .await;
    }

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_deleted",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({ "recommendation_id": recommendation_id }),
    ));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.deleted",
        patient_id,
        json!({
            "recommendation_id": recommendation_id,
            "portal_visible": portal_visible,
        }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

async fn list_my_recommendations(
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

    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&recommendation_select_sql(
        "WHERE pr.patient_id = $1 AND pr.portal_visible = true \
         AND portal_item_visible(pr.patient_id, 'recommendation', pr.id::text)",
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(portal_recommendation_json)
                .collect::<Vec<serde_json::Value>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list my recommendations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recommendations",
            )
        }
    }
}

async fn create_my_recommendation_decision(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(recommendation_id): Path<Uuid>,
    Json(body): Json<RecommendationDecisionRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let decision = match normalize_patient_decision(&body.decision) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let note = normalize_optional_text(body.note.as_deref());

    let row = match load_portal_recommendation_row(&state, patient_id, recommendation_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => return resp,
    };
    let current_status = row.try_get::<String, _>("status").unwrap_or_default();
    if !matches!(current_status.as_str(), "active" | "completed" | "declined") {
        return err(
            StatusCode::CONFLICT,
            "Recommendation is not available for patient decisions",
        );
    }

    let next_status = match decision {
        "already_done" => "completed",
        "declined" => "declined",
        _ => "active",
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO patient_recommendation_decisions (
                recommendation_id, patient_id, decided_by, decision, note
           ) VALUES ($1, $2, $3, $4, $5)"#,
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(decision)
    .bind(note.as_deref())
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "insert recommendation decision");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save recommendation decision",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "begin recommendation decision");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update recommendation decision",
            );
        }
    };
    if let Err(e) = sqlx::query(
        r#"UPDATE patient_recommendations
           SET patient_decision = $2,
               decision_note = $3,
               decided_at = now(),
               status = $4,
               lifecycle_status = $7,
               updated_by = $5
           WHERE id = $1 AND patient_id = $6"#,
    )
    .bind(recommendation_id)
    .bind(decision)
    .bind(note.as_deref())
    .bind(next_status)
    .bind(auth.user_id)
    .bind(patient_id)
    .bind(lifecycle_for_status(next_status))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "update recommendation decision");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update recommendation decision",
        );
    }
    // «Schon erledigt» and a refusal close the task of a dated
    // recommendation; a patient who reopens one gets the staff a task again.
    // The patient never becomes the author of a task.
    let due_day = row
        .try_get::<Option<DateTime<Utc>>, _>("due_at")
        .unwrap_or_default()
        .map(crate::app_time::date_of);
    let task_change = match apply_recommendation_task_plan(
        &mut tx,
        recommendation_id,
        recommendation_task_plan(
            Some((current_status.as_str(), due_day)),
            (next_status, due_day),
        ),
        auth.user_id,
        false,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "update the task of a decided recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update recommendation decision",
            );
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "commit recommendation decision");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update recommendation decision",
        );
    }
    publish_recommendation_task_change(&state, auth.user_id, false, task_change).await;

    // A declined recommendation takes its visit request along: staff keep no
    // open request the patient no longer wants (QA 2026-11-01). The same for
    // «Schon erledigt»: the leftover blocked visits on other recommendations
    // (X2 bug 2). The request may be converted already or another login's: it
    // stays then.
    if matches!(decision, "declined" | "already_done")
        && let Some(request_id) = row
            .try_get::<Option<Uuid>, _>("appointment_request_id")
            .unwrap_or_default()
    {
        let response = super::appointments::cancel_open_appointment_request(
            &state,
            &auth,
            request_id,
            Some(patient_id),
            None,
            true,
        )
        .await;
        if response.status().is_server_error() {
            tracing::error!(%recommendation_id, %request_id, "withdraw the request of a closed recommendation");
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_patient_decision",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "recommendation_id": recommendation_id,
            "decision": decision,
            "status": next_status,
        }),
    ));

    notify_assigned_staff(
        &state,
        patient_id,
        recommendation_id,
        "recommendation_decision",
        "Patient decision on recommendation",
        &format!("Patient selected {decision}."),
        &json!({ "decision": decision }),
    )
    .await;

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.patient_decision",
        patient_id,
        json!({
            "recommendation_id": recommendation_id,
            "decision": decision,
            "status": next_status,
        }),
    )
    .await;

    match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => Json(portal_recommendation_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => resp,
    }
}

async fn create_my_recommendation_appointment_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(recommendation_id): Path<Uuid>,
    Json(body): Json<RecommendationAppointmentRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "begin recommendation appointment request tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment request",
            );
        }
    };
    let locked = match sqlx::query(
        r#"SELECT pr.status, pr.patient_decision, pr.appointment_request_id,
                  pr.title, pr.recommendation_type, pr.source_doctor_id, pr.source_order_id,
                  request.status AS appointment_request_status
           FROM patient_recommendations pr
           LEFT JOIN patient_appointment_requests request ON request.id = pr.appointment_request_id
           WHERE pr.id = $1 AND pr.patient_id = $2 AND pr.portal_visible = true
           FOR UPDATE OF pr"#,
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "lock portal recommendation for request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recommendation",
            );
        }
    };
    let rec_status = locked.try_get::<String, _>("status").unwrap_or_default();
    if rec_status != "active" {
        return err(
            StatusCode::CONFLICT,
            "Only an active recommendation can be scheduled",
        );
    }
    let current_decision = locked
        .try_get::<Option<String>, _>("patient_decision")
        .unwrap_or_default();
    if matches!(
        current_decision.as_deref(),
        Some("declined" | "already_done")
    ) {
        return err(
            StatusCode::CONFLICT,
            "Cannot create an appointment request for a declined or completed recommendation",
        );
    }
    // A withdrawn or refused request is no request: the card kept «Terminanfrage
    // erstellt» and the visit could not be asked for again (QA 2026-11-01, Y3 BUG-7).
    let request_closed = matches!(
        locked
            .try_get::<Option<String>, _>("appointment_request_status")
            .unwrap_or_default()
            .as_deref(),
        Some("cancelled" | "rejected")
    );
    if locked
        .try_get::<Option<Uuid>, _>("appointment_request_id")
        .unwrap_or_default()
        .is_some()
        && !request_closed
    {
        return err(
            StatusCode::CONFLICT,
            "An appointment request already exists for this recommendation",
        );
    }

    let title = locked.try_get::<String, _>("title").unwrap_or_default();
    let recommendation_type = locked
        .try_get::<String, _>("recommendation_type")
        .unwrap_or_else(|_| "follow_up".to_string());
    let source_doctor_id = locked
        .try_get::<Option<Uuid>, _>("source_doctor_id")
        .unwrap_or_default();
    let source_order_id = locked
        .try_get::<Option<Uuid>, _>("source_order_id")
        .unwrap_or_default();
    let note = normalize_optional_text(body.note.as_deref());
    // The patient reads these in the portal (QA 2026-11-01, Y3 BUG-6), so they
    // follow the cabinet's language.
    let russian = body
        .language
        .as_deref()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("ru"));
    let (request_reason, request_notes, request_topic) =
        recommendation_request_texts(&title, &recommendation_type, note.as_deref(), russian);

    let request_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_appointment_requests (
                patient_id, requested_by, order_id, appointment_type, care_path_kind,
                requested_provider_id, requested_doctor_id, specialty, reason, notes
           ) VALUES (
                $1, $2, $3, 'medical', 'followup',
                (SELECT provider_id FROM provider_doctors WHERE id = $4),
                $4, $5, $6, $7
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(source_order_id)
    .bind(source_doctor_id)
    .bind(request_topic)
    .bind(&request_reason)
    .bind(&request_notes)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        // At most one open request per patient, requester, type and care path.
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            // The code carries the portal's own text (X2 bug 3).
            return super::appointments::coded_err(
                StatusCode::CONFLICT,
                "appointment_request_open_exists",
                "An open appointment request of this kind already exists",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, recommendation_id = %recommendation_id, "create appointment request from recommendation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment request",
            );
        }
    };

    if let Err(e) = sqlx::query(
        r#"UPDATE patient_recommendations
           SET patient_decision = 'schedule',
               decision_note = COALESCE($3, decision_note),
               decided_at = now(),
               appointment_request_id = $2,
               updated_by = $4
           WHERE id = $1 AND patient_id = $5"#,
    )
    .bind(recommendation_id)
    .bind(request_id)
    .bind(note.as_deref())
    .bind(auth.user_id)
    .bind(patient_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, request_id = %request_id, "link appointment request to recommendation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link appointment request",
        );
    }

    if let Err(e) = sqlx::query(
        r#"INSERT INTO patient_recommendation_decisions (
                recommendation_id, patient_id, decided_by, decision, note
           ) VALUES ($1, $2, $3, 'schedule', $4)"#,
    )
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(note.as_deref())
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "log recommendation schedule decision");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record recommendation decision",
        );
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "commit recommendation appointment request");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment request",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "recommendation_appointment_requested",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "recommendation_id": recommendation_id,
            "appointment_request_id": request_id,
        }),
    ));

    notify_assigned_staff(
        &state,
        patient_id,
        recommendation_id,
        "recommendation_appointment_request",
        "Patient requested appointment",
        &format!("Appointment requested for recommendation: {title}"),
        &json!({ "title": title }),
    )
    .await;

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "recommendation.appointment_requested",
        patient_id,
        json!({
            "recommendation_id": recommendation_id,
            "appointment_request_id": request_id,
        }),
    )
    .await;
    crate::realtime::publish_appointment_request_event(
        &state,
        Some(auth.user_id),
        "appointment_request.created",
        request_id,
        patient_id,
        Some(auth.user_id),
        json!({
            "source": "recommendation",
            "recommendation_id": recommendation_id,
        }),
    )
    .await;

    match load_recommendation_row(&state, recommendation_id).await {
        Ok(Some(row)) => Json(portal_recommendation_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Recommendation not found"),
        Err(resp) => resp,
    }
}

async fn ensure_patient_exists(
    state: &AppState,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1 AND is_active = true)",
    )
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "validate patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient",
        )
    })?;

    if exists {
        Ok(())
    } else {
        Err(err(StatusCode::NOT_FOUND, "Patient not found"))
    }
}

async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    super::patients::ensure_assigned_patient_access(state, auth, patient_id).await
}

/// [`ensure_patient_access`] for a write: an explicit deny of editing the
/// patient refuses it as well.
async fn ensure_patient_change_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    ensure_patient_access(state, auth, patient_id).await?;
    if super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, true).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

async fn validate_sources(
    state: &AppState,
    patient_id: Uuid,
    source_doctor_id: Option<Uuid>,
    source_appointment_id: Option<Uuid>,
    source_document_id: Option<Uuid>,
    source_order_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    if let Some(order_id) = source_order_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM orders WHERE id = $1 AND patient_id = $2)",
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Source order does not belong to patient",
            ));
        }
    }

    if let Some(appointment_id) = source_appointment_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM appointments WHERE id = $1 AND patient_id = $2)",
        )
        .bind(appointment_id)
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Source appointment does not belong to patient",
            ));
        }
    }

    if let Some(document_id) = source_document_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE id = $1 AND patient_id = $2)",
        )
        .bind(document_id)
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Source document does not belong to patient",
            ));
        }
    }

    if let Some(doctor_id) = source_doctor_id {
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM provider_doctors WHERE id = $1)",
        )
        .bind(doctor_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !exists {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown doctor"));
        }
    }

    Ok(())
}

fn recommendation_select_sql(where_clause: &str) -> String {
    format!(
        r#"SELECT pr.id, pr.patient_id, pr.title, pr.description, pr.recommendation_type,
                  pr.source_doctor_id, pr.source_appointment_id, pr.source_document_id,
                  pr.source_order_id,
                  pr.due_at, pr.priority, pr.status, pr.portal_visible,
                  pr.recommended_on, pr.valid_from, pr.valid_to,
                  pr.reminder_lead_days, pr.reminder_at,
                  pr.lifecycle_status, pr.outcome_note, pr.outcome_at, pr.note_intern,
                  pr.patient_decision, pr.decision_note, pr.decided_at,
                  pr.appointment_request_id, pr.created_by, pr.updated_by,
                  pr.created_at, pr.updated_at,
                  doctor.name AS source_doctor_name,
                  doctor.title AS source_doctor_title,
                  doctor.fachbereich AS source_doctor_fachbereich,
                  creator.name AS created_by_name,
                  updater.name AS updated_by_name,
                  appointment.title AS source_appointment_title,
                  (appointment.portal_released_at IS NOT NULL) AS source_appointment_released,
                  appointment.status AS source_appointment_status,
                  appointment.date AS source_appointment_date,
                  appointment.end_date AS source_appointment_end_date,
                  COALESCE(document.original_filename, document.auto_name) AS source_document_name,
                  (document.visibility = 'patient_visible' AND document.status <> 'archived') AS source_document_portal_visible,
                  source_order.order_number AS source_order_number,
                  request.status AS appointment_request_status
           FROM patient_recommendations pr
           LEFT JOIN provider_doctors doctor ON doctor.id = pr.source_doctor_id
           LEFT JOIN users creator ON creator.id = pr.created_by
           LEFT JOIN users updater ON updater.id = pr.updated_by
           LEFT JOIN appointments appointment ON appointment.id = pr.source_appointment_id
           LEFT JOIN documents document ON document.id = pr.source_document_id
           LEFT JOIN orders source_order ON source_order.id = pr.source_order_id
           LEFT JOIN patient_appointment_requests request ON request.id = pr.appointment_request_id
           {where_clause}
           ORDER BY CASE pr.status WHEN 'active' THEN 0 ELSE 1 END,
                    pr.due_at NULLS LAST,
                    pr.created_at DESC"#
    )
}

async fn load_recommendation_row(
    state: &AppState,
    recommendation_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(sqlx::AssertSqlSafe::<&str>(&recommendation_select_sql(
        "WHERE pr.id = $1",
    )))
    .bind(recommendation_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "load recommendation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load recommendation",
        )
    })
}

async fn load_portal_recommendation_row(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(sqlx::AssertSqlSafe::<&str>(&recommendation_select_sql(
        "WHERE pr.id = $1 AND pr.patient_id = $2 AND pr.portal_visible = true",
    )))
    .bind(recommendation_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, recommendation_id = %recommendation_id, "load portal recommendation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load recommendation",
        )
    })
}

/// What a staff save means for the patient's portal, as the notice to send
/// (`kind`, English fallback title and body), or `None` when the patient sees
/// no difference: an internal note, the outcome tracking, the priority or a
/// change to a recommendation that is not in the portal.
fn patient_change_notice(
    before: &sqlx::postgres::PgRow,
    after: &sqlx::postgres::PgRow,
) -> Option<(&'static str, &'static str, &'static str)> {
    const WITHDRAWN: (&str, &str, &str) = (
        "recommendation_withdrawn",
        "Recommendation withdrawn",
        "A recommendation was withdrawn by your care team.",
    );
    let visible =
        |row: &sqlx::postgres::PgRow| row.try_get::<bool, _>("portal_visible").unwrap_or(false);
    let status =
        |row: &sqlx::postgres::PgRow| row.try_get::<String, _>("status").unwrap_or_default();
    let text = |row: &sqlx::postgres::PgRow, column: &str| {
        row.try_get::<Option<String>, _>(column).unwrap_or_default()
    };
    let due = |row: &sqlx::postgres::PgRow| {
        row.try_get::<Option<DateTime<Utc>>, _>("due_at")
            .unwrap_or_default()
    };

    match (visible(before), visible(after)) {
        (false, false) => None,
        (false, true) => Some((
            "recommendation",
            "New recommendation",
            "A recommendation is available in your portal.",
        )),
        (true, false) => Some(WITHDRAWN),
        (true, true) => {
            let now = status(after);
            if matches!(now.as_str(), "cancelled" | "superseded") && status(before) != now {
                return Some(WITHDRAWN);
            }
            let changed = [
                "title",
                "description",
                "recommendation_type",
                "valid_from",
                "valid_to",
            ]
            .iter()
            .any(|column| text(before, column) != text(after, column))
                || due(before) != due(after);
            changed.then_some((
                "recommendation_updated",
                "Recommendation changed",
                "Your care team changed a recommendation.",
            ))
        }
    }
}

/// Staff-only fields of a recommendation: the internal note, the staff's
/// outcome tracking (lifecycle status, outcome note and date) and who on the
/// staff created or last changed it.
const STAFF_ONLY_RECOMMENDATION_KEYS: [&str; 8] = [
    "note_intern",
    "lifecycle_status",
    "outcome_note",
    "outcome_at",
    "created_by",
    "created_by_name",
    "updated_by",
    "updated_by_name",
];

/// A recommendation published to the patient portal: what the patient is
/// asked to do and their own decision, without the staff-only fields.
fn portal_recommendation_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let mut value = recommendation_json(row);
    if let Some(map) = value.as_object_mut() {
        for key in STAFF_ONLY_RECOMMENDATION_KEYS {
            map.remove(key);
        }
        // A source visit the patient cannot see yet stays unnamed until the
        // plan is released (owner decision 2026-11-02), and a doctor's name
        // stays hidden until a linked visit has taken place (owner 2026-11-28).
        let has_source_appointment = row
            .try_get::<Option<Uuid>, _>("source_appointment_id")
            .unwrap_or_default()
            .is_some();
        let source_released = row
            .try_get::<Option<bool>, _>("source_appointment_released")
            .unwrap_or_default()
            .unwrap_or(false);
        let source_visit_took_place = if has_source_appointment {
            let status = row
                .try_get::<Option<String>, _>("source_appointment_status")
                .unwrap_or_default()
                .unwrap_or_default();
            let last_day = row
                .try_get::<Option<chrono::NaiveDate>, _>("source_appointment_date")
                .unwrap_or_default()
                .map(|date| {
                    let end = row
                        .try_get::<Option<chrono::NaiveDate>, _>("source_appointment_end_date")
                        .unwrap_or_default();
                    end.filter(|e| *e >= date).unwrap_or(date)
                });
            status == "completed" || last_day.is_some_and(|day| day < crate::app_time::today())
        } else {
            true
        };
        if !source_released {
            map.insert("source_appointment_id".to_string(), serde_json::Value::Null);
            map.insert(
                "source_appointment_title".to_string(),
                serde_json::Value::Null,
            );
        }
        if has_source_appointment && (!source_released || !source_visit_took_place) {
            map.insert("source_doctor_id".to_string(), serde_json::Value::Null);
            map.insert("source_doctor_name".to_string(), serde_json::Value::Null);
            map.insert("source_doctor_title".to_string(), serde_json::Value::Null);
            map.insert(
                "source_doctor_fachbereich".to_string(),
                serde_json::Value::Null,
            );
        }
        let source_document_visible = row
            .try_get::<Option<bool>, _>("source_document_portal_visible")
            .unwrap_or_default()
            .unwrap_or(false);
        if !source_document_visible {
            map.insert("source_document_id".to_string(), serde_json::Value::Null);
            map.insert("source_document_name".to_string(), serde_json::Value::Null);
        }
    }
    value
}

fn recommendation_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    json!({
        "recommendation_id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
        "title": row.try_get::<String, _>("title").unwrap_or_default(),
        "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
        "recommendation_type": row.try_get::<String, _>("recommendation_type").unwrap_or_default(),
        "source_doctor_id": row.try_get::<Option<Uuid>, _>("source_doctor_id").unwrap_or_default(),
        "source_doctor_name": row.try_get::<Option<String>, _>("source_doctor_name").unwrap_or_default(),
        "source_doctor_title": row.try_get::<Option<String>, _>("source_doctor_title").unwrap_or_default(),
        "source_doctor_fachbereich": row.try_get::<Option<String>, _>("source_doctor_fachbereich").unwrap_or_default(),
        "source_appointment_id": row.try_get::<Option<Uuid>, _>("source_appointment_id").unwrap_or_default(),
        "source_appointment_title": row.try_get::<Option<String>, _>("source_appointment_title").unwrap_or_default(),
        "source_document_id": row.try_get::<Option<Uuid>, _>("source_document_id").unwrap_or_default(),
        "source_document_name": row.try_get::<Option<String>, _>("source_document_name").unwrap_or_default(),
        "source_order_id": row.try_get::<Option<Uuid>, _>("source_order_id").unwrap_or_default(),
        "source_order_number": row.try_get::<Option<String>, _>("source_order_number").unwrap_or_default(),
        "due_at": row.try_get::<Option<DateTime<Utc>>, _>("due_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "priority": row.try_get::<String, _>("priority").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(false),
        "recommended_on": row.try_get::<Option<String>, _>("recommended_on").unwrap_or_default(),
        "valid_from": row.try_get::<Option<String>, _>("valid_from").unwrap_or_default(),
        "valid_to": row.try_get::<Option<String>, _>("valid_to").unwrap_or_default(),
        "reminder_lead_days": row.try_get::<Option<i32>, _>("reminder_lead_days").unwrap_or_default(),
        "reminder_at": row.try_get::<Option<String>, _>("reminder_at").unwrap_or_default(),
        "lifecycle_status": match row.try_get::<String, _>("lifecycle_status").unwrap_or_default().as_str() {
            "erfolg" => "erfolg",
            "nicht_erfolgt" => "nicht_erfolgt",
            "unbekannt" => "unbekannt",
            _ => "aktiv",
        },
        "outcome_note": row.try_get::<Option<String>, _>("outcome_note").unwrap_or_default(),
        "outcome_at": row.try_get::<Option<String>, _>("outcome_at").unwrap_or_default(),
        "note_intern": row.try_get::<Option<String>, _>("note_intern").unwrap_or_default(),
        "patient_decision": row.try_get::<Option<String>, _>("patient_decision").unwrap_or_default(),
        "decision_note": row.try_get::<Option<String>, _>("decision_note").unwrap_or_default(),
        "decided_at": row.try_get::<Option<DateTime<Utc>>, _>("decided_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "appointment_request_id": row.try_get::<Option<Uuid>, _>("appointment_request_id").unwrap_or_default(),
        "appointment_request_status": row.try_get::<Option<String>, _>("appointment_request_status").unwrap_or_default(),
        "created_by": row.try_get::<Option<Uuid>, _>("created_by").unwrap_or_default(),
        "created_by_name": row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default(),
        "updated_by": row.try_get::<Option<Uuid>, _>("updated_by").unwrap_or_default(),
        "updated_by_name": row.try_get::<Option<String>, _>("updated_by_name").unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

fn normalize_required_text(value: &str, message: &str) -> Result<String, axum::response::Response> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, message))
    } else {
        Ok(trimmed.to_string())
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

/// Optional date field stored as TEXT: trims, treats empty as NULL, and rejects
/// anything that is not a plain `YYYY-MM-DD` calendar date.
fn validate_optional_date(value: Option<&str>) -> Result<Option<String>, axum::response::Response> {
    let Some(raw) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let bytes = raw.as_bytes();
    let well_formed = raw.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && raw
            .char_indices()
            .all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() })
        // Reject shape-valid but impossible calendar dates (e.g. 2025-13-99).
        && chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").is_ok();
    if well_formed {
        Ok(Some(raw.to_string()))
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid date, expected YYYY-MM-DD",
        ))
    }
}

/// Reminder lead time in days must be a sane non-negative span.
/// Dates are validated ISO strings, so they compare as text (QA 2026-11-01).
fn validate_period(
    valid_from: Option<&str>,
    valid_to: Option<&str>,
) -> Result<(), axum::response::Response> {
    match (valid_from, valid_to) {
        (Some(from), Some(to)) if to < from => Err(super::appointments::coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recommendation_period_inverted",
            "The end of the validity period lies before its start",
        )),
        _ => Ok(()),
    }
}

fn validate_lead_days(value: Option<i32>) -> Result<Option<i32>, axum::response::Response> {
    match value {
        Some(v) if !(0..=365).contains(&v) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reminder_lead_days must be between 0 and 365",
        )),
        other => Ok(other),
    }
}

fn normalize_recommendation_type(value: Option<&str>) -> Result<String, axum::response::Response> {
    let normalized = value.unwrap_or("follow_up").trim().to_lowercase();
    if matches!(
        normalized.as_str(),
        "follow_up"
            | "consultation"
            | "lab_test"
            | "imaging"
            | "document"
            | "medication_review"
            | "other"
    ) {
        Ok(normalized)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid recommendation type",
        ))
    }
}

fn normalize_priority(value: Option<&str>) -> Result<String, axum::response::Response> {
    let normalized = value.unwrap_or("normal").trim().to_lowercase();
    if matches!(normalized.as_str(), "low" | "normal" | "high" | "urgent") {
        Ok(normalized)
    } else {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid priority"))
    }
}

fn normalize_status(value: &str) -> Result<&'static str, axum::response::Response> {
    match value.trim().to_lowercase().as_str() {
        "active" => Ok("active"),
        "completed" => Ok("completed"),
        "declined" => Ok("declined"),
        "cancelled" | "canceled" => Ok("cancelled"),
        "superseded" => Ok("superseded"),
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid recommendation status",
        )),
    }
}

/// `status` and `lifecycle_status` are one lifecycle (owner decision
/// 2026-09-28, enforced by `patient_recommendations_status_lifecycle_check`):
/// the clinical lifecycle that belongs to a status.
fn lifecycle_for_status(status: &str) -> &'static str {
    match status {
        "active" => "aktiv",
        "completed" => "erfolg",
        "declined" | "cancelled" => "nicht_erfolgt",
        _ => "unbekannt",
    }
}

/// The status for a clinical lifecycle chosen in the clinical tab; "not
/// done" keeps a declined or cancelled status and otherwise cancels.
fn status_for_lifecycle(lifecycle: &str, current_status: &str) -> &'static str {
    match lifecycle {
        "aktiv" => "active",
        "erfolg" => "completed",
        "nicht_erfolgt" if current_status == "declined" => "declined",
        "nicht_erfolgt" => "cancelled",
        _ => "superseded",
    }
}

/// Resolves the requested status and lifecycle against the current ones.
/// A field the client merely echoed back (unchanged) follows the one it
/// changed; two changed fields must agree (422 otherwise).
#[allow(clippy::result_large_err)]
fn resolve_recommendation_state(
    current_status: &str,
    current_lifecycle: &str,
    status: Option<&'static str>,
    lifecycle: Option<&'static str>,
) -> Result<(String, String), axum::response::Response> {
    let resolved = match (status, lifecycle) {
        (None, None) => (current_status.to_string(), current_lifecycle.to_string()),
        (Some(status), None) => (status.to_string(), lifecycle_for_status(status).to_string()),
        (None, Some(lifecycle)) if lifecycle == lifecycle_for_status(current_status) => {
            (current_status.to_string(), lifecycle.to_string())
        }
        (None, Some(lifecycle)) => (
            status_for_lifecycle(lifecycle, current_status).to_string(),
            lifecycle.to_string(),
        ),
        (Some(status), Some(lifecycle)) if lifecycle_for_status(status) == lifecycle => {
            (status.to_string(), lifecycle.to_string())
        }
        (Some(status), Some(lifecycle)) if lifecycle == current_lifecycle => {
            (status.to_string(), lifecycle_for_status(status).to_string())
        }
        (Some(status), Some(lifecycle)) if status == current_status => (
            status_for_lifecycle(lifecycle, current_status).to_string(),
            lifecycle.to_string(),
        ),
        (Some(_), Some(_)) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Recommendation status and lifecycle status do not match",
            ));
        }
    };
    Ok(resolved)
}

fn normalize_lifecycle_status(value: &str) -> Result<&'static str, axum::response::Response> {
    match value.trim().to_lowercase().as_str() {
        "aktiv" => Ok("aktiv"),
        "erfolg" => Ok("erfolg"),
        "nicht_erfolgt" => Ok("nicht_erfolgt"),
        "unbekannt" => Ok("unbekannt"),
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid lifecycle status",
        )),
    }
}

fn normalize_patient_decision(value: &str) -> Result<&'static str, axum::response::Response> {
    match value.trim().to_lowercase().as_str() {
        "schedule" | "scheduled" | "appointment" => Ok("schedule"),
        "already_done" | "done" => Ok("already_done"),
        "need_consultation" | "consultation" => Ok("need_consultation"),
        "decline" | "declined" => Ok("declined"),
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Decision must be schedule, already_done, need_consultation or decline",
        )),
    }
}

fn parse_due_at(value: Option<String>) -> Result<Option<DateTime<Utc>>, axum::response::Response> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    if let Ok(value) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(Some(value.with_timezone(&Utc)));
    }

    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let Some(naive) = date.and_hms_opt(12, 0, 0) else {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid due_at"));
        };
        return Ok(Some(crate::app_time::from_local(naive)));
    }

    Err(err(
        StatusCode::UNPROCESSABLE_ENTITY,
        "Invalid due_at (use RFC3339 or YYYY-MM-DD)",
    ))
}

/// Title and text of a patient notice about a recommendation in every
/// language of the stored patient notices; `title`/`body` are the English
/// wording, which the kinds older than 2026-11-10 keep in every language.
fn patient_notice_texts(
    kind: &str,
    title: &str,
    body: &str,
) -> (
    crate::patient_notice_language::Texts,
    crate::patient_notice_language::Texts,
) {
    use crate::patient_notice_language::Texts;
    match kind {
        "recommendation_updated" => (
            Texts::new(
                "Empfehlung geändert",
                "Рекомендация изменена",
                "Рекомендацію змінено",
                title,
            ),
            Texts::new(
                "Ihr Betreuungsteam hat eine Empfehlung geändert.",
                "Команда сопровождения изменила рекомендацию.",
                "Команда супроводу змінила рекомендацію.",
                body,
            ),
        ),
        "recommendation_withdrawn" => (
            Texts::new(
                "Empfehlung zurückgezogen",
                "Рекомендация отозвана",
                "Рекомендацію відкликано",
                title,
            ),
            Texts::new(
                "Ihr Betreuungsteam hat eine Empfehlung zurückgezogen.",
                "Команда сопровождения отозвала рекомендацию.",
                "Команда супроводу відкликала рекомендацію.",
                body,
            ),
        ),
        // The text is the due date and the recommendation's own title: the
        // same in every language.
        "recommendation_due_soon" => (
            Texts::new(
                "Empfehlung bald fällig",
                "Скоро срок рекомендации",
                "Незабаром термін рекомендації",
                "Recommendation due soon",
            ),
            Texts::same(body),
        ),
        "recommendation_due_today" => (
            Texts::new(
                "Empfehlung heute fällig",
                "Срок рекомендации сегодня",
                "Термін рекомендації сьогодні",
                "Recommendation due today",
            ),
            Texts::same(body),
        ),
        _ => (Texts::same(title), Texts::same(body)),
    }
}

/// The recommendation notices store their facts in `params` (the UI words
/// them in the viewer's language); `title`/`body` are the fallback.
async fn notify_patient_users(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
) {
    // The kinds added on 2026-11-10 are stored in the login's language
    // (`crate::patient_notice_language`); the older kinds keep their English
    // wording in every language.
    let (title_texts, body_texts) = patient_notice_texts(kind, title, body);
    let insert_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT pa.user_id, $2,
                  {title_sql},
                  {body_sql},
                  'recommendation', $5, $1, $6
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = 'patient'
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$3", "u", "pa.patient_id"),
        body_sql = crate::patient_notice_language::text_sql("$4", "u", "pa.patient_id"),
    );
    if let Ok(rows) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(patient_id)
        .bind(kind)
        .bind(title_texts.to_json())
        .bind(body_texts.to_json())
        .bind(recommendation_id)
        .bind(params.clone())
        .fetch_all(&state.db)
        .await
    {
        publish_notification_rows(state, rows).await;
    }
}

async fn notify_assigned_staff(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
) {
    notify_assigned_staff_excluding(
        state,
        patient_id,
        recommendation_id,
        kind,
        title,
        body,
        params,
        None,
        true,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn notify_assigned_staff_excluding(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
    exclude_user_id: Option<Uuid>,
    // What the patient did in the portal (a decision, an appointment request)
    // reaches every CEO while the patient has no manager, like every portal
    // request (owner 2026-12-10).
    patient_request: bool,
) {
    let mut enriched_params = params.clone();
    if let Some(obj) = enriched_params.as_object_mut() {
        obj.entry("patient_id")
            .or_insert_with(|| json!(patient_id.to_string()));
    }
    let allowed_user_ids = if patient_request {
        match super::portal_requests::patient_request_recipients(
            &state.db,
            patient_id,
            exclude_user_id,
        )
        .await
        {
            Ok(ids) => ids,
            Err(_) => return,
        }
    } else {
        match assigned_staff_recipients(state, patient_id, exclude_user_id).await {
            Some(ids) => ids,
            None => return,
        }
    };
    if allowed_user_ids.is_empty() {
        return;
    }
    insert_staff_notifications(
        state,
        patient_id,
        recommendation_id,
        kind,
        title,
        body,
        &enriched_params,
        &allowed_user_ids,
    )
    .await;
}

async fn assigned_staff_recipients(
    state: &AppState,
    patient_id: Uuid,
    exclude_user_id: Option<Uuid>,
) -> Option<Vec<Uuid>> {
    let candidates = match sqlx::query(
        r#"SELECT DISTINCT pa.user_id, u.role
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role IN ('patient_manager', 'ceo')
             AND ($2::uuid IS NULL OR pa.user_id <> $2)"#,
    )
    .bind(patient_id)
    .bind(exclude_user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(_) => return None,
    };
    let mut allowed_user_ids = Vec::with_capacity(candidates.len());
    for row in candidates {
        let Ok(user_id) = row.try_get::<Uuid, _>("user_id") else {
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
    Some(allowed_user_ids)
}

#[allow(clippy::too_many_arguments)]
async fn insert_staff_notifications(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    enriched_params: &Value,
    allowed_user_ids: &[Uuid],
) {
    if let Ok(rows) = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT recipient_id, $2, $3, $4, 'recommendation', $5, $6, $7
           FROM unnest($1::uuid[]) AS recipient_id
           RETURNING id, user_id"#,
    )
    .bind(allowed_user_ids)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(enriched_params)
    .fetch_all(&state.db)
    .await
    {
        publish_notification_rows(state, rows).await;
    }
}

async fn publish_notification_rows(state: &AppState, rows: Vec<sqlx::postgres::PgRow>) {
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
                json!({
                    "entity_type": "recommendation",
                }),
            )
            .await;
        }
    }
}

/// What a write to a recommendation means for its task (owner 2026-11-28: a
/// doctor's dated instruction is tracked under «Задачи»).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecommendationTaskPlan {
    /// The recommendation has no task and gets none.
    Keep,
    /// The recommendation needs a live task: the live one is brought up to
    /// date, without one a new task is created.
    Open,
    /// The live task follows the title and priority; a task the staff closed
    /// by hand stays closed.
    Refresh,
    /// The live task is closed with this task status.
    Close(&'static str),
}

/// A recommendation is tracked by a task while it is open and has a due day.
fn recommendation_is_tracked(status: &str, due_day: Option<NaiveDate>) -> bool {
    status == "active" && due_day.is_some()
}

/// The task plan of a write: `before` is the stored status and due day
/// (Europe/Berlin), `None` for a new recommendation; `after` what the write
/// leaves. A task is opened only by a transition (new, due date set or moved
/// to another day, open again), so re-saving an unchanged form never brings
/// back a task that was closed by hand.
fn recommendation_task_plan(
    before: Option<(&str, Option<NaiveDate>)>,
    after: (&str, Option<NaiveDate>),
) -> RecommendationTaskPlan {
    let was_tracked =
        before.is_some_and(|(status, due_day)| recommendation_is_tracked(status, due_day));
    match (was_tracked, recommendation_is_tracked(after.0, after.1)) {
        (false, false) => RecommendationTaskPlan::Keep,
        (true, false) => RecommendationTaskPlan::Close(if after.0 == "completed" {
            "completed"
        } else {
            "cancelled"
        }),
        (false, true) => RecommendationTaskPlan::Open,
        (true, true) if before.and_then(|(_, due_day)| due_day) != after.1 => {
            RecommendationTaskPlan::Open
        }
        (true, true) => RecommendationTaskPlan::Refresh,
    }
}

/// A task changed together with its recommendation, for the realtime event
/// and the assignee's notice after the commit.
struct RecommendationTaskChange {
    task_id: Uuid,
    created: bool,
    assigned_to: Uuid,
    title: String,
    status: String,
}

/// Longest task title the task API accepts.
const TASK_TITLE_MAX_CHARS: usize = 255;

/// Carries out a [`RecommendationTaskPlan`] in the transaction of the
/// recommendation write. `actor` did the write; a patient (`actor_is_staff`
/// false) is audited but never named as the author of a task or in its
/// history.
///
/// The task is an ordinary internal task of the patient (`task_scope`
/// general, `task_kind` task, `task_audience` internal): due on the
/// recommendation's due date, assigned to the patient's manager (the earliest
/// active assignment), else to the recommendation's author, else to the
/// acting staff member. It carries the recommendation's title and no
/// description, so no further clinical text enters the task list.
async fn apply_recommendation_task_plan(
    conn: &mut sqlx::PgConnection,
    recommendation_id: Uuid,
    plan: RecommendationTaskPlan,
    actor: Uuid,
    actor_is_staff: bool,
) -> Result<Option<RecommendationTaskChange>, sqlx::Error> {
    if plan == RecommendationTaskPlan::Keep {
        return Ok(None);
    }
    // The row lock serialises two writers of one recommendation, so the
    // "one live task" index is never raced.
    let Some(recommendation) = sqlx::query(
        r#"SELECT patient_id, title, due_at, priority, created_by
           FROM patient_recommendations
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(recommendation_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let patient_id: Uuid = recommendation.try_get("patient_id")?;
    let title: String = recommendation
        .try_get::<String, _>("title")?
        .chars()
        .take(TASK_TITLE_MAX_CHARS)
        .collect();
    let due_at: Option<DateTime<Utc>> = recommendation.try_get("due_at")?;
    let priority: String = recommendation.try_get("priority")?;
    let created_by: Option<Uuid> = recommendation.try_get("created_by")?;
    let event_actor = actor_is_staff.then_some(actor);

    let live = sqlx::query(
        r#"SELECT id, title, due_date, priority, status, assigned_to, task_kind
           FROM tasks
           WHERE source_recommendation_id = $1
             AND deleted_at IS NULL
             AND status NOT IN ('completed', 'cancelled')
           FOR UPDATE"#,
    )
    .bind(recommendation_id)
    .fetch_optional(&mut *conn)
    .await?;

    if let RecommendationTaskPlan::Close(status) = plan {
        let Some(task) = live else {
            return Ok(None);
        };
        let task_id: Uuid = task.try_get("id")?;
        let assigned_to: Uuid = task.try_get("assigned_to")?;
        let previous_status: String = task.try_get("status")?;
        sqlx::query(
            r#"UPDATE tasks
               SET status = $2,
                   completed_at = CASE
                       WHEN $2 = 'completed' THEN COALESCE(completed_at, now())
                       ELSE NULL
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(task_id)
        .bind(status)
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (
                   task_id, event_type, actor_id, payload
               ) VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(task_id)
        .bind(event_actor)
        .bind(json!({
            "assigned_to": assigned_to,
            "status": status,
            "previous_status": previous_status,
            "system": true,
            "source_recommendation_id": recommendation_id,
        }))
        .execute(&mut *conn)
        .await?;
        audit::write_in_transaction(
            &mut *conn,
            &audit::domain_event(
                "recommendation_task_closed",
                Some(actor),
                "task",
                Some(task_id),
                json!({
                    "recommendation_id": recommendation_id,
                    "patient_id": patient_id,
                    "status": status,
                    "previous_status": previous_status,
                }),
            ),
        )
        .await?;
        return Ok(Some(RecommendationTaskChange {
            task_id,
            created: false,
            assigned_to,
            title,
            status: status.to_string(),
        }));
    }

    // The plan says "tracked"; a row without a due date has nothing to track.
    let Some(due_at) = due_at else {
        return Ok(None);
    };

    if let Some(task) = live {
        let task_id: Uuid = task.try_get("id")?;
        let assigned_to: Uuid = task.try_get("assigned_to")?;
        let task_status: String = task.try_get("status")?;
        let task_title: String = task.try_get("title")?;
        let task_priority: String = task.try_get("priority")?;
        let task_due: Option<DateTime<Utc>> = task.try_get("due_date")?;
        // An event (a task the staff turned into a calendar entry) has no
        // due date by the schedule rule of `tasks`; only its title follows.
        let task_kind: String = task.try_get("task_kind")?;
        let is_task = task_kind == "task";
        let next_task_due = if is_task { Some(due_at) } else { task_due };
        let due_differs = next_task_due != task_due;
        if task_title == title && task_priority == priority && !due_differs {
            return Ok(None);
        }
        // A planned start on or after the new due date would break the
        // schedule rule of `tasks` (`due_date > starts_at`): it is dropped.
        sqlx::query(
            r#"UPDATE tasks
               SET title = $2,
                   priority = $3,
                   due_date = CASE
                       WHEN task_kind = 'task' THEN $4::timestamptz
                       ELSE due_date
                   END,
                   starts_at = CASE
                       WHEN task_kind = 'task' AND starts_at >= $4::timestamptz THEN NULL
                       ELSE starts_at
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(task_id)
        .bind(&title)
        .bind(&priority)
        .bind(due_at)
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (
                   task_id, event_type, actor_id, payload
               ) VALUES ($1, 'updated', $2, $3)"#,
        )
        .bind(task_id)
        .bind(event_actor)
        .bind(json!({
            "assigned_to": assigned_to,
            "previous_assigned_to": assigned_to,
            "kind": task_kind,
            "status": task_status,
            "previous_status": task_status,
            "title": title,
            "previous_title": task_title,
            "due_at": next_task_due.map(|value| value.to_rfc3339()),
            "previous_due_at": task_due.map(|value| value.to_rfc3339()),
            "priority": priority,
            "previous_priority": task_priority,
            "system": true,
            "source_recommendation_id": recommendation_id,
        }))
        .execute(&mut *conn)
        .await?;
        audit::write_in_transaction(
            &mut *conn,
            &audit::domain_event(
                "recommendation_task_updated",
                Some(actor),
                "task",
                Some(task_id),
                json!({
                    "recommendation_id": recommendation_id,
                    "patient_id": patient_id,
                    "due_date": due_at.to_rfc3339(),
                }),
            ),
        )
        .await?;
        return Ok(Some(RecommendationTaskChange {
            task_id,
            created: false,
            assigned_to,
            title,
            status: task_status,
        }));
    }

    if plan != RecommendationTaskPlan::Open {
        return Ok(None);
    }

    let assigned_to = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT candidate.user_id
           FROM (
               SELECT assignment.user_id, 0 AS pick_order, assignment.assigned_at
               FROM patient_assignments assignment
               JOIN users manager ON manager.id = assignment.user_id
               WHERE assignment.patient_id = $1
                 AND assignment.revoked_at IS NULL
                 AND manager.is_active = true
                 AND manager.role = 'patient_manager'
               UNION ALL
               SELECT author.id, 1, now()
               FROM users author
               WHERE author.id = $2
                 AND author.is_active = true
                 AND author.role <> 'patient'
               UNION ALL
               SELECT acting.id, 2, now()
               FROM users acting
               WHERE acting.id = $3
                 AND acting.is_active = true
                 AND acting.role <> 'patient'
           ) candidate
           ORDER BY candidate.pick_order, candidate.assigned_at, candidate.user_id
           LIMIT 1"#,
    )
    .bind(patient_id)
    .bind(created_by)
    .bind(event_actor)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(assigned_to) = assigned_to else {
        tracing::warn!(
            %recommendation_id,
            %patient_id,
            "no staff member to assign the task of a dated recommendation to"
        );
        return Ok(None);
    };
    let assigned_by = event_actor.or(created_by).unwrap_or(assigned_to);

    let task_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO tasks (
                title, assigned_to, assigned_by, patient_id, due_date, priority,
                source_recommendation_id
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7
           )
           RETURNING id"#,
    )
    .bind(&title)
    .bind(assigned_to)
    .bind(assigned_by)
    .bind(patient_id)
    .bind(due_at)
    .bind(&priority)
    .bind(recommendation_id)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, payload
           ) VALUES ($1, 'created', $2, $3)"#,
    )
    .bind(task_id)
    .bind(event_actor)
    .bind(json!({
        "assigned_to": assigned_to,
        "kind": "task",
        "status": "open",
        "task_audience": "internal",
        "patient_id": patient_id,
        "system": true,
        "source_recommendation_id": recommendation_id,
    }))
    .execute(&mut *conn)
    .await?;
    audit::write_in_transaction(
        &mut *conn,
        &audit::domain_event(
            "create_task",
            Some(actor),
            "task",
            Some(task_id),
            json!({
                "assigned_to": assigned_to,
                "patient_id": patient_id,
                "source_recommendation_id": recommendation_id,
            }),
        ),
    )
    .await?;

    Ok(Some(RecommendationTaskChange {
        task_id,
        created: true,
        assigned_to,
        title,
        status: "open".to_string(),
    }))
}

/// After the commit: the task lists refresh, and a new task is announced to
/// its assignee like every other task (not to the staff member who caused
/// it).
async fn publish_recommendation_task_change(
    state: &AppState,
    actor: Uuid,
    actor_is_staff: bool,
    change: Option<RecommendationTaskChange>,
) {
    let Some(change) = change else {
        return;
    };
    // Every account assigned to the patient hears this event: it names the
    // task only, never the recommendation's text, and no patient as actor.
    crate::realtime::publish_task_event(
        state,
        actor_is_staff.then_some(actor),
        if change.created {
            "task.created"
        } else {
            "task.status_changed"
        },
        change.task_id,
        json!({
            "assigned_to": change.assigned_to,
            "status": change.status,
        }),
    )
    .await;
    if change.created && (!actor_is_staff || change.assigned_to != actor) {
        super::tasks::notify_new_task_assignee(
            state,
            change.assigned_to,
            &change.title,
            change.task_id,
        )
        .await;
    }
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

/// How often the reminder scheduler scans for due Empfehlungen reminders.
/// Hourly, matching the cadence of the other background schedulers
/// (e.g. invoices::spawn_auto_dunning_scheduler). Reminders operate on
/// day-granularity dates, so a sub-hour cadence would add noise without
/// firing anything sooner.
const RECOMMENDATION_REMINDER_CHECK_INTERVAL_SECS: u64 = 60 * 60;

/// Notify a single staff user directly by `user_id`, reusing the exact
/// `user_notifications` insert + realtime publish path used elsewhere in
/// this module. Used for the recommendation's `created_by` author (a
/// `users(id)`); guarded so an inactive, reassigned, denied, or non-staff
/// account never receives clinical reminder notifications for a patient it
/// can no longer access.
#[allow(clippy::too_many_arguments)]
async fn notify_staff_user(
    state: &AppState,
    user_id: Uuid,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
) {
    let role_name = match sqlx::query_scalar::<_, String>(
        "SELECT role FROM users WHERE id = $1 AND is_active = true AND role <> 'patient'",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(role)) => role,
        _ => return,
    };
    let Some(role) = Role::parse(&role_name) else {
        return;
    };
    if !crate::access::staff_user_can_view_patient(&state.db, user_id, role, patient_id)
        .await
        .unwrap_or(false)
    {
        return;
    }
    if let Ok(rows) = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           VALUES ($1, $2, $3, $4, 'recommendation', $5, $6, $7)
           RETURNING id, user_id"#,
    )
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(params.clone())
    .fetch_all(&state.db)
    .await
    {
        publish_notification_rows(state, rows).await;
    }
}

/// One pass of the reminder scheduler: deliver every due, not-yet-sent
/// reminder exactly once. Returns the number of reminders delivered.
///
/// A reminder is due when the recommendation is still open (`status =
/// 'active'`, lifecycle `aktiv`), has not been sent yet (`reminder_sent_at IS
/// NULL`), and either its explicit `reminder_at` date has arrived or its
/// `valid_to` is within `reminder_lead_days` of today (Europe/Berlin). The
/// rows are claimed (stamped) in one statement, so parallel ticks never send
/// a reminder twice. The patient is reminded only of recommendations visible
/// in the portal. Each row is processed independently and a per-row failure
/// is logged without aborting the rest of the batch.
///
/// The same pass delivers the reminders keyed to the due date of a dated
/// recommendation ([`deliver_due_date_reminders`]).
pub async fn run_recommendation_reminder_scheduler_once(state: &AppState) -> i64 {
    let due = match sqlx::query(
        r#"UPDATE patient_recommendations
           SET reminder_sent_at = now()
           WHERE status = 'active'
             AND lifecycle_status = 'aktiv'
             AND reminder_sent_at IS NULL
             AND (
               (reminder_at IS NOT NULL
                AND reminder_at <= to_char(now() AT TIME ZONE 'Europe/Berlin', 'YYYY-MM-DD'))
               OR (valid_to IS NOT NULL AND reminder_lead_days IS NOT NULL
                   AND (valid_to::date - reminder_lead_days)
                       <= (now() AT TIME ZONE 'Europe/Berlin')::date)
             )
           RETURNING id, patient_id, title, created_by, portal_visible"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "Recommendation reminder scheduler query failed");
            return 0;
        }
    };

    let mut delivered = 0_i64;
    for row in due {
        let id = match row.try_get::<Uuid, _>("id") {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(error = %error, "Skipping recommendation reminder with unreadable id");
                continue;
            }
        };
        let patient_id = match row.try_get::<Uuid, _>("patient_id") {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    recommendation_id = %id,
                    "Skipping recommendation reminder with unreadable patient_id"
                );
                continue;
            }
        };
        let title: String = row.try_get("title").unwrap_or_default();
        let created_by: Option<Uuid> = row.try_get("created_by").ok().flatten();
        let portal_visible: bool = row.try_get("portal_visible").unwrap_or(false);

        let reminder_body = format!("Erinnerung: {title}");
        send_recommendation_reminder(
            state,
            &ReminderTarget {
                recommendation_id: id,
                patient_id,
                created_by,
                portal_visible,
            },
            "recommendation_reminder",
            "Erinnerung an Empfehlung",
            &reminder_body,
            &json!({ "title": title }),
        )
        .await;
        delivered += 1;
    }

    delivered + deliver_due_date_reminders(state).await
}

/// Whom a reminder about a recommendation goes to.
struct ReminderTarget {
    recommendation_id: Uuid,
    patient_id: Uuid,
    created_by: Option<Uuid>,
    portal_visible: bool,
}

/// One reminder to everybody who is reminded of a recommendation.
async fn send_recommendation_reminder(
    state: &AppState,
    target: &ReminderTarget,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
) {
    // (a) Patient side — the patient's linked portal users, only for a
    //     recommendation the portal shows.
    if target.portal_visible {
        notify_patient_users(
            state,
            target.patient_id,
            target.recommendation_id,
            kind,
            title,
            body,
            params,
        )
        .await;
    }

    // (b) Staff side — the author (created_by) directly, plus the
    //     patient's assigned managers/CEO. source_doctor_id references
    //     provider_doctors, which has no linked login account, so there
    //     is no staff user to resolve from it.
    let mut staff_params = params.clone();
    if let Some(obj) = staff_params.as_object_mut() {
        obj.entry("patient_id")
            .or_insert_with(|| json!(target.patient_id.to_string()));
    }
    if let Some(author) = target.created_by {
        notify_staff_user(
            state,
            author,
            target.patient_id,
            target.recommendation_id,
            kind,
            title,
            body,
            &staff_params,
        )
        .await;
    }
    notify_assigned_staff_excluding(
        state,
        target.patient_id,
        target.recommendation_id,
        kind,
        title,
        body,
        &staff_params,
        target.created_by,
        false,
    )
    .await;
}

/// Days ahead of the due day the "due soon" reminder goes out when the
/// recommendation names no lead time (`reminder_lead_days` empty or 0).
const DEFAULT_DUE_REMINDER_LEAD_DAYS: i64 = 3;

/// The "due today" reminder is still delivered this many days after the due
/// day (a scheduler that was down on the day); older due dates stay silent.
const DUE_DAY_REMINDER_CATCH_UP_DAYS: i64 = 2;

/// A reminder keyed to the due date of a recommendation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DueReminder {
    /// Ahead of the due day (`recommendation_due_soon`).
    Soon,
    /// On the due day (`recommendation_due_today`).
    Today,
}

impl DueReminder {
    fn kind(self) -> &'static str {
        match self {
            DueReminder::Soon => "recommendation_due_soon",
            DueReminder::Today => "recommendation_due_today",
        }
    }
}

/// Which due-date reminder of a recommendation is to be sent on `today`
/// (both days are Europe/Berlin calendar days), if any.
///
/// * On the due day (and up to [`DUE_DAY_REMINDER_CATCH_UP_DAYS`] later) the
///   "due today" reminder, once.
/// * Before it, from `lead_days` days ahead (3 when none are set), the "due
///   soon" reminder, once. A recommendation created inside that window is
///   reminded at the next pass.
fn due_reminder_for(
    today: NaiveDate,
    due_day: NaiveDate,
    lead_days: Option<i32>,
    soon_sent: bool,
    today_sent: bool,
) -> Option<DueReminder> {
    let days_left = (due_day - today).num_days();
    if days_left <= 0 {
        return (!today_sent && days_left >= -DUE_DAY_REMINDER_CATCH_UP_DAYS)
            .then_some(DueReminder::Today);
    }
    let lead = match lead_days {
        Some(days) if days > 0 => i64::from(days),
        _ => DEFAULT_DUE_REMINDER_LEAD_DAYS,
    };
    (!soon_sent && days_left <= lead).then_some(DueReminder::Soon)
}

/// Delivers the due-date reminders of the open dated recommendations: one
/// ahead of the due day and one on it (see [`due_reminder_for`]). Each is
/// claimed with its own "sent" mark in one statement that also re-checks the
/// due date, so parallel passes never send it twice and a due date moved in
/// between is not reminded by its old day. Returns the number delivered.
async fn deliver_due_date_reminders(state: &AppState) -> i64 {
    let candidates = match sqlx::query(
        r#"SELECT id, due_at, reminder_lead_days,
                  due_lead_reminder_sent_at IS NOT NULL AS soon_sent,
                  due_day_reminder_sent_at IS NOT NULL AS today_sent
           FROM patient_recommendations
           WHERE status = 'active'
             AND lifecycle_status = 'aktiv'
             AND due_at IS NOT NULL
             AND (due_lead_reminder_sent_at IS NULL OR due_day_reminder_sent_at IS NULL)
             AND due_at >= now() - interval '4 days'
             AND due_at <= now() + interval '367 days'
           ORDER BY due_at, id"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "Recommendation due reminder query failed");
            return 0;
        }
    };

    let today = crate::app_time::today();
    let mut delivered = 0_i64;
    for candidate in candidates {
        let (Ok(id), Ok(due_at)) = (
            candidate.try_get::<Uuid, _>("id"),
            candidate.try_get::<DateTime<Utc>, _>("due_at"),
        ) else {
            tracing::warn!("Skipping recommendation due reminder with an unreadable row");
            continue;
        };
        let due_day = crate::app_time::date_of(due_at);
        let Some(reminder) = due_reminder_for(
            today,
            due_day,
            candidate
                .try_get::<Option<i32>, _>("reminder_lead_days")
                .unwrap_or_default(),
            candidate.try_get::<bool, _>("soon_sent").unwrap_or(true),
            candidate.try_get::<bool, _>("today_sent").unwrap_or(true),
        ) else {
            continue;
        };

        // On the due day the "due soon" reminder is over as well.
        let claim_sql = match reminder {
            DueReminder::Soon => {
                r#"UPDATE patient_recommendations
                   SET due_lead_reminder_sent_at = now()
                   WHERE id = $1
                     AND status = 'active'
                     AND lifecycle_status = 'aktiv'
                     AND due_at = $2
                     AND due_lead_reminder_sent_at IS NULL
                   RETURNING patient_id, title, created_by, portal_visible"#
            }
            DueReminder::Today => {
                r#"UPDATE patient_recommendations
                   SET due_day_reminder_sent_at = now(),
                       due_lead_reminder_sent_at = COALESCE(due_lead_reminder_sent_at, now())
                   WHERE id = $1
                     AND status = 'active'
                     AND lifecycle_status = 'aktiv'
                     AND due_at = $2
                     AND due_day_reminder_sent_at IS NULL
                   RETURNING patient_id, title, created_by, portal_visible"#
            }
        };
        let claimed = match sqlx::query(claim_sql)
            .bind(id)
            .bind(due_at)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(row)) => row,
            Ok(None) => continue,
            Err(error) => {
                tracing::error!(error = %error, recommendation_id = %id, "claim recommendation due reminder");
                continue;
            }
        };
        let Ok(patient_id) = claimed.try_get::<Uuid, _>("patient_id") else {
            tracing::warn!(recommendation_id = %id, "Skipping recommendation due reminder with unreadable patient_id");
            continue;
        };
        let title: String = claimed.try_get("title").unwrap_or_default();
        // People read dates as DD.MM.YYYY; `params` keeps the ISO day for
        // the UI, which words the notice in the viewer's language.
        let due_text = due_day.format("%d.%m.%Y").to_string();
        let (fallback_title, body) = match reminder {
            DueReminder::Soon => ("Empfehlung bald fällig", format!("{due_text} · {title}")),
            DueReminder::Today => ("Empfehlung heute fällig", title.clone()),
        };
        send_recommendation_reminder(
            state,
            &ReminderTarget {
                recommendation_id: id,
                patient_id,
                created_by: claimed
                    .try_get::<Option<Uuid>, _>("created_by")
                    .ok()
                    .flatten(),
                portal_visible: claimed
                    .try_get::<bool, _>("portal_visible")
                    .unwrap_or(false),
            },
            reminder.kind(),
            fallback_title,
            &body,
            &json!({
                "title": title,
                "due_date": due_day.format("%Y-%m-%d").to_string(),
            }),
        )
        .await;
        delivered += 1;
    }

    delivered
}

/// Spawns the background scheduler that delivers Empfehlungen reminders.
/// Fail-safe by construction: a query or row error is logged and the loop
/// keeps running, so one bad tick never silences future reminders.
pub fn spawn_recommendation_reminder_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            RECOMMENDATION_REMINDER_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            let delivered = run_recommendation_reminder_scheduler_once(&state).await;
            if delivered > 0 {
                tracing::info!(
                    delivered,
                    "Recommendation reminder scheduler delivered reminders"
                );
            }
        }
    });
}

#[cfg(test)]
mod request_text_tests {
    use super::recommendation_request_texts;

    #[test]
    fn the_visit_request_of_a_recommendation_follows_the_cabinet_language() {
        assert_eq!(
            recommendation_request_texts("Контрольная ЭКГ", "follow_up", None, true),
            (
                "Рекомендация: Контрольная ЭКГ".to_string(),
                "Создано из рекомендации в портале пациента.".to_string(),
                "Контрольный визит",
            )
        );
        assert_eq!(
            recommendation_request_texts("Labor", "lab_test", Some("nüchtern"), false),
            (
                "Empfehlung: Labor".to_string(),
                "Anmerkung: nüchtern".to_string(),
                "Laboranalyse",
            )
        );
        // An unknown type reads as a follow-up visit, never as a raw code.
        assert_eq!(
            recommendation_request_texts("X", "something_new", None, false).2,
            "Kontrolltermin"
        );
    }
}

#[cfg(test)]
mod due_date_tests {
    use super::*;

    fn day(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_task_is_opened_by_a_transition_and_never_by_a_plain_save() {
        let due = Some(day("2027-02-12"));
        // New recommendation: only an open one with a due date gets a task.
        assert_eq!(
            recommendation_task_plan(None, ("active", due)),
            RecommendationTaskPlan::Open
        );
        assert_eq!(
            recommendation_task_plan(None, ("active", None)),
            RecommendationTaskPlan::Keep
        );
        assert_eq!(
            recommendation_task_plan(None, ("completed", due)),
            RecommendationTaskPlan::Keep
        );
        // A due date is set, or moved to another day.
        assert_eq!(
            recommendation_task_plan(Some(("active", None)), ("active", due)),
            RecommendationTaskPlan::Open
        );
        assert_eq!(
            recommendation_task_plan(Some(("active", due)), ("active", Some(day("2027-03-01")))),
            RecommendationTaskPlan::Open
        );
        // The form saved again without either change: the live task follows
        // the title, a task closed by hand stays closed.
        assert_eq!(
            recommendation_task_plan(Some(("active", due)), ("active", due)),
            RecommendationTaskPlan::Refresh
        );
        // Open again after an outcome.
        assert_eq!(
            recommendation_task_plan(Some(("completed", due)), ("active", due)),
            RecommendationTaskPlan::Open
        );
    }

    #[test]
    fn the_task_is_closed_with_the_due_date_or_the_recommendation() {
        let due = Some(day("2027-02-12"));
        assert_eq!(
            recommendation_task_plan(Some(("active", due)), ("completed", due)),
            RecommendationTaskPlan::Close("completed")
        );
        for status in ["declined", "cancelled", "superseded"] {
            assert_eq!(
                recommendation_task_plan(Some(("active", due)), (status, due)),
                RecommendationTaskPlan::Close("cancelled")
            );
        }
        // The due date is removed from an open recommendation.
        assert_eq!(
            recommendation_task_plan(Some(("active", due)), ("active", None)),
            RecommendationTaskPlan::Close("cancelled")
        );
        // Nothing was tracked: nothing to close.
        assert_eq!(
            recommendation_task_plan(Some(("declined", due)), ("cancelled", due)),
            RecommendationTaskPlan::Keep
        );
    }

    #[test]
    fn the_due_reminders_fire_ahead_of_the_day_and_on_it() {
        let due = day("2027-02-12");
        // Too early for the default lead of three days.
        assert_eq!(
            due_reminder_for(day("2027-02-08"), due, None, false, false),
            None
        );
        // Three days ahead by default, also for a lead of 0.
        assert_eq!(
            due_reminder_for(day("2027-02-09"), due, None, false, false),
            Some(DueReminder::Soon)
        );
        assert_eq!(
            due_reminder_for(day("2027-02-09"), due, Some(0), false, false),
            Some(DueReminder::Soon)
        );
        // The recommendation's own lead time.
        assert_eq!(
            due_reminder_for(day("2027-02-02"), due, Some(10), false, false),
            Some(DueReminder::Soon)
        );
        assert_eq!(
            due_reminder_for(day("2027-02-10"), due, Some(1), false, false),
            None
        );
        // Sent once.
        assert_eq!(
            due_reminder_for(day("2027-02-10"), due, None, true, false),
            None
        );
        // The due day itself, whether or not the early reminder went out.
        assert_eq!(
            due_reminder_for(due, due, None, false, false),
            Some(DueReminder::Today)
        );
        assert_eq!(
            due_reminder_for(due, due, None, true, false),
            Some(DueReminder::Today)
        );
        assert_eq!(due_reminder_for(due, due, None, true, true), None);
        // A missed day is caught up for two days, an old date stays silent.
        assert_eq!(
            due_reminder_for(day("2027-02-14"), due, None, false, false),
            Some(DueReminder::Today)
        );
        assert_eq!(
            due_reminder_for(day("2027-02-15"), due, None, false, false),
            None
        );
        assert_eq!(DueReminder::Soon.kind(), "recommendation_due_soon");
        assert_eq!(DueReminder::Today.kind(), "recommendation_due_today");
    }

    #[test]
    fn an_update_tells_an_absent_due_date_from_a_removed_one() {
        let absent: UpdateRecommendationRequest = serde_json::from_str("{}").unwrap();
        assert_eq!(absent.due_at, None);
        let removed: UpdateRecommendationRequest =
            serde_json::from_str(r#"{"due_at": null}"#).unwrap();
        assert_eq!(removed.due_at, Some(None));
        let moved: UpdateRecommendationRequest =
            serde_json::from_str(r#"{"due_at": "2027-02-12"}"#).unwrap();
        assert_eq!(moved.due_at, Some(Some("2027-02-12".to_string())));
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;

    fn resolve(
        current: (&str, &str),
        status: Option<&'static str>,
        lifecycle: Option<&'static str>,
    ) -> Option<(String, String)> {
        resolve_recommendation_state(current.0, current.1, status, lifecycle).ok()
    }

    fn pair(status: &str, lifecycle: &str) -> Option<(String, String)> {
        Some((status.to_string(), lifecycle.to_string()))
    }

    #[test]
    fn status_and_lifecycle_cannot_disagree() {
        let active = ("active", "aktiv");
        // The clinical tab records an outcome: the status follows.
        assert_eq!(
            resolve(active, None, Some("erfolg")),
            pair("completed", "erfolg")
        );
        assert_eq!(
            resolve(active, None, Some("nicht_erfolgt")),
            pair("cancelled", "nicht_erfolgt")
        );
        assert_eq!(
            resolve(("declined", "nicht_erfolgt"), None, Some("nicht_erfolgt")),
            pair("declined", "nicht_erfolgt")
        );
        // The staff page changes the status: the lifecycle follows, also when
        // the unchanged lifecycle is sent along.
        assert_eq!(
            resolve(active, Some("completed"), None),
            pair("completed", "erfolg")
        );
        assert_eq!(
            resolve(active, Some("superseded"), Some("aktiv")),
            pair("superseded", "unbekannt")
        );
        // An unchanged status with a new lifecycle follows the lifecycle.
        assert_eq!(
            resolve(active, Some("active"), Some("erfolg")),
            pair("completed", "erfolg")
        );
        // Two different changes that contradict each other are refused.
        assert_eq!(resolve(active, Some("declined"), Some("erfolg")), None);
        assert_eq!(resolve(active, None, None), pair("active", "aktiv"));
    }
}
