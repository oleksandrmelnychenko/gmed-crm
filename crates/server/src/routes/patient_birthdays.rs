//! `GET /patients/birthdays/today`: the header «День рождения · N» (owner
//! request 2026-12-10). Counts today's birthdays (Europe/Berlin) of the
//! active patients the caller's list shows with `?birthday=today`; the rule
//! is in [`crate::services::patient_birthdays`].

use axum::{
    Extension, Json, Router, extract::State, http::StatusCode, response::IntoResponse,
    response::Response, routing::get,
};
use gmed_domain::access::capabilities::Capability;
use serde_json::json;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::services::patient_birthdays::active_birthday_condition;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/patients/birthdays/today", get(today))
}

async fn today(State(state): State<AppState>, Extension(auth): Extension<AuthUser>) -> Response {
    if let Err(response) = auth.require_capability(Capability::PatientsView) {
        return response;
    }
    let today = crate::app_time::today();
    let answer = |count: usize| Json(json!({ "date": today, "count": count })).into_response();
    match super::patients::birth_date_visible(&state, &auth).await {
        Ok(true) => {}
        Ok(false) => return answer(0),
        Err(response) => return response,
    }
    let sql = format!(
        "SELECT p.id FROM patients p WHERE {}",
        active_birthday_condition("$1::date")
    );
    let candidates: Vec<Uuid> = match sqlx::query_scalar(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(today)
        .fetch_all(&state.db)
        .await
    {
        Ok(ids) => ids,
        Err(error) => {
            tracing::error!(%error, "today's patient birthdays");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to load birthdays" })),
            )
                .into_response();
        }
    };
    if candidates.is_empty() {
        return answer(0);
    }
    match super::patients::filter_list_visible_patients(&state, &auth, candidates).await {
        Ok(visible) => answer(visible.len()),
        Err(response) => response,
    }
}
