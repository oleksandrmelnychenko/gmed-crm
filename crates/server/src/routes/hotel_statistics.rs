use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, put},
};
use chrono::{NaiveDate, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{auth::middleware::AuthUser, state::AppState};

#[path = "hotel_breakfast_terms.rs"]
mod breakfast_terms;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/stats/reports/hotels", get(workspace))
        .route("/stats/reports/hotels/directory", get(directory))
        .route(
            "/stats/reports/hotels/{id}/breakfast-terms",
            get(breakfast_terms::get).put(breakfast_terms::save),
        )
        .route(
            "/stats/reports/hotels/{source}/{id}/rooms",
            put(update_rooms),
        )
        .route(
            "/stats/reports/hotels/{source}/{id}/breakfast",
            put(update_breakfast),
        )
}

#[derive(Deserialize)]
struct Period {
    from: NaiveDate,
    to: NaiveDate,
}

fn allowed(auth: &AuthUser) -> Result<(), Response> {
    auth.require_capability(Capability::HotelsView)
}

/// Room and breakfast details are changed by the roles that save the hotel
/// breakfast terms (`breakfast_terms::save`): CEO, PM and Concierge. Billing
/// and the CEO assistant read the report only (docs/architecture/hotel-statistics.md).
fn allowed_to_write(auth: &AuthUser) -> Result<(), Response> {
    auth.require_capability(Capability::HotelsEdit)
}

/// Whether an explicit rule denies the caller viewing or editing the patient
/// of a hotel booking (security review F-036). The patient is resolved as in
/// the report: the linked operational task of a concierge service decides.
/// An unknown booking is not denied here; the write itself answers 404/409.
async fn booking_patient_denied(
    state: &AppState,
    auth: &AuthUser,
    source: &str,
    id: Uuid,
) -> Result<bool, Response> {
    let patient_id = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT CASE WHEN linked.service_kind IS NULL THEN cs.patient_id ELSE linked.patient_id END
           FROM concierge_services cs
           LEFT JOIN LATERAL (
               SELECT task.* FROM tasks task
               WHERE task.concierge_service_id = cs.id AND task.deleted_at IS NULL
               ORDER BY (task.service_kind IS NOT NULL) DESC,
                        (task.task_scope = 'concierge_operational') DESC, task.created_at, task.id LIMIT 1
           ) linked ON true
           WHERE $1 = 'service' AND cs.id = $2
             AND (CASE WHEN linked.service_kind IS NULL THEN cs.patient_id ELSE linked.patient_id END) IS NOT NULL
           UNION ALL
           SELECT patient_id FROM tasks
           WHERE $1 = 'task' AND id = $2 AND patient_id IS NOT NULL
           LIMIT 1"#,
    )
    .bind(source)
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|cause| {
        tracing::error!(error = %cause, "resolve hotel booking patient");
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })?;
    match patient_id {
        Some(patient_id) => {
            crate::routes::appointments::patient_denied_by_explicit_rule(
                state, auth, patient_id, true,
            )
            .await
        }
        None => Ok(false),
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[cfg(test)]
mod hotel_access_tests {
    use super::*;

    #[test]
    fn concierge_can_access_hotel_operations() {
        let mut auth = AuthUser {
            selected_patient_id: None,
            user_id: Uuid::nil(),
            role: Role::Concierge,
            family_id: Uuid::nil(),
            access_token_jti: Uuid::nil(),
            access_token_expires_at: Utc::now(),
        };
        assert!(allowed(&auth).is_ok());
        for role in [Role::Patient, Role::Sales, Role::Interpreter] {
            auth.role = role;
            assert_eq!(allowed(&auth).unwrap_err().status(), StatusCode::FORBIDDEN);
        }
    }

    #[test]
    fn billing_and_assistant_read_but_do_not_write() {
        let mut auth = AuthUser {
            selected_patient_id: None,
            user_id: Uuid::nil(),
            role: Role::Billing,
            family_id: Uuid::nil(),
            access_token_jti: Uuid::nil(),
            access_token_expires_at: Utc::now(),
        };
        for role in [Role::Billing, Role::CeoAssistant] {
            auth.role = role;
            assert!(allowed(&auth).is_ok());
            assert_eq!(
                allowed_to_write(&auth).unwrap_err().status(),
                StatusCode::FORBIDDEN
            );
        }
        for role in [Role::Ceo, Role::PatientManager, Role::Concierge] {
            auth.role = role;
            assert!(allowed_to_write(&auth).is_ok());
        }
    }
}

async fn directory(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Response {
    if let Err(response) = allowed(&auth) {
        return response;
    }
    let scope = match crate::routes::providers::load_provider_rule_scope(
        &state,
        &auth,
        gmed_domain::access::resource_access::AccessCapability::View,
    )
    .await
    {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let result = sqlx::query_scalar::<_, Value>(include_str!("hotel_directory.sql"))
        .fetch_all(&state.db)
        .await;
    match result {
        Ok(rows) => {
            let mut visible = Vec::with_capacity(rows.len());
            for row in rows {
                let provider_id = row
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|raw| Uuid::parse_str(raw).ok());
                if let Some(pid) = provider_id {
                    match crate::routes::providers::can_access_provider_with_scope(
                        &state,
                        &auth,
                        pid,
                        "non_medical",
                        gmed_domain::access::resource_access::AccessCapability::View,
                        &scope,
                    )
                    .await
                    {
                        Ok(true) => visible.push(row),
                        Ok(false) => {}
                        Err(response) => return response,
                    }
                } else {
                    visible.push(row);
                }
            }
            Json(visible).into_response()
        }
        Err(cause) => {
            tracing::error!(error = %cause, "load hotel directory");
            error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load hotels")
        }
    }
}

async fn workspace(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(period): Query<Period>,
) -> Response {
    if let Err(response) = allowed(&auth) {
        return response;
    }
    if period.to < period.from || (period.to - period.from).num_days() > 1096 {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose a valid period of at most three years",
        );
    }
    let scope = match crate::routes::providers::load_provider_rule_scope(
        &state,
        &auth,
        gmed_domain::access::resource_access::AccessCapability::View,
    )
    .await
    {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    // Explicit patient deny rules (security review F-036) apply before the
    // rows leave the database. Only typed ids are inlined.
    let patient_not_denied =
        match crate::routes::patients::patient_not_denied_sql(&state, &auth, "booking.patient_id")
            .await
        {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    let sql =
        include_str!("hotel_statistics.sql").replace("__PATIENT_NOT_DENIED__", &patient_not_denied);
    let result = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(period.from)
        .bind(period.to)
        .bind(auth.role != Role::PatientManager)
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await;
    match result {
        Ok(rows) => {
            let mut visible = Vec::with_capacity(rows.len());
            for row in rows {
                let provider_id = row
                    .get("provider_id")
                    .and_then(Value::as_str)
                    .and_then(|raw| Uuid::parse_str(raw).ok());
                if let Some(pid) = provider_id {
                    match crate::routes::providers::can_access_provider_with_scope(
                        &state,
                        &auth,
                        pid,
                        "non_medical",
                        gmed_domain::access::resource_access::AccessCapability::View,
                        &scope,
                    )
                    .await
                    {
                        Ok(true) => visible.push(row),
                        Ok(false) => {}
                        Err(response) => return response,
                    }
                } else {
                    visible.push(row);
                }
            }
            Json(json!({ "rows": visible, "from": period.from.to_string(), "to": period.to.to_string(), "timezone": "Europe/Berlin", "generated_at": Utc::now().to_rfc3339() })).into_response()
        }
        Err(cause) => {
            tracing::error!(error = %cause, "load hotel statistics");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load hotel statistics",
            )
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomCount {
    room_count: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Breakfast {
    breakfast_mode: String,
    breakfast_count: Option<i32>,
    breakfast_total: Option<String>,
    breakfast_currency: Option<String>,
    breakfast_payer: String,
    breakfast_notes: Option<String>,
}

impl Breakfast {
    fn valid(&self) -> bool {
        let paid = matches!(self.breakfast_mode.as_str(), "hotel_extra" | "self");
        matches!(
            self.breakfast_mode.as_str(),
            "unknown" | "included" | "hotel_extra" | "self" | "none"
        ) && matches!(
            self.breakfast_payer.as_str(),
            "unknown" | "patient" | "company" | "split"
        ) && self
            .breakfast_count
            .is_none_or(|count| (1..=100000).contains(&count))
            && (!matches!(self.breakfast_mode.as_str(), "unknown" | "none")
                || self.breakfast_count.is_none())
            && (paid || (self.breakfast_total.is_none() && self.breakfast_payer == "unknown"))
            && (self.breakfast_total.is_some() == self.breakfast_currency.is_some())
            && self.breakfast_currency.as_ref().is_none_or(|currency| {
                currency.len() == 3 && currency.bytes().all(|ch| ch.is_ascii_uppercase())
            })
            && self
                .breakfast_total
                .as_ref()
                .is_none_or(|amount| valid_breakfast_amount(amount))
            && self
                .breakfast_notes
                .as_ref()
                .is_none_or(|notes| notes.chars().count() <= 2000)
    }
}

fn valid_breakfast_amount(amount: &str) -> bool {
    let (whole, fraction) = amount.split_once('.').unwrap_or((amount, ""));
    !whole.is_empty()
        && whole.len() <= 10
        && whole.bytes().all(|ch| ch.is_ascii_digit())
        && fraction.len() <= 2
        && fraction.bytes().all(|ch| ch.is_ascii_digit())
        && (!amount.contains('.') || !fraction.is_empty())
}

async fn update_breakfast(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((source, id)): Path<(String, Uuid)>,
    Json(body): Json<Breakfast>,
) -> Response {
    if let Err(response) = allowed_to_write(&auth) {
        return response;
    }
    if !matches!(source.as_str(), "service" | "task") || !body.valid() {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid breakfast details",
        );
    }
    match booking_patient_denied(&state, &auth, &source, id).await {
        Ok(false) => {}
        Ok(true) => {
            return error(
                StatusCode::CONFLICT,
                "Booking unavailable or currency changed; refresh the report",
            );
        }
        Err(response) => return response,
    }
    // Only a fixed identifier is substituted; all request values are bound parameters.
    let key = if source == "service" {
        "concierge_service_id"
    } else {
        "task_id"
    };
    let sql = include_str!("hotel_breakfast_update.sql").replace("__SOURCE_KEY__", key);
    let saved = sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(&source)
        .bind(id)
        .bind(&body.breakfast_mode)
        .bind(body.breakfast_count)
        .bind(&body.breakfast_total)
        .bind(&body.breakfast_currency)
        .bind(&body.breakfast_payer)
        .bind(&body.breakfast_notes)
        .bind(auth.user_id)
        .bind(auth.role != Role::PatientManager)
        .fetch_optional(&state.db)
        .await;
    match saved {
        Ok(Some(_)) => Json(json!({ "saved": true })).into_response(),
        Ok(None) => error(
            StatusCode::CONFLICT,
            "Booking unavailable or currency changed; refresh the report",
        ),
        Err(cause) => {
            tracing::error!(error = %cause, "update hotel breakfast details");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save breakfast details",
            )
        }
    }
}

#[cfg(test)]
mod breakfast_tests {
    use super::*;

    #[test]
    fn amounts_are_exact_non_negative_cents() {
        for amount in ["0", "0.00", "12.3", "9999999999.99"] {
            assert!(valid_breakfast_amount(amount));
        }
        for amount in [
            "",
            "1.",
            "-1",
            "NaN",
            "1e3",
            "0.001",
            "1.2.3",
            "10000000000",
        ] {
            assert!(!valid_breakfast_amount(amount));
        }
    }

    #[test]
    fn included_breakfast_cannot_add_an_extra_cost() {
        let mut value = Breakfast {
            breakfast_mode: "included".into(),
            breakfast_count: Some(10),
            breakfast_total: None,
            breakfast_currency: None,
            breakfast_payer: "unknown".into(),
            breakfast_notes: None,
        };
        assert!(value.valid());
        value.breakfast_total = Some("50.00".into());
        value.breakfast_currency = Some("EUR".into());
        assert!(!value.valid());
        value.breakfast_mode = "hotel_extra".into();
        assert!(value.valid());
        value.breakfast_currency = None;
        assert!(!value.valid());
    }
}

async fn update_rooms(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((source, id)): Path<(String, Uuid)>,
    Json(body): Json<RoomCount>,
) -> Response {
    if let Err(response) = allowed_to_write(&auth) {
        return response;
    }
    if !matches!(source.as_str(), "service" | "task")
        || body
            .room_count
            .is_some_and(|count| !(1..=1000).contains(&count))
    {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Room count must be between 1 and 1000, or null",
        );
    }
    match booking_patient_denied(&state, &auth, &source, id).await {
        Ok(false) => {}
        Ok(true) => return error(StatusCode::NOT_FOUND, "Hotel booking not found"),
        Err(response) => return response,
    }
    // Scope and source identity are checked in the mutation itself, including task-only bookings.
    let result = sqlx::query_scalar::<_, Uuid>(
        r#"WITH booking AS (
            SELECT cs.id, CASE WHEN linked.service_kind IS NULL THEN cs.patient_id ELSE linked.patient_id END AS patient_id
            FROM concierge_services cs
            LEFT JOIN LATERAL (
                SELECT task.* FROM tasks task
                WHERE task.concierge_service_id = cs.id AND task.deleted_at IS NULL
                ORDER BY (task.service_kind IS NOT NULL) DESC,
                         (task.task_scope = 'concierge_operational') DESC, task.created_at, task.id LIMIT 1
            ) linked ON true
            WHERE $1 = 'service' AND cs.id = $2 AND COALESCE(linked.service_kind, cs.service_kind) = 'hotel'
              AND (CASE WHEN linked.service_kind IS NULL THEN cs.patient_id ELSE linked.patient_id END) IS NOT NULL
              AND (linked.id IS NOT NULL OR NOT EXISTS (SELECT 1 FROM tasks task WHERE task.concierge_service_id = cs.id))
            UNION ALL
            SELECT id, patient_id FROM tasks WHERE $1 = 'task' AND id = $2 AND service_kind = 'hotel'
              AND concierge_service_id IS NULL AND deleted_at IS NULL AND patient_id IS NOT NULL
        )
        INSERT INTO hotel_stay_statistics_details (concierge_service_id, task_id, room_count, updated_by)
        SELECT CASE WHEN $1 = 'service' THEN id END, CASE WHEN $1 = 'task' THEN id END, $3, $4
        FROM booking WHERE $5 OR EXISTS (SELECT 1 FROM patient_assignments WHERE patient_id = booking.patient_id AND user_id = $4 AND revoked_at IS NULL)
        ON CONFLICT (concierge_service_id) DO UPDATE SET room_count = EXCLUDED.room_count, updated_by = EXCLUDED.updated_by, updated_at = now()
        RETURNING id"#,
    );
    // Both source keys have independent unique constraints.
    let task_sql = r#"INSERT INTO hotel_stay_statistics_details (task_id, room_count, updated_by)
        SELECT task.id, $2, $3 FROM tasks task
        WHERE task.id = $1 AND task.service_kind = 'hotel' AND task.concierge_service_id IS NULL
          AND task.deleted_at IS NULL AND task.patient_id IS NOT NULL
          AND ($4 OR EXISTS (SELECT 1 FROM patient_assignments WHERE patient_id = task.patient_id AND user_id = $3 AND revoked_at IS NULL))
        ON CONFLICT (task_id) DO UPDATE SET room_count = EXCLUDED.room_count, updated_by = EXCLUDED.updated_by, updated_at = now()
        RETURNING id"#;
    let saved = if source == "task" {
        sqlx::query_scalar::<_, Uuid>(task_sql)
            .bind(id)
            .bind(body.room_count)
            .bind(auth.user_id)
            .bind(auth.role != Role::PatientManager)
            .fetch_optional(&state.db)
            .await
    } else {
        result
            .bind(&source)
            .bind(id)
            .bind(body.room_count)
            .bind(auth.user_id)
            .bind(auth.role != Role::PatientManager)
            .fetch_optional(&state.db)
            .await
    };
    match saved {
        Ok(Some(_)) => Json(json!({ "room_count": body.room_count })).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "Hotel booking not found"),
        Err(cause) => {
            tracing::error!(error = %cause, "update hotel room count");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save room count",
            )
        }
    }
}
