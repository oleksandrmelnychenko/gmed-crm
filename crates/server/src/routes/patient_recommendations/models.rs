use super::*;

#[derive(Deserialize)]
pub(super) struct CreateRecommendationRequest {
    pub(super) title: String,
    pub(super) description: Option<String>,
    pub(super) recommendation_type: Option<String>,
    pub(super) source_doctor_id: Option<Uuid>,
    pub(super) source_appointment_id: Option<Uuid>,
    pub(super) source_document_id: Option<Uuid>,
    pub(super) source_order_id: Option<Uuid>,
    pub(super) due_at: Option<String>,
    pub(super) priority: Option<String>,
    pub(super) portal_visible: Option<bool>,
    pub(super) recommended_on: Option<String>,
    pub(super) valid_from: Option<String>,
    pub(super) valid_to: Option<String>,
    pub(super) reminder_lead_days: Option<i32>,
    pub(super) reminder_at: Option<String>,
    pub(super) lifecycle_status: Option<String>,
    pub(super) outcome_note: Option<String>,
    pub(super) outcome_at: Option<String>,
    pub(super) note_intern: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateRecommendationRequest {
    pub(super) title: Option<String>,
    pub(super) description: Option<String>,
    pub(super) recommendation_type: Option<String>,
    pub(super) source_doctor_id: Option<Uuid>,
    pub(super) source_appointment_id: Option<Uuid>,
    pub(super) source_document_id: Option<Uuid>,
    pub(super) source_order_id: Option<Uuid>,
    #[serde(default, deserialize_with = "deserialize_sent_field")]
    pub(super) due_at: Option<Option<String>>,
    pub(super) priority: Option<String>,
    pub(super) status: Option<String>,
    pub(super) portal_visible: Option<bool>,
    pub(super) recommended_on: Option<String>,
    pub(super) valid_from: Option<String>,
    pub(super) valid_to: Option<String>,
    pub(super) reminder_lead_days: Option<i32>,
    pub(super) reminder_at: Option<String>,
    pub(super) lifecycle_status: Option<String>,
    pub(super) outcome_note: Option<String>,
    pub(super) outcome_at: Option<String>,
    pub(super) note_intern: Option<String>,
}

fn deserialize_sent_field<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
pub(super) struct RecommendationDecisionRequest {
    pub(super) decision: String,
    pub(super) note: Option<String>,
}

#[derive(Deserialize, Default)]
pub(super) struct RecommendationAppointmentRequest {
    pub(super) note: Option<String>,
    pub(super) language: Option<String>,
}

pub(super) fn recommendation_select_sql(where_clause: &str) -> String {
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

pub(super) async fn load_recommendation_row(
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

pub(super) async fn load_portal_recommendation_row(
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

pub(super) fn patient_change_notice(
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

pub(super) fn portal_recommendation_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let mut value = recommendation_json(row);
    if let Some(map) = value.as_object_mut() {
        for key in STAFF_ONLY_RECOMMENDATION_KEYS {
            map.remove(key);
        }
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

pub(super) fn recommendation_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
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

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error").to_lowercase(),
            "message": message,
        })),
    )
        .into_response()
}
