use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, put},
};
use chrono::{NaiveDate, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::access::resource_access::AccessCapability;
use gmed_domain::role::Role;
use gmed_server_core::{auth::middleware::AuthUser, state::AppState};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[path = "hotel_breakfast_terms.rs"]
mod breakfast_terms;

pub trait HotelStatisticsDeps: Clone + Send + Sync + 'static {
    type ProviderScope: Send + Sync;

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send;

    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, Response>> + Send;

    fn load_provider_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
        capability: AccessCapability,
    ) -> impl std::future::Future<Output = Result<Self::ProviderScope, Response>> + Send;

    fn can_access_provider_with_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
        provider_id: Uuid,
        provider_type: &str,
        capability: AccessCapability,
        scope: &Self::ProviderScope,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send;

    fn ensure_provider_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        provider_id: Uuid,
        require_edit: bool,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send;
}

pub fn router_with_deps<D: HotelStatisticsDeps>(deps: D) -> Router<AppState> {
    let d1 = deps.clone();
    let d2 = deps.clone();
    let d3 = deps.clone();
    let d4 = deps.clone();
    let d5 = deps.clone();
    Router::new()
        .route(
            "/stats/reports/hotels",
            get(move |state, auth, period| workspace(state, auth, period, d1.clone())),
        )
        .route(
            "/stats/reports/hotels/directory",
            get(move |state, auth| directory(state, auth, d2.clone())),
        )
        .route(
            "/stats/reports/hotels/{id}/breakfast-terms",
            get(move |state, auth, path| breakfast_terms::get(state, auth, path, d3.clone())).put(
                move |state, auth, path, body| {
                    breakfast_terms::save(state, auth, path, body, d4.clone())
                },
            ),
        )
        .route(
            "/stats/reports/hotels/{source}/{id}/rooms",
            put(move |state, auth, path, body| update_rooms(state, auth, path, body, d5.clone())),
        )
        .route(
            "/stats/reports/hotels/{source}/{id}/breakfast",
            put(move |state, auth, path, body| {
                update_breakfast(state, auth, path, body, deps.clone())
            }),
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

fn allowed_to_write(auth: &AuthUser) -> Result<(), Response> {
    auth.require_capability(Capability::HotelsEdit)
}

async fn booking_patient_denied<D: HotelStatisticsDeps>(
    deps: &D,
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
            deps.patient_denied_by_explicit_rule(state, auth, patient_id, true)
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

async fn directory<D: HotelStatisticsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> Response {
    if let Err(response) = allowed(&auth) {
        return response;
    }
    let scope = match deps
        .load_provider_rule_scope(&state, &auth, AccessCapability::View)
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
                    match deps
                        .can_access_provider_with_scope(
                            &state,
                            &auth,
                            pid,
                            "non_medical",
                            AccessCapability::View,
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

async fn workspace<D: HotelStatisticsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(period): Query<Period>,
    deps: D,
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
    let scope = match deps
        .load_provider_rule_scope(&state, &auth, AccessCapability::View)
        .await
    {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let patient_not_denied = match deps
        .patient_not_denied_sql(&state, &auth, "booking.patient_id")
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
                    match deps
                        .can_access_provider_with_scope(
                            &state,
                            &auth,
                            pid,
                            "non_medical",
                            AccessCapability::View,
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

async fn update_breakfast<D: HotelStatisticsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((source, id)): Path<(String, Uuid)>,
    Json(body): Json<Breakfast>,
    deps: D,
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
    match booking_patient_denied(&deps, &state, &auth, &source, id).await {
        Ok(false) => {}
        Ok(true) => {
            return error(
                StatusCode::CONFLICT,
                "Booking unavailable or currency changed; refresh the report",
            );
        }
        Err(response) => return response,
    }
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

async fn update_rooms<D: HotelStatisticsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((source, id)): Path<(String, Uuid)>,
    Json(body): Json<RoomCount>,
    deps: D,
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
    match booking_patient_denied(&deps, &state, &auth, &source, id).await {
        Ok(false) => {}
        Ok(true) => return error(StatusCode::NOT_FOUND, "Hotel booking not found"),
        Err(response) => return response,
    }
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
