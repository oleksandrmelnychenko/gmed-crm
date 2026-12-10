//! Planning grid drafts (owner 2026-11-13): a lead's order has no patient
//! yet, so its visits cannot be created; the planner saves the doctors laid
//! out on days and hours as a draft. Once the order has its patient, the grid
//! loads the draft and «Создать все приёмы» creates the visits and removes
//! the draft (`POST /orders/{id}/appointments/batch`).
//!
//! `GET /orders/{order_id}/visit-drafts` reads the draft; `POST` with
//! `{ items: [...] }` replaces it (an empty list clears it), with one audit row.

use axum::{
    Json, Router,
    extract::{Extension, Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use super::{can_access_order_preparation, err};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::state::AppState;
use gmed_domain::role::Role;

const PLANNER_ROLES: &[Role] = &[Role::Ceo, Role::PatientManager];
const MAX_DRAFT_ITEMS: usize = 60;

pub(super) fn router() -> Router<AppState> {
    Router::new().route(
        "/orders/{order_id}/visit-drafts",
        get(list_visit_drafts).post(replace_visit_drafts),
    )
}

#[derive(Deserialize)]
struct DraftItem {
    provider_id: Uuid,
    doctor_id: Option<Uuid>,
    #[serde(default)]
    additional_doctors: Option<Vec<crate::routes::appointments::AdditionalAppointmentDoctorInput>>,
    title: String,
    date: String,
    /// The day the visit ends when that is later than `date`.
    end_date: Option<String>,
    /// Required unless `all_day`.
    time_start: Option<String>,
    time_end: Option<String>,
    /// «Весь день» (owner 2026-12-10): no times, as the visit it becomes.
    #[serde(default)]
    all_day: bool,
    #[serde(default)]
    interpreter_needed: bool,
    interpreter_id: Option<Uuid>,
    patient_plan_text: Option<String>,
    patient_preparation_note: Option<String>,
}

#[derive(Deserialize)]
struct ReplaceDrafts {
    items: Vec<DraftItem>,
}

/// A checked draft line: day, start and end as the database stores them.
#[derive(Debug, PartialEq)]
pub(super) struct DraftSlot {
    pub(super) date: chrono::NaiveDate,
    /// `None` for a visit that ends on its first day.
    pub(super) end_date: Option<chrono::NaiveDate>,
    /// `None` (both) for an all-day line.
    pub(super) time_start: Option<chrono::NaiveTime>,
    pub(super) time_end: Option<chrono::NaiveTime>,
    pub(super) all_day: bool,
}

pub(super) fn parse_draft_slot(
    title: &str,
    date: &str,
    end_date: Option<&str>,
    time_start: Option<&str>,
    time_end: Option<&str>,
    all_day: bool,
) -> Result<DraftSlot, &'static str> {
    if title.trim().is_empty() {
        return Err("title is required");
    }
    let date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| "Invalid date (YYYY-MM-DD)")?;
    let time_start = crate::routes::appointments::parse_optional_time(time_start)?;
    let time_end = crate::routes::appointments::parse_optional_time(time_end)?;
    // The visit's rules: an all-day line has no times, any other has both.
    if crate::routes::appointments::ensure_all_day_without_times(all_day, time_start, time_end)
        .is_err()
    {
        return Err(crate::routes::appointments::APPOINTMENT_ALL_DAY_WITH_TIMES);
    }
    if !all_day && (time_start.is_none() || time_end.is_none()) {
        return Err("time_start and time_end are required");
    }
    // The same span rules as a visit: a later end day lifts the time order.
    let end_date = crate::routes::appointments::parse_optional_end_date(end_date, date)?;
    crate::routes::appointments::validate_appointment_time_range(time_start, time_end, end_date)?;
    Ok(DraftSlot {
        date,
        end_date,
        time_start,
        time_end,
        all_day,
    })
}

async fn ensure_planner(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    auth.require_any_role(PLANNER_ROLES)?;
    match can_access_order_preparation(state, auth, order_id, None).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

async fn list_visit_drafts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = ensure_planner(&state, &auth, order_id).await {
        return resp;
    }
    let rows = match sqlx::query(
        r#"SELECT draft.id, draft.provider_id, provider.name AS provider_name,
                  draft.doctor_id, doctor.name AS doctor_name, draft.title, draft.date,
                  draft.end_date, draft.time_start, draft.time_end, draft.all_day, draft.interpreter_needed, draft.interpreter_id,
                  interpreter.name AS interpreter_name,
                  draft.patient_plan_text, draft.patient_preparation_note,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors
           FROM order_visit_drafts draft
           JOIN providers provider ON provider.id = draft.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = draft.doctor_id
           LEFT JOIN LATERAL (
               SELECT jsonb_agg(
                          jsonb_build_object(
                              'provider_id', ovdd.provider_id,
                              'provider_name', ovdd_provider.name,
                              'doctor_id', ovdd.doctor_id,
                              'doctor_name', ovdd_doctor.name
                          )
                          ORDER BY ovdd.sort_order ASC, ovdd.created_at ASC, ovdd_doctor.name ASC
                      ) AS additional_doctors
               FROM order_visit_draft_doctors ovdd
               JOIN providers ovdd_provider ON ovdd_provider.id = ovdd.provider_id
               JOIN provider_doctors ovdd_doctor ON ovdd_doctor.id = ovdd.doctor_id
               WHERE ovdd.draft_id = draft.id
                 AND ovdd.doctor_id IS DISTINCT FROM draft.doctor_id
           ) extra_doctors ON TRUE
           LEFT JOIN users interpreter ON interpreter.id = draft.interpreter_id
           WHERE draft.order_id = $1
           ORDER BY draft.position, draft.date, draft.time_start NULLS FIRST"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, %order_id, "visit drafts: load");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let time = |row: &sqlx::postgres::PgRow, name: &str| {
        row.try_get::<Option<chrono::NaiveTime>, _>(name)
            .unwrap_or_default()
            .map(|value| value.format("%H:%M").to_string())
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
                "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default(),
                "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
                "additional_doctors": row
                    .try_get::<serde_json::Value, _>("additional_doctors")
                    .unwrap_or_else(|_| serde_json::json!([])),
                "title": row.try_get::<String, _>("title").unwrap_or_default(),
                "date": row.try_get::<chrono::NaiveDate, _>("date").map(|value| value.to_string()).unwrap_or_default(),
                "time_start": time(row, "time_start"),
                "time_end": time(row, "time_end"),
                "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
                "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
                "interpreter_needed": row.try_get::<bool, _>("interpreter_needed").unwrap_or(false),
                "interpreter_id": row.try_get::<Option<Uuid>, _>("interpreter_id").unwrap_or_default(),
                "interpreter_name": row.try_get::<Option<String>, _>("interpreter_name").unwrap_or_default(),
                "patient_plan_text": row.try_get::<Option<String>, _>("patient_plan_text").unwrap_or_default(),
                "patient_preparation_note": row.try_get::<Option<String>, _>("patient_preparation_note").unwrap_or_default(),
            })
        })
        .collect();
    (StatusCode::OK, Json(serde_json::json!({ "items": items }))).into_response()
}

async fn replace_visit_drafts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    body: Result<Json<ReplaceDrafts>, JsonRejection>,
) -> axum::response::Response {
    if let Err(resp) = ensure_planner(&state, &auth, order_id).await {
        return resp;
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    if let Err(resp) = super::ensure_order_steps_open(&state, order_id).await {
        return resp;
    }
    if body.items.len() > MAX_DRAFT_ITEMS {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many visits in one draft",
        );
    }
    let mut slots = Vec::with_capacity(body.items.len());
    let mut normalized_additional = Vec::with_capacity(body.items.len());
    for item in &body.items {
        match parse_draft_slot(
            &item.title,
            &item.date,
            item.end_date.as_deref(),
            item.time_start.as_deref(),
            item.time_end.as_deref(),
            item.all_day,
        ) {
            Ok(slot) => slots.push(slot),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
        match crate::routes::appointments::normalize_additional_doctors(
            "medical",
            item.doctor_id,
            item.additional_doctors.as_deref(),
        ) {
            Ok(extra) => normalized_additional.push(extra.unwrap_or_default()),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    }
    let existing_draft_interpreters: std::collections::HashSet<Uuid> = match sqlx::query_scalar(
        "SELECT DISTINCT interpreter_id FROM order_visit_drafts WHERE order_id = $1 AND interpreter_id IS NOT NULL",
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(ids) => ids.into_iter().collect(),
        Err(e) => {
            tracing::error!(error = %e, %order_id, "visit drafts: load existing interpreters");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let mut validated_interpreters = std::collections::HashSet::new();
    for item in &body.items {
        if let Some(interpreter_id) = item.interpreter_id
            && validated_interpreters.insert(interpreter_id)
        {
            let role: Option<String> = match sqlx::query_scalar(
                "SELECT role FROM users WHERE id = $1 AND is_active = true",
            )
            .bind(interpreter_id)
            .fetch_optional(&state.db)
            .await
            {
                Ok(role) => role,
                Err(e) => {
                    tracing::error!(error = %e, %order_id, %interpreter_id, "visit drafts: validate interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            let allowed_ceo = role.as_deref() == Some("ceo")
                && ((auth.role == Role::Ceo && interpreter_id == auth.user_id)
                    || existing_draft_interpreters.contains(&interpreter_id));
            if !allowed_ceo
                && !matches!(
                    role.as_deref(),
                    Some("interpreter" | "teamlead_interpreter")
                )
            {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selected interpreter must be an active interpreter",
                );
            }
            if !allowed_ceo {
                match crate::services::assignment_eligibility::interpreter_block_reason(
                    &state.db,
                    interpreter_id,
                )
                .await
                {
                    Ok(None) => {}
                    Ok(Some(reason)) => return err(StatusCode::UNPROCESSABLE_ENTITY, reason),
                    Err(e) => {
                        tracing::error!(error = %e, %order_id, %interpreter_id, "visit drafts: check interpreter eligibility");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            }
        }
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, %order_id, "visit drafts: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    // Lock the parent order row so concurrent draft replacements serialize
    // cleanly instead of racing DELETE + INSERT.
    match sqlx::query_scalar::<_, Uuid>("SELECT id FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, %order_id, "visit drafts: lock order");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Err(e) = sqlx::query("DELETE FROM order_visit_drafts WHERE order_id = $1")
        .bind(order_id)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, %order_id, "visit drafts: clear");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    for (position, ((item, slot), additional)) in body
        .items
        .iter()
        .zip(&slots)
        .zip(&normalized_additional)
        .enumerate()
    {
        let inserted = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO order_visit_drafts (order_id, provider_id, doctor_id, title, date,
                    time_start, time_end, interpreter_needed, interpreter_id, position, created_by,
                    patient_plan_text, patient_preparation_note, end_date, all_day)
               SELECT $1, $2, doctor.id, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15
               FROM providers provider
               LEFT JOIN provider_doctors doctor
                 ON doctor.id = $3
                AND (
                    doctor.provider_id = provider.id
                    OR EXISTS (
                        SELECT 1
                        FROM provider_doctor_links link
                        WHERE link.provider_id = provider.id
                          AND link.doctor_id = doctor.id
                    )
                )
               WHERE provider.id = $2
                 AND ($3::uuid IS NULL OR doctor.id IS NOT NULL)
               RETURNING id"#,
        )
        .bind(order_id)
        .bind(item.provider_id)
        .bind(item.doctor_id)
        .bind(item.title.trim())
        .bind(slot.date)
        .bind(slot.time_start)
        .bind(slot.time_end)
        .bind(item.interpreter_needed || item.interpreter_id.is_some())
        .bind(item.interpreter_id)
        .bind(position as i32)
        .bind(auth.user_id)
        .bind(
            item.patient_plan_text
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty()),
        )
        .bind(
            item.patient_preparation_note
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty()),
        )
        .bind(slot.end_date)
        .bind(slot.all_day)
        .fetch_optional(&mut *tx)
        .await;
        let draft_id = match inserted {
            Ok(Some(id)) => id,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown provider, or the doctor does not belong to it",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, %order_id, "visit drafts: insert");
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid draft visit");
            }
        };
        for (sort_order, extra) in additional.iter().enumerate() {
            let extra_inserted = sqlx::query(
                r#"INSERT INTO order_visit_draft_doctors (draft_id, provider_id, doctor_id, sort_order)
                   SELECT $1, provider.id, doctor.id, $4
                   FROM providers provider
                   JOIN provider_doctors doctor
                     ON doctor.id = $3
                    AND (
                        doctor.provider_id = provider.id
                        OR EXISTS (
                            SELECT 1
                            FROM provider_doctor_links link
                            WHERE link.provider_id = provider.id
                              AND link.doctor_id = doctor.id
                        )
                    )
                   WHERE provider.id = $2"#,
            )
            .bind(draft_id)
            .bind(extra.provider_id)
            .bind(extra.doctor_id)
            .bind(sort_order as i32)
            .execute(&mut *tx)
            .await;
            match extra_inserted {
                Ok(result) if result.rows_affected() == 1 => {}
                Ok(_) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Unknown provider, or the doctor does not belong to it",
                    );
                }
                Err(e) => {
                    tracing::error!(error = %e, %order_id, "visit drafts: insert additional doctor");
                    return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid draft visit");
                }
            }
        }
    }
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "save_order_visit_drafts",
            Some(auth.user_id),
            "order",
            Some(order_id),
            serde_json::json!({ "draft_count": slots.len() }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, %order_id, "visit drafts: audit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, %order_id, "visit drafts: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({ "saved": slots.len() })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_draft_slot(
        title: &str,
        date: &str,
        end_date: Option<&str>,
        time_start: &str,
        time_end: &str,
    ) -> Result<DraftSlot, &'static str> {
        super::parse_draft_slot(
            title,
            date,
            end_date,
            Some(time_start),
            Some(time_end),
            false,
        )
    }

    #[test]
    fn an_all_day_draft_line_has_no_times() {
        let slot =
            super::parse_draft_slot("Klinik", "2026-12-01", Some("2026-12-03"), None, None, true)
                .expect("all-day draft");
        assert_eq!(
            (slot.time_start, slot.time_end, slot.all_day),
            (None, None, true)
        );
        assert_eq!(
            super::parse_draft_slot(
                "Klinik",
                "2026-12-01",
                None,
                Some("09:00"),
                Some("10:00"),
                true
            ),
            Err(crate::routes::appointments::APPOINTMENT_ALL_DAY_WITH_TIMES)
        );
        assert_eq!(
            super::parse_draft_slot("Klinik", "2026-12-01", None, None, None, false),
            Err("time_start and time_end are required")
        );
    }

    #[test]
    fn a_draft_line_needs_a_title_a_day_and_a_forward_time_range() {
        assert!(parse_draft_slot("Echo", "2026-11-16", None, "09:00", "10:00").is_ok());
        assert_eq!(
            parse_draft_slot(" ", "2026-11-16", None, "09:00", "10:00"),
            Err("title is required")
        );
        assert_eq!(
            parse_draft_slot("Echo", "16.11.2026", None, "09:00", "10:00"),
            Err("Invalid date (YYYY-MM-DD)")
        );
        assert_eq!(
            parse_draft_slot("Echo", "2026-11-16", None, "10:00", "10:00"),
            Err("time_end must be later than time_start")
        );
    }

    #[test]
    fn a_draft_line_may_end_on_a_later_day() {
        let slot = parse_draft_slot("OP", "2026-12-01", Some("2026-12-02"), "20:00", "10:00")
            .expect("overnight draft");
        assert_eq!(slot.end_date, chrono::NaiveDate::from_ymd_opt(2026, 12, 2));
        // The visit's own day is a same-day visit and keeps the time order.
        assert_eq!(
            parse_draft_slot("OP", "2026-12-01", Some("2026-12-01"), "20:00", "10:00"),
            Err("time_end must be later than time_start")
        );
        assert_eq!(
            parse_draft_slot("OP", "2026-12-01", Some("2026-11-30"), "20:00", "10:00"),
            Err("end_date must not be before date")
        );
    }
}
