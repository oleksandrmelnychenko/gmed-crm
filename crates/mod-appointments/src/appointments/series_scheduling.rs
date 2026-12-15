use super::*;

pub(super) fn is_valid_checklist_phase(value: &str) -> bool {
    matches!(value, "preparation" | "execution" | "followup" | "done")
}

pub(super) fn is_valid_recurrence_frequency(value: &str) -> bool {
    matches!(value, "daily" | "weekly" | "monthly")
}

pub(super) fn parse_appointment_recurrence_scope(
    value: Option<&str>,
    recurrence_series_id: Option<Uuid>,
) -> Result<AppointmentRecurrenceScope, &'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None | Some("single") => Ok(AppointmentRecurrenceScope::Single),
        Some("following") => {
            if recurrence_series_id.is_some() {
                Ok(AppointmentRecurrenceScope::Following)
            } else {
                Err("Following scope is only available for recurring appointments")
            }
        }
        Some("series") => {
            if recurrence_series_id.is_some() {
                Ok(AppointmentRecurrenceScope::Series)
            } else {
                Err("Series scope is only available for recurring appointments")
            }
        }
        _ => Err("recurrence_scope must be single, following or series"),
    }
}

pub(super) async fn recompute_appointment_series_metadata(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    series_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"WITH ordered AS (
               SELECT id,
                      (ROW_NUMBER() OVER (ORDER BY date, recurrence_index, created_at, id) - 1)::int4 AS new_index,
                      COUNT(*) OVER ()::int4 AS new_count,
                      MAX(date) OVER () AS new_until
               FROM appointments
               WHERE recurrence_series_id = $1
           )
           UPDATE appointments AS a
           SET recurrence_index = o.new_index,
               recurrence_count = o.new_count,
               recurrence_until = o.new_until
           FROM ordered AS o
           WHERE a.id = o.id"#,
    )
    .bind(series_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, series_id = %series_id, "recompute appointment series metadata");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    Ok(())
}

pub(super) async fn defer_appointment_schedule_constraints(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<(), axum::response::Response> {
    let statement = format!(
        "SET CONSTRAINTS {} DEFERRED",
        APPOINTMENT_SCHEDULE_CONSTRAINTS.join(", ")
    );
    sqlx::query(sqlx::AssertSqlSafe::<&str>(&statement))
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "defer appointment schedule constraints");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate appointment schedule",
            )
        })?;
    Ok(())
}

pub(super) async fn load_active_recurring_scope_preview(
    state: &AppState,
    series_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    match sqlx::query(
        r#"SELECT a.id,
                  a.date,
                  a.status,
                  a.recurrence_index,
                  COALESCE(checklists.open_count, 0) AS open_checklist_count
           FROM appointments a
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE NOT c.is_completed) AS open_count
             FROM appointment_checklists c
             WHERE c.appointment_id = a.id
           ) checklists ON true
           WHERE a.recurrence_series_id = $1
             AND a.status NOT IN ('completed', 'cancelled')
           ORDER BY a.date, a.recurrence_index, a.created_at, a.id"#,
    )
    .bind(series_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Ok(rows
            .into_iter()
            .map(|row| {
                serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "date": row
                        .try_get::<chrono::NaiveDate, _>("date")
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "recurrence_index": row.try_get::<i32, _>("recurrence_index").unwrap_or(0),
                    "open_checklist_count": row.try_get::<i64, _>("open_checklist_count").unwrap_or_default() as i32,
                })
            })
            .collect()),
        Err(e) => {
            tracing::error!(error = %e, series_id = %series_id, "load recurring scope preview");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recurring scope preview",
            ))
        }
    }
}

pub(super) async fn load_recurring_series_lineage_history(
    state: &AppState,
    series_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    match sqlx::query(
        r#"WITH RECURSIVE series_stats AS (
               SELECT recurrence_series_id AS series_id,
                      MIN(recurrence_parent_series_id::text)::uuid AS parent_series_id,
                      MIN(recurrence_split_from_appointment_id::text)::uuid AS split_from_appointment_id,
                      MIN(recurrence_split_from_index) AS split_from_index,
                      MIN(date) AS first_date,
                      MAX(date) AS last_date,
                      COUNT(*)::int AS total_occurrences,
                      COUNT(*) FILTER (WHERE status NOT IN ('completed', 'cancelled'))::int AS active_occurrences,
                      COUNT(*) FILTER (WHERE status = 'completed')::int AS completed_occurrences,
                      COUNT(*) FILTER (WHERE status = 'cancelled')::int AS cancelled_occurrences
               FROM appointments
               WHERE recurrence_series_id IS NOT NULL
               GROUP BY recurrence_series_id
           ),
           ancestors AS (
               SELECT series_id, parent_series_id, 0 AS depth, ARRAY[series_id] AS path
               FROM series_stats
               WHERE series_id = $1
               UNION ALL
               SELECT parent.series_id,
                      parent.parent_series_id,
                      ancestors.depth - 1,
                      ancestors.path || parent.series_id
               FROM ancestors
               JOIN series_stats parent ON parent.series_id = ancestors.parent_series_id
               WHERE NOT parent.series_id = ANY(ancestors.path)
                 AND ancestors.depth > -32
           ),
           descendants AS (
               SELECT series_id, parent_series_id, 0 AS depth, ARRAY[series_id] AS path
               FROM series_stats
               WHERE series_id = $1
               UNION ALL
               SELECT child.series_id,
                      child.parent_series_id,
                      descendants.depth + 1,
                      descendants.path || child.series_id
               FROM descendants
               JOIN series_stats child ON child.parent_series_id = descendants.series_id
               WHERE NOT child.series_id = ANY(descendants.path)
                 AND descendants.depth < 32
           ),
           related AS (
               SELECT series_id, MIN(depth) AS depth
               FROM (
                   SELECT series_id, depth FROM ancestors
                   UNION ALL
                   SELECT series_id, depth FROM descendants
               ) combined
               GROUP BY series_id
           )
           SELECT related.series_id,
                  stats.parent_series_id,
                  stats.split_from_appointment_id,
                  stats.split_from_index,
                  stats.first_date,
                  stats.last_date,
                  stats.total_occurrences,
                  stats.active_occurrences,
                  stats.completed_occurrences,
                  stats.cancelled_occurrences,
                  CASE
                      WHEN related.depth < 0 THEN 'ancestor'
                      WHEN related.depth = 0 THEN 'current'
                      ELSE 'descendant'
                  END AS relation,
                  ABS(related.depth)::int AS depth
           FROM related
           JOIN series_stats stats ON stats.series_id = related.series_id
           ORDER BY related.depth, stats.first_date, stats.series_id"#,
    )
    .bind(series_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Ok(rows
            .into_iter()
            .map(|row| {
                serde_json::json!({
                    "series_id": row.try_get::<Uuid, _>("series_id").unwrap_or_default(),
                    "parent_series_id": row.try_get::<Option<Uuid>, _>("parent_series_id").unwrap_or_default(),
                    "split_from_appointment_id": row.try_get::<Option<Uuid>, _>("split_from_appointment_id").unwrap_or_default(),
                    "split_from_index": row.try_get::<Option<i32>, _>("split_from_index").unwrap_or_default(),
                    "first_date": row.try_get::<chrono::NaiveDate, _>("first_date").map(|value| value.to_string()).unwrap_or_default(),
                    "last_date": row.try_get::<chrono::NaiveDate, _>("last_date").map(|value| value.to_string()).unwrap_or_default(),
                    "total_occurrences": row.try_get::<i32, _>("total_occurrences").unwrap_or_default(),
                    "active_occurrences": row.try_get::<i32, _>("active_occurrences").unwrap_or_default(),
                    "completed_occurrences": row.try_get::<i32, _>("completed_occurrences").unwrap_or_default(),
                    "cancelled_occurrences": row.try_get::<i32, _>("cancelled_occurrences").unwrap_or_default(),
                    "relation": row.try_get::<String, _>("relation").unwrap_or_else(|_| "current".to_string()),
                    "depth": row.try_get::<i32, _>("depth").unwrap_or_default(),
                })
            })
            .collect()),
        Err(e) => {
            tracing::error!(error = %e, series_id = %series_id, "load recurring lineage history");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recurring lineage history",
            ))
        }
    }
}

pub(super) fn appointment_schedule_conflict_message_from_constraint(
    constraint: Option<&str>,
) -> &'static str {
    match constraint {
        Some(name) if name.contains("_interpreter_") => {
            "Appointment conflicts with an existing interpreter booking"
        }
        Some(name) if name.contains("_doctor_") => {
            "Appointment conflicts with an existing doctor booking"
        }
        Some(name) if name.contains("_patient_") => {
            "Appointment conflicts with an existing patient booking"
        }
        _ => "Appointment conflicts with an existing booking",
    }
}

pub(super) fn appointment_schedule_conflict_from_db_error(
    error: &sqlx::Error,
) -> Option<axum::response::Response> {
    match error {
        sqlx::Error::Database(db_error) if db_error.code().as_deref() == Some("23P01") => {
            Some(err_with_details(
                StatusCode::CONFLICT,
                appointment_schedule_conflict_message_from_constraint(db_error.constraint()),
                serde_json::json!({
                    "conflicts": {
                        "patient_conflict_count": 0,
                        "interpreter_conflict_count": 0,
                        "doctor_conflict_count": 0,
                        "has_conflicts": true,
                        "patient_conflicts": [],
                        "interpreter_conflicts": [],
                        "doctor_conflicts": [],
                    }
                }),
            ))
        }
        _ => None,
    }
}

pub(super) fn appointment_validation_from_db_error(
    error: &sqlx::Error,
) -> Option<axum::response::Response> {
    let sqlx::Error::Database(db_error) = error else {
        return None;
    };
    if db_error.code().as_deref() != Some("23514") {
        return None;
    }

    match db_error.constraint() {
        Some("appointments_time_pair_check") => Some(appointment_time_range_refusal(
            "time_start and time_end must be provided together",
        )),
        Some("appointments_time_order_check") => {
            Some(appointment_time_range_refusal(APPOINTMENT_TIME_INVERTED))
        }
        Some("appointments_terminal_status_transition_check") => Some(err(
            StatusCode::CONFLICT,
            "Appointment status cannot move backwards or reopen a terminal appointment",
        )),
        Some("appointments_online_requires_timed_patient_chk") => {
            Some(appointment_online_invalid_refused())
        }
        _ => None,
    }
}

pub(super) fn appointment_write_error_response(
    error: &sqlx::Error,
) -> Option<axum::response::Response> {
    appointment_schedule_conflict_from_db_error(error)
        .or_else(|| appointment_validation_from_db_error(error))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_appointment_occurrence(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_id: Uuid,
    patient_id: Uuid,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    order_id: Option<Uuid>,
    appointment_type: &str,
    title: &str,
    date: chrono::NaiveDate,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    location: Option<&str>,
    category: Option<&str>,
    notes: Option<&str>,
    recurrence_series_id: Option<Uuid>,
    recurrence_frequency: Option<&str>,
    recurrence_interval: Option<i32>,
    recurrence_count: Option<i32>,
    recurrence_until: Option<chrono::NaiveDate>,
    recurrence_end_mode: Option<&str>,
    recurrence_index: i32,
    created_by: Uuid,
    interpreter_response: Option<&str>,
    care_path_kind: &str,
    is_online: bool,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        "INSERT INTO appointments (id, patient_id, provider_id, doctor_id, owner_user_id, interpreter_id, order_id, appointment_type, title, date, time_start, time_end, location, category, notes, recurrence_series_id, recurrence_frequency, recurrence_interval, recurrence_count, recurrence_until, recurrence_end_mode, recurrence_index, created_by, interpreter_response, care_path_kind, is_online, portal_released_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,
                 CASE WHEN $7::uuid IS NULL OR $8 = 'internal' THEN now()
                      WHEN EXISTS (SELECT 1 FROM appointments series
                                   WHERE (series.recurrence_series_id = $16::uuid OR series.id = $16::uuid)
                                     AND series.portal_released_at IS NOT NULL) THEN now()
                 END)",
    )
    .bind(appointment_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(owner_user_id)
    .bind(interpreter_id)
    .bind(order_id)
    .bind(appointment_type)
    .bind(title)
    .bind(date)
    .bind(time_start)
    .bind(time_end)
    .bind(location)
    .bind(category)
    .bind(notes)
    .bind(recurrence_series_id)
    .bind(recurrence_frequency)
    .bind(recurrence_interval)
    .bind(recurrence_count)
    .bind(recurrence_until)
    .bind(recurrence_end_mode)
    .bind(recurrence_index)
    .bind(created_by)
    .bind(interpreter_response)
    .bind(care_path_kind)
    .bind(is_online)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| {
        if let Some(resp) = appointment_write_error_response(&e) {
            return resp;
        }
        tracing::error!(error = %e, appointment_id = %appointment_id, "insert appointment occurrence");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })
}

pub(super) async fn split_appointment_series_from_occurrence(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    source_series_id: Uuid,
    new_series_id: Uuid,
    split_from_index: i32,
) -> Result<Option<Uuid>, axum::response::Response> {
    if split_from_index <= 0 || source_series_id == new_series_id {
        return Ok(None);
    }

    let rows_affected = sqlx::query(
        r#"UPDATE appointments
           SET recurrence_series_id = $2,
               recurrence_parent_series_id = $1,
               recurrence_split_from_appointment_id = $2,
               recurrence_split_from_index = $3
           WHERE recurrence_series_id = $1
             AND recurrence_index >= $3"#,
    )
    .bind(source_series_id)
    .bind(new_series_id)
    .bind(split_from_index)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            source_series_id = %source_series_id,
            new_series_id = %new_series_id,
            split_from_index,
            "split appointment series"
        );
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .rows_affected();

    if rows_affected == 0 {
        return Err(err(
            StatusCode::CONFLICT,
            "No appointments remain to split from this occurrence",
        ));
    }

    recompute_appointment_series_metadata(tx, source_series_id).await?;
    recompute_appointment_series_metadata(tx, new_series_id).await?;

    Ok(Some(new_series_id))
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_recurrence_from_fields(
    recurrence_frequency: Option<&str>,
    recurrence_interval: Option<i32>,
    recurrence_count: Option<i32>,
    recurrence_until: Option<&str>,
    start_date: chrono::NaiveDate,
) -> Result<Option<AppointmentRecurrence>, axum::response::Response> {
    let has_frequency = recurrence_frequency
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false);
    let has_other_fields = recurrence_interval.is_some()
        || recurrence_count.is_some()
        || recurrence_until
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false);

    if !has_frequency {
        if has_other_fields {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recurrence_frequency is required when recurrence fields are provided",
            ));
        }
        return Ok(None);
    }

    let frequency = recurrence_frequency
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if !is_valid_recurrence_frequency(&frequency) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence_frequency must be daily, weekly or monthly",
        ));
    }

    let interval = recurrence_interval.unwrap_or(1);
    if interval <= 0 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence_interval must be greater than 0",
        ));
    }

    let count = match recurrence_count {
        Some(value) if value < 2 => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recurrence_count must be at least 2 when recurrence is enabled",
            ));
        }
        Some(value) if value > 90 => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recurrence_count cannot exceed 90 appointments",
            ));
        }
        value => value,
    };

    let until = match recurrence_until {
        Some(raw) if !raw.trim().is_empty() => {
            match chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
                Ok(value) => {
                    if value <= start_date {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "recurrence_until must be later than the first appointment date",
                        ));
                    }
                    if value > start_date + chrono::Days::new(365) {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "recurrence_until cannot be more than 365 days after the first appointment",
                        ));
                    }
                    Some(value)
                }
                Err(_) => {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invalid recurrence_until (YYYY-MM-DD)",
                    ));
                }
            }
        }
        _ => None,
    };

    if count.is_none() && until.is_none() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence_count or recurrence_until is required when recurrence is enabled",
        ));
    }
    if count.is_some() && until.is_some() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Use exactly one recurrence end condition: recurrence_count or recurrence_until",
        ));
    }

    Ok(Some(AppointmentRecurrence {
        frequency,
        interval,
        count,
        until,
        end_mode: if count.is_some() {
            "count".to_string()
        } else {
            "until".to_string()
        },
    }))
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_appointment_recurrence(
    body: &CreateAppointment,
    start_date: chrono::NaiveDate,
) -> Result<Option<AppointmentRecurrence>, axum::response::Response> {
    parse_recurrence_from_fields(
        body.recurrence_frequency.as_deref(),
        body.recurrence_interval,
        body.recurrence_count,
        body.recurrence_until.as_deref(),
        start_date,
    )
}

pub(super) fn advance_recurrence_date(
    value: chrono::NaiveDate,
    frequency: &str,
    interval: i32,
) -> Option<chrono::NaiveDate> {
    match frequency {
        "daily" => value.checked_add_days(chrono::Days::new(interval as u64)),
        "weekly" => value.checked_add_days(chrono::Days::new((interval as u64) * 7)),
        "monthly" => value.checked_add_months(chrono::Months::new(interval as u32)),
        _ => None,
    }
}

pub(super) fn build_monthly_recurrence_date(
    start_date: chrono::NaiveDate,
    occurrence_index: i32,
    interval: i32,
) -> Option<chrono::NaiveDate> {
    let total_month_offset = occurrence_index.checked_mul(interval)?;
    let absolute_month = start_date.month0() as i32 + total_month_offset;
    let year = start_date.year() + absolute_month.div_euclid(12);
    let month0 = absolute_month.rem_euclid(12) as u32;
    let month = month0 + 1;
    chrono::NaiveDate::from_ymd_opt(year, month, 1)?;
    let next_month_start = if month == 12 {
        chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)?
    } else {
        chrono::NaiveDate::from_ymd_opt(year, month + 1, 1)?
    };
    let last_day = (next_month_start - chrono::Days::new(1)).day();
    chrono::NaiveDate::from_ymd_opt(year, month, start_date.day().min(last_day))
}

#[allow(clippy::result_large_err)]
pub(super) fn build_recurrence_dates(
    start_date: chrono::NaiveDate,
    recurrence: Option<&AppointmentRecurrence>,
) -> Result<Vec<chrono::NaiveDate>, axum::response::Response> {
    const MAX_RECURRING_APPOINTMENTS: usize = 90;

    let Some(recurrence) = recurrence else {
        return Ok(vec![start_date]);
    };

    let mut dates = vec![start_date];
    let mut current = start_date;

    loop {
        if let Some(count) = recurrence.count
            && dates.len() >= count as usize
        {
            break;
        }

        let occurrence_index = dates.len() as i32;
        let Some(next_date) = (if recurrence.frequency == "monthly" {
            build_monthly_recurrence_date(start_date, occurrence_index, recurrence.interval)
        } else {
            advance_recurrence_date(current, &recurrence.frequency, recurrence.interval)
        }) else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Failed to calculate recurring appointment dates",
            ));
        };

        if let Some(until) = recurrence.until
            && next_date > until
        {
            break;
        }

        dates.push(next_date);
        current = next_date;

        if dates.len() > MAX_RECURRING_APPOINTMENTS {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Recurring appointment series cannot exceed 90 appointments",
            ));
        }
    }

    if dates.len() < 2 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Recurring appointment settings did not create any additional occurrences",
        ));
    }

    Ok(dates)
}

pub(super) fn merge_conflict_items(
    target: &mut Vec<serde_json::Value>,
    seen_ids: &mut HashSet<String>,
    payload: &serde_json::Value,
) {
    let Some(items) = payload.as_array() else {
        return;
    };

    for item in items {
        let dedupe_key = item
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| item.to_string());
        if seen_ids.insert(dedupe_key) {
            target.push(item.clone());
        }
    }
}

pub(super) fn merge_conflicts_payload(payloads: &[serde_json::Value]) -> serde_json::Value {
    let mut patient_conflicts = Vec::new();
    let mut interpreter_conflicts = Vec::new();
    let mut doctor_conflicts = Vec::new();
    let mut patient_seen = HashSet::new();
    let mut interpreter_seen = HashSet::new();
    let mut doctor_seen = HashSet::new();

    for payload in payloads {
        merge_conflict_items(
            &mut patient_conflicts,
            &mut patient_seen,
            &payload["patient_conflicts"],
        );
        merge_conflict_items(
            &mut interpreter_conflicts,
            &mut interpreter_seen,
            &payload["interpreter_conflicts"],
        );
        merge_conflict_items(
            &mut doctor_conflicts,
            &mut doctor_seen,
            &payload["doctor_conflicts"],
        );
    }

    let patient_conflict_count = patient_conflicts.len();
    let interpreter_conflict_count = interpreter_conflicts.len();
    let doctor_conflict_count = doctor_conflicts.len();

    serde_json::json!({
        "patient_conflict_count": patient_conflict_count,
        "interpreter_conflict_count": interpreter_conflict_count,
        "doctor_conflict_count": doctor_conflict_count,
        "has_conflicts": patient_conflict_count > 0
            || interpreter_conflict_count > 0
            || doctor_conflict_count > 0,
        "patient_conflicts": patient_conflicts,
        "interpreter_conflicts": interpreter_conflicts,
        "doctor_conflicts": doctor_conflicts,
    })
}

pub(super) fn normalize_optional_text(value: Option<String>) -> Option<String> {
    match value {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    }
}

pub fn parse_optional_time(value: Option<&str>) -> Result<Option<chrono::NaiveTime>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::NaiveTime::parse_from_str(raw, "%H:%M")
            .map(Some)
            .map_err(|_| "Invalid time (HH:MM)"),
        _ => Ok(None),
    }
}

pub const APPOINTMENT_MAX_EXTRA_DAYS: i64 = 60;

pub(super) const APPOINTMENT_MULTI_DAY_RECURRENCE_CODE: &str = "appointment_multi_day_recurrence";

pub fn parse_optional_end_date(
    value: Option<&str>,
    date: chrono::NaiveDate,
) -> Result<Option<chrono::NaiveDate>, &'static str> {
    let Some(raw) = value.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    let end_date = chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| "Invalid end_date (YYYY-MM-DD)")?;
    normalize_end_date(date, Some(end_date))
}

pub fn normalize_end_date(
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
) -> Result<Option<chrono::NaiveDate>, &'static str> {
    match end_date {
        None => Ok(None),
        Some(end_date) if end_date == date => Ok(None),
        Some(end_date) if end_date < date => Err("end_date must not be before date"),
        Some(end_date) if (end_date - date).num_days() > APPOINTMENT_MAX_EXTRA_DAYS => {
            Err("end_date must be within 60 days of date")
        }
        Some(end_date) => Ok(Some(end_date)),
    }
}

pub fn appointment_last_day(
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
) -> chrono::NaiveDate {
    end_date.filter(|value| *value > date).unwrap_or(date)
}

pub(super) fn appointment_span_days(
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
) -> impl Iterator<Item = chrono::NaiveDate> {
    let last = appointment_last_day(date, end_date);
    date.iter_days().take_while(move |day| *day <= last)
}

pub fn validate_appointment_time_range(
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    end_date: Option<chrono::NaiveDate>,
) -> Result<(), &'static str> {
    if time_start.is_some() != time_end.is_some() {
        return Err("time_start and time_end must be provided together");
    }
    if let (Some(time_start), Some(time_end)) = (time_start, time_end)
        && end_date.is_none()
        && time_end <= time_start
    {
        return Err(APPOINTMENT_TIME_INVERTED);
    }
    Ok(())
}

pub(super) const APPOINTMENT_TIME_INVERTED: &str = "time_end must be later than time_start";

pub fn appointment_time_range_refusal(message: &str) -> axum::response::Response {
    let code = if message == APPOINTMENT_TIME_INVERTED {
        "appointment_time_inverted"
    } else {
        "appointment_time_pair_required"
    };
    coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppointmentSpan {
    pub date: chrono::NaiveDate,
    pub end_date: Option<chrono::NaiveDate>,
    pub time_start: Option<chrono::NaiveTime>,
    pub time_end: Option<chrono::NaiveTime>,
}

impl AppointmentSpan {
    pub fn new(
        date: chrono::NaiveDate,
        end_date: Option<chrono::NaiveDate>,
        time_start: Option<chrono::NaiveTime>,
        time_end: Option<chrono::NaiveTime>,
    ) -> Self {
        Self {
            date,
            end_date,
            time_start,
            time_end,
        }
    }

    pub fn last_day(&self) -> chrono::NaiveDate {
        appointment_last_day(self.date, self.end_date)
    }

    pub fn bounds(&self) -> (chrono::NaiveDateTime, chrono::NaiveDateTime) {
        let last = self.last_day();
        match (self.time_start, self.time_end) {
            (Some(time_start), Some(time_end)) => {
                (self.date.and_time(time_start), last.and_time(time_end))
            }
            _ => (
                self.date.and_time(chrono::NaiveTime::MIN),
                last.succ_opt()
                    .unwrap_or(last)
                    .and_time(chrono::NaiveTime::MIN),
            ),
        }
    }

    pub fn overlaps(&self, other: &AppointmentSpan) -> bool {
        let (start, end) = self.bounds();
        let (other_start, other_end) = other.bounds();
        start < other_end && other_start < end
    }
}

pub(super) fn appointment_span_from_row(row: &sqlx::postgres::PgRow) -> Option<AppointmentSpan> {
    Some(AppointmentSpan::new(
        row.try_get::<chrono::NaiveDate, _>("date").ok()?,
        row.try_get::<Option<chrono::NaiveDate>, _>("end_date")
            .unwrap_or_default(),
        row.try_get::<Option<chrono::NaiveTime>, _>("time_start")
            .unwrap_or_default(),
        row.try_get::<Option<chrono::NaiveTime>, _>("time_end")
            .unwrap_or_default(),
    ))
}

pub const APPOINTMENT_ALL_DAY_WITH_TIMES: &str = "An all-day appointment has no start or end time";

pub const APPOINTMENT_ONLINE_INVALID_CODE: &str = "appointment_online_invalid";

pub(super) const APPOINTMENT_ONLINE_INVALID_MESSAGE: &str =
    "Only timed medical or non-medical appointments can be marked online";

pub const ONLINE_APPOINTMENT_WINDOW_BEFORE_MINUTES: i64 = 15;

pub const ONLINE_APPOINTMENT_WINDOW_AFTER_MINUTES: i64 = 60;

pub(super) fn appointment_online_invalid_refused() -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "error": APPOINTMENT_ONLINE_INVALID_CODE,
            "code": APPOINTMENT_ONLINE_INVALID_CODE,
            "message": APPOINTMENT_ONLINE_INVALID_MESSAGE,
        })),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
pub fn validate_appointment_online(
    is_online: bool,
    appointment_type: &str,
    all_day: bool,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
) -> Result<(), axum::response::Response> {
    if !is_online {
        return Ok(());
    }
    if matches!(appointment_type, "medical" | "non_medical")
        && !all_day
        && time_start.is_some()
        && time_end.is_some()
    {
        return Ok(());
    }
    Err(appointment_online_invalid_refused())
}

pub fn online_appointment_window_utc(
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
) -> Option<(chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>)> {
    let (Some(time_start), Some(time_end)) = (time_start, time_end) else {
        return None;
    };
    let start_utc = gmed_doc_engine::app_time::from_local(date.and_time(time_start));
    let end_utc = gmed_doc_engine::app_time::from_local(
        appointment_last_day(date, end_date).and_time(time_end),
    );
    Some((
        start_utc - chrono::Duration::minutes(ONLINE_APPOINTMENT_WINDOW_BEFORE_MINUTES),
        end_utc + chrono::Duration::minutes(ONLINE_APPOINTMENT_WINDOW_AFTER_MINUTES),
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn online_appointment_call_allowed_at(
    is_online: bool,
    appointment_type: &str,
    status: &str,
    all_day: bool,
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    now: chrono::DateTime<chrono::Utc>,
) -> bool {
    if !is_online
        || !matches!(appointment_type, "medical" | "non_medical")
        || status == "cancelled"
        || all_day
    {
        return false;
    }
    let Some((window_start, window_end)) =
        online_appointment_window_utc(date, end_date, time_start, time_end)
    else {
        return false;
    };
    now >= window_start && now <= window_end
}

pub(super) fn all_day_with_times_refused() -> axum::response::Response {
    coded_err(
        StatusCode::UNPROCESSABLE_ENTITY,
        "appointment_all_day_with_times",
        APPOINTMENT_ALL_DAY_WITH_TIMES,
    )
}

pub fn ensure_all_day_without_times(
    all_day: bool,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
) -> Result<(), axum::response::Response> {
    if all_day && (time_start.is_some() || time_end.is_some()) {
        return Err(all_day_with_times_refused());
    }
    Ok(())
}

pub(super) fn all_day_recurrence_refused() -> axum::response::Response {
    coded_err(
        StatusCode::UNPROCESSABLE_ENTITY,
        "appointment_all_day_recurrence",
        "An all-day appointment cannot repeat",
    )
}

pub(super) fn multi_day_recurrence_refused() -> axum::response::Response {
    err_with_details(
        StatusCode::UNPROCESSABLE_ENTITY,
        "A visit that ends on a later day cannot be part of a recurring series",
        serde_json::json!({ "code": APPOINTMENT_MULTI_DAY_RECURRENCE_CODE }),
    )
}
