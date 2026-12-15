use super::*;

pub(super) async fn update_appointment<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(mut body): Json<UpdateAppointment>,
    deps: D,
) -> axum::response::Response {
    let PreparedAppointmentUpdate {
        patient_id,
        current_type,
        current_interpreter_needed,
        current_care_path_kind,
        current_status,
        current_checklist_phase,
        current_provider_id,
        current_doctor_id,
        current_owner_user_id,
        current_interpreter_id,
        current_interpreter_response,
        current_title,
        current_date,
        current_end_date,
        current_time_start,
        current_time_end,
        current_location,
        followup_milestone,
        order_id,
        current_category,
        current_notes,
        current_recurrence_series_id,
        current_recurrence_index,
        current_recurrence_frequency,
        current_recurrence_interval,
        current_recurrence_count,
        current_recurrence_until,
        current_recurrence_end_mode,
        current_updated_at,
        recurrence_fields_supplied,
        recurrence_scope,
        appointment_type,
        checklist_phase,
        care_path_kind,
        title,
        requested_additional_doctors,
        owner_user_id,
        date,
        time_start,
        time_end,
        end_date,
        all_day,
        current_is_online,
        is_online,
    } = match prepare_appointment_update(&state, &auth, apt_id, &mut body, &deps).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if recurrence_scope != AppointmentRecurrenceScope::Single {
        let Some(series_id) = current_recurrence_series_id else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Appointment is not recurring",
            );
        };
        if let Err(resp) = acquire_appointment_series_lock(&mut tx, series_id).await {
            return resp;
        }
    }
    let locked_current = match sqlx::query(
        "SELECT status, recurrence_series_id, updated_at FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let locked_status: String = locked_current.try_get("status").unwrap_or_default();
    let locked_recurrence_series_id: Option<Uuid> = locked_current
        .try_get("recurrence_series_id")
        .unwrap_or_default();
    let locked_updated_at: chrono::DateTime<chrono::Utc> =
        match locked_current.try_get("updated_at") {
            Ok(value) => value,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
        };
    if locked_updated_at != current_updated_at
        || locked_status != current_status
        || locked_recurrence_series_id != current_recurrence_series_id
    {
        return err(
            StatusCode::CONFLICT,
            "Appointment changed while it was being edited; reload and retry",
        );
    }
    if matches!(locked_status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Completed or cancelled appointments cannot be rescheduled",
        );
    }
    if recurrence_scope != AppointmentRecurrenceScope::Single
        && let Err(resp) = defer_appointment_schedule_constraints(&mut tx).await
    {
        return resp;
    }
    let location = match body.location.clone() {
        Some(value) => normalize_optional_text(value),
        None => current_location.clone(),
    };
    let category = match body.category.clone() {
        Some(value) => normalize_optional_text(value),
        None => current_category.clone(),
    };
    let notes = match body.notes.clone() {
        Some(value) => normalize_optional_text(value),
        None => current_notes.clone(),
    };
    let shift_days = date.signed_duration_since(current_date).num_days();
    let mut effective_series_id = current_recurrence_series_id;
    let split_performed = if recurrence_scope == AppointmentRecurrenceScope::Following {
        match current_recurrence_series_id {
            Some(series_id) => match split_appointment_series_from_occurrence(
                &mut tx,
                series_id,
                apt_id,
                current_recurrence_index,
            )
            .await
            {
                Ok(Some(new_series_id)) => {
                    effective_series_id = Some(new_series_id);
                    true
                }
                Ok(None) => false,
                Err(resp) => return resp,
            },
            None => false,
        }
    } else {
        false
    };
    let targets = if recurrence_scope != AppointmentRecurrenceScope::Single {
        let series_id = match effective_series_id {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Series scope is only available for recurring appointments",
                );
            }
        };
        let rows = match sqlx::query(
            r#"SELECT id, patient_id, recurrence_index, provider_id, doctor_id,
                      interpreter_id, interpreter_response, title, date, end_date, time_start, time_end,
                      location
               FROM appointments
               WHERE recurrence_series_id = $1
                 AND status NOT IN ('completed', 'cancelled')
               ORDER BY date, recurrence_index, created_at"#,
        )
        .bind(series_id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, series_id = %series_id, "load appointment series for update");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if rows.is_empty() {
            return err(
                StatusCode::CONFLICT,
                "No active appointments remain in this series",
            );
        }
        let mut parsed = Vec::with_capacity(rows.len());
        for row in rows {
            let id: Uuid = match row.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let target_patient_id: Uuid = match row.try_get("patient_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let row_date: chrono::NaiveDate = match row.try_get("date") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            parsed.push(AppointmentUpdateTarget {
                id,
                patient_id: target_patient_id,
                provider_id: row.try_get("provider_id").unwrap_or_default(),
                doctor_id: row.try_get("doctor_id").unwrap_or_default(),
                interpreter_id: row.try_get("interpreter_id").unwrap_or_default(),
                interpreter_response: row.try_get("interpreter_response").unwrap_or_default(),
                date: row_date,
                end_date: row.try_get("end_date").unwrap_or_default(),
                time_start: row.try_get("time_start").unwrap_or_default(),
                time_end: row.try_get("time_end").unwrap_or_default(),
                location: row.try_get("location").unwrap_or_default(),
            });
        }
        parsed
    } else {
        vec![AppointmentUpdateTarget {
            id: apt_id,
            patient_id,
            provider_id: current_provider_id,
            doctor_id: current_doctor_id,
            interpreter_id: current_interpreter_id,
            interpreter_response: current_interpreter_response.clone(),
            date: current_date,
            end_date: current_end_date,
            time_start: current_time_start,
            time_end: current_time_end,
            location: current_location.clone(),
        }]
    };
    let terminal_occurrence_count = if recurrence_scope != AppointmentRecurrenceScope::Single {
        let series_id = match effective_series_id {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Appointment is not recurring",
                );
            }
        };
        match sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)::bigint
               FROM appointments
               WHERE recurrence_series_id = $1
                 AND status IN ('completed', 'cancelled')"#,
        )
        .bind(series_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(value) => value as usize,
            Err(e) => {
                tracing::error!(error = %e, series_id = %series_id, "count terminal recurring appointments");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        0
    };
    let recurrence_anchor_date = if recurrence_scope == AppointmentRecurrenceScope::Series {
        match targets.first().and_then(|target| {
            target
                .date
                .checked_add_signed(chrono::Duration::days(shift_days))
        }) {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Failed to calculate recurring appointment dates",
                );
            }
        }
    } else {
        date
    };
    let explicit_recurrence_end_supplied =
        body.recurrence_count.is_some() || body.recurrence_until.is_some();
    let (requested_recurrence_count, requested_recurrence_until) =
        if explicit_recurrence_end_supplied {
            (
                body.recurrence_count.unwrap_or(None),
                body.recurrence_until.clone().unwrap_or(None),
            )
        } else {
            match current_recurrence_end_mode.as_deref() {
                Some("until") => (
                    None,
                    current_recurrence_until.map(|value| value.to_string()),
                ),
                _ => (current_recurrence_count, None),
            }
        };
    let recurrence_rule =
        if recurrence_scope != AppointmentRecurrenceScope::Single && recurrence_fields_supplied {
            match parse_recurrence_from_fields(
                body.recurrence_frequency
                    .as_deref()
                    .or(current_recurrence_frequency.as_deref()),
                body.recurrence_interval.or(current_recurrence_interval),
                requested_recurrence_count,
                requested_recurrence_until.as_deref(),
                recurrence_anchor_date,
            ) {
                Ok(Some(value)) => Some(value),
                Ok(None) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "recurrence rule updates require recurring settings",
                    );
                }
                Err(resp) => return resp,
            }
        } else {
            None
        };
    let recurrence_dates = if let Some(ref recurrence) = recurrence_rule {
        if let Some(total_count) = recurrence.count {
            let desired_active_count =
                (total_count as usize).saturating_sub(terminal_occurrence_count);
            if desired_active_count == 0 {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "recurrence_count must include at least one non-terminal occurrence",
                );
            }
            if desired_active_count == 1 {
                vec![recurrence_anchor_date]
            } else {
                let mut active_rule = recurrence.clone();
                active_rule.count = Some(desired_active_count as i32);
                active_rule.until = None;
                match build_recurrence_dates(recurrence_anchor_date, Some(&active_rule)) {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
        } else {
            match build_recurrence_dates(recurrence_anchor_date, Some(recurrence)) {
                Ok(value) => value,
                Err(resp) => return resp,
            }
        }
    } else {
        Vec::new()
    };
    let resolved_recurrence_frequency = recurrence_rule
        .as_ref()
        .map(|value| value.frequency.as_str())
        .or(current_recurrence_frequency.as_deref());
    let resolved_recurrence_interval = recurrence_rule
        .as_ref()
        .map(|value| value.interval)
        .or(current_recurrence_interval);
    let resolved_recurrence_count = if let Some(ref recurrence) = recurrence_rule {
        recurrence.count
    } else {
        current_recurrence_count
    };
    let resolved_recurrence_until_date = if let Some(ref recurrence) = recurrence_rule {
        recurrence.until
    } else {
        current_recurrence_until
    };
    let resolved_recurrence_end_mode = recurrence_rule
        .as_ref()
        .map(|value| value.end_mode.as_str())
        .or(current_recurrence_end_mode.as_deref());

    let keep_count = if recurrence_dates.is_empty() {
        targets.len()
    } else {
        recurrence_dates.len().min(targets.len())
    };
    let mut booked_pairs: Vec<booking_links::BookingPair> = Vec::new();
    let mut updated_targets = Vec::new();
    let mut created_targets = Vec::new();
    let mut cancelled_target_ids = Vec::new();
    let mut rescheduled_target_ids = Vec::new();
    let mut archived_series_id = None;
    let mut notifications = Vec::new();
    let mut booked_notices: Vec<BookingNoticeTarget> = Vec::new();
    let mut unbooked_notices: Vec<BookingNoticeTarget> = Vec::new();
    let mut rescheduled_notices: Vec<BookingNoticeTarget> = Vec::new();
    let target_ids: Vec<Uuid> = targets.iter().map(|target| target.id).collect();
    let existing_additional_by_target =
        match load_appointments_additional_doctors_in_tx(&mut tx, &target_ids).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let mut current_additional_doctors_changed = false;
    let mut effective_additional_by_target: HashMap<Uuid, Vec<AdditionalAppointmentDoctorInput>> =
        HashMap::with_capacity(targets.len());
    let portal_visible_before: HashSet<Uuid> = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM appointments
           WHERE id = ANY($1)
             AND appointment_type <> 'internal'
             AND portal_released_at IS NOT NULL"#,
    )
    .bind(&target_ids)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows.into_iter().collect(),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load portal-visible appointment targets");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let mut patient_moved: Vec<PatientAppointmentChange> = Vec::new();
    let mut patient_added: Vec<PatientAppointmentChange> = Vec::new();
    let reported_target_ids: std::collections::HashSet<Uuid> = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT DISTINCT report.appointment_id
           FROM interpreter_reports report
           WHERE report.appointment_id = ANY($1)
             AND report.approval_status IN ('pending', 'approved')"#,
    )
    .bind(&target_ids)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows.into_iter().collect(),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load reported appointment targets");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let today = berlin_today();
    for (index, target) in targets.iter().take(keep_count).enumerate() {
        let target_date = if let Some(value) = recurrence_dates.get(index).copied() {
            value
        } else if recurrence_scope != AppointmentRecurrenceScope::Single {
            match target
                .date
                .checked_add_signed(chrono::Duration::days(shift_days))
            {
                Some(value) => value,
                None => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Failed to calculate recurring appointment dates",
                    );
                }
            }
        } else {
            date
        };
        if (target_date != target.date || end_date != target.end_date)
            && reported_target_ids.contains(&target.id)
            && completion_precedes_appointment_date(
                appointment_last_day(target_date, end_date),
                today,
            )
        {
            return err_with_details(
                StatusCode::UNPROCESSABLE_ENTITY,
                "An appointment with an interpreter report cannot be moved to a future date",
                serde_json::json!({
                    "code": APPOINTMENT_REPORTED_FUTURE_DATE_CODE,
                    "appointment_id": target.id,
                    "appointment_date": appointment_last_day(target_date, end_date),
                    "today": today,
                }),
            );
        }
        let target_existing_additional = existing_additional_by_target
            .get(&target.id)
            .cloned()
            .unwrap_or_default();
        let target_next_additional: Vec<AdditionalAppointmentDoctorInput> =
            match &requested_additional_doctors {
                Some(list) => list.clone(),
                None => target_existing_additional
                    .iter()
                    .filter(|item| Some(item.doctor_id) != body.doctor_id)
                    .cloned()
                    .collect(),
            };
        let additional_doctors_changed = target_existing_additional != target_next_additional;
        if target.id == apt_id {
            current_additional_doctors_changed = additional_doctors_changed;
        }
        let target_doctor_ids =
            collect_appointment_doctor_ids(body.doctor_id, &target_next_additional);
        let schedule_changed = target.provider_id != body.provider_id
            || target.doctor_id != body.doctor_id
            || additional_doctors_changed
            || target.date != target_date
            || target.end_date != end_date
            || target.time_start != time_start
            || target.time_end != time_end
            || target.location != location
            || recurrence_rule.is_some();
        let interpreter_changed = target.interpreter_id != body.interpreter_id;
        if interpreter_changed && target.interpreter_id.is_some() {
            match sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1 FROM interpreter_reports r
                       WHERE r.appointment_id = $1
                         AND r.approval_status = 'approved'
                         AND r.billing_reversed_at IS NULL
                   )"#,
            )
            .bind(target.id)
            .fetch_one(&mut *tx)
            .await
            {
                Ok(false) => {}
                Ok(true) => {
                    return err(
                        StatusCode::CONFLICT,
                        "An approved interpreter report already exists for this appointment; reverse its billing before changing the interpreter",
                    );
                }
                Err(e) => {
                    tracing::error!(error = %e, appointment_id = %target.id, "check approved interpreter reports before changing interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        let reported = reported_target_ids.contains(&target.id);
        let interpreter_response = match body.interpreter_id {
            Some(_) if !interpreter_changed && reported => target.interpreter_response.as_deref(),
            Some(_)
                if !interpreter_changed
                    && target.interpreter_response.as_deref() == Some("declined") =>
            {
                Some("declined")
            }
            Some(id) if interpreter_changed || schedule_changed => {
                initial_interpreter_response(&auth, Some(id))
            }
            Some(_) => target.interpreter_response.as_deref(),
            None => None,
        };
        let overlap_interpreter_id = if interpreter_response == Some("declined") {
            None
        } else {
            body.interpreter_id
        };

        if let Err(resp) = acquire_appointment_schedule_locks(
            &mut tx,
            target.patient_id,
            body.interpreter_id,
            &target_doctor_ids,
            target_date,
            end_date,
        )
        .await
        {
            return resp;
        }
        if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
            &mut tx,
            &auth,
            target.patient_id,
            overlap_interpreter_id,
            &target_doctor_ids,
            target_date,
            end_date,
            time_start,
            time_end,
            &target_ids,
            all_day,
        )
        .await
        {
            return resp;
        }

        match sqlx::query(
            r#"UPDATE appointments
               SET provider_id = $2,
                   doctor_id = $3,
                   owner_user_id = $4,
                   interpreter_id = $5,
                   title = $6,
                   date = $7,
                   time_start = $8,
                   time_end = $9,
                   location = $10,
                   interpreter_response = $11,
                   interpreter_response_comment = CASE
                       WHEN $11::text IS DISTINCT FROM interpreter_response THEN NULL
                       ELSE interpreter_response_comment
                   END,
                   care_path_kind = $12,
                   recurrence_frequency = $13,
                   recurrence_interval = $14,
                   recurrence_count = $15,
                   recurrence_until = $16,
                   recurrence_end_mode = $17,
                   appointment_type = $18,
                   checklist_phase = $19,
                   category = $20,
                   notes = $21,
                   order_id = $22,
                   followup_milestone = $23,
                   end_date = $24,
                   all_day = $26,
                   is_online = $27,
                   -- «Подтверждён» means the clinic confirmed this slot: a
                   -- visit moved to another day, time, clinic or doctor is
                   -- planned again (owner rule, QA 2026-11-30 D-6).
                   status = CASE
                       WHEN $25 AND status = 'confirmed' THEN 'planned'
                       ELSE status
                   END,
                   -- Out of an order (or internal) there is no plan to
                   -- release: an unreleased visit becomes visible as any other.
                   portal_released_at = CASE
                       WHEN portal_released_at IS NULL
                            AND ($22::uuid IS NULL OR $18 = 'internal') THEN now()
                       ELSE portal_released_at
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(target.id)
        .bind(body.provider_id)
        .bind(body.doctor_id)
        .bind(owner_user_id)
        .bind(body.interpreter_id)
        .bind(&title)
        .bind(target_date)
        .bind(time_start)
        .bind(time_end)
        .bind(&location)
        .bind(interpreter_response)
        .bind(&care_path_kind)
        .bind(resolved_recurrence_frequency)
        .bind(resolved_recurrence_interval)
        .bind(resolved_recurrence_count)
        .bind(resolved_recurrence_until_date)
        .bind(resolved_recurrence_end_mode)
        .bind(&appointment_type)
        .bind(&checklist_phase)
        .bind(&category)
        .bind(&notes)
        .bind(order_id)
        .bind(&followup_milestone)
        .bind(end_date)
        .bind(
            target.date != target_date
                || target.end_date != end_date
                || target.time_start != time_start
                || target.time_end != time_end
                || target.provider_id != body.provider_id
                || target.doctor_id != body.doctor_id
                || additional_doctors_changed,
        )
        .bind(all_day)
        .bind(is_online)
        .execute(&mut *tx)
        .await
        {
            Ok(result) if result.rows_affected() > 0 => {}
            Ok(_) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
            Err(e) => {
                if let Some(resp) = appointment_write_error_response(&e) {
                    return resp;
                }
                tracing::error!(error = %e, appointment_id = %target.id, "update appointment");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
        if (requested_additional_doctors.is_some() || additional_doctors_changed)
            && let Err(resp) = replace_appointment_additional_doctors_in_tx(
                &mut tx,
                target.id,
                &target_next_additional,
                auth.user_id,
            )
            .await
        {
            return resp;
        }
        effective_additional_by_target.insert(target.id, target_next_additional);

        if interpreter_changed && let Some(previous_interpreter_id) = target.interpreter_id {
            match reject_pending_reports_in_tx(
                &mut tx,
                &[target.id],
                auth.user_id,
                ReportAutoRejection::InterpreterChanged,
            )
            .await
            {
                Ok(value) => notifications.extend(value),
                Err(resp) => return resp,
            }
            if let Err(resp) = close_unbooked_interpreter_reminders_in_tx(
                &mut tx,
                target.id,
                previous_interpreter_id,
            )
            .await
            {
                return resp;
            }
            if target.interpreter_response.as_deref() != Some("declined") {
                unbooked_notices.push(BookingNoticeTarget::new(target.id, previous_interpreter_id));
            }
        }
        if let Some(interpreter_id) = body.interpreter_id {
            if interpreter_changed {
                booked_notices.push(BookingNoticeTarget::new(target.id, interpreter_id));
            } else if interpreter_response != Some("declined")
                && (target.date != target_date
                    || target.end_date != end_date
                    || target.time_start != time_start
                    || target.time_end != time_end
                    || target.location != location
                    || target.provider_id != body.provider_id
                    || target.doctor_id != body.doctor_id
                    || additional_doctors_changed)
            {
                rescheduled_notices.push(BookingNoticeTarget {
                    appointment_id: target.id,
                    interpreter_id,
                    extra: serde_json::json!({
                        "previous_date": target.date,
                        "previous_end_date": target.end_date,
                        "previous_time_start": target.time_start.map(|value| value.format("%H:%M").to_string()),
                        "previous_time_end": target.time_end.map(|value| value.format("%H:%M").to_string()),
                        "previous_location": target.location,
                        "response_reset": interpreter_response == Some("pending")
                            && target.interpreter_response.as_deref() != Some("pending"),
                    }),
                });
            }
        }
        if let Some(interpreter_id) = body.interpreter_id
            && (interpreter_changed || schedule_changed)
            && interpreter_response != Some("declined")
        {
            booked_pairs.push((target.patient_id, interpreter_id));
        }
        if !portal_visible_before.contains(&target.id) {
            patient_added.push(PatientAppointmentChange::new(target.id));
        } else if target.date != target_date || target.time_start != time_start {
            patient_moved.push(PatientAppointmentChange {
                appointment_id: target.id,
                previous: Some((target.date, target.time_start)),
            });
        }
        if schedule_changed {
            rescheduled_target_ids.push(target.id);
        }
        updated_targets.push((target.id, target.patient_id, target_date));
    }
    if !recurrence_dates.is_empty() && recurrence_dates.len() > targets.len() {
        let recurrence_series_id = match effective_series_id {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Series scope is only available for recurring appointments",
                );
            }
        };
        if let Some(series_order_id) = order_id {
            let paused = match sqlx::query_scalar::<_, bool>(
                "SELECT status = 'paused' FROM orders WHERE id = $1",
            )
            .bind(series_order_id)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(value) => value.unwrap_or(false),
                Err(e) => {
                    tracing::error!(error = %e, order_id = %series_order_id, "Failed to load order status for series extension");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate appointment order",
                    );
                }
            };
            if paused {
                return deps.order_paused_for_new_work();
            }
        }
        let extension_additional: Vec<AdditionalAppointmentDoctorInput> =
            match &requested_additional_doctors {
                Some(list) => list.clone(),
                None => existing_additional_by_target
                    .get(&apt_id)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|item| Some(item.doctor_id) != body.doctor_id)
                    .collect(),
            };
        let extension_doctor_ids =
            collect_appointment_doctor_ids(body.doctor_id, &extension_additional);
        for target_date in recurrence_dates.iter().skip(targets.len()).copied() {
            if let Err(resp) = acquire_appointment_schedule_locks(
                &mut tx,
                patient_id,
                body.interpreter_id,
                &extension_doctor_ids,
                target_date,
                None,
            )
            .await
            {
                return resp;
            }
            if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
                &mut tx,
                &auth,
                patient_id,
                body.interpreter_id,
                &extension_doctor_ids,
                target_date,
                None,
                time_start,
                time_end,
                &[],
                false,
            )
            .await
            {
                return resp;
            }

            let appointment_id = Uuid::new_v4();
            if let Err(resp) = insert_appointment_occurrence(
                &mut tx,
                appointment_id,
                patient_id,
                body.provider_id,
                body.doctor_id,
                owner_user_id,
                body.interpreter_id,
                order_id,
                &appointment_type,
                &title,
                target_date,
                time_start,
                time_end,
                location.as_deref(),
                category.as_deref(),
                notes.as_deref(),
                Some(recurrence_series_id),
                resolved_recurrence_frequency,
                resolved_recurrence_interval,
                resolved_recurrence_count,
                resolved_recurrence_until_date,
                resolved_recurrence_end_mode,
                0,
                auth.user_id,
                initial_interpreter_response(&auth, body.interpreter_id),
                &care_path_kind,
                is_online,
            )
            .await
            {
                return resp;
            }
            if !extension_additional.is_empty()
                && let Err(resp) = replace_appointment_additional_doctors_in_tx(
                    &mut tx,
                    appointment_id,
                    &extension_additional,
                    auth.user_id,
                )
                .await
            {
                return resp;
            }
            effective_additional_by_target.insert(appointment_id, extension_additional.clone());
            if let Some(interpreter_id) = body.interpreter_id {
                booked_pairs.push((patient_id, interpreter_id));
                booked_notices.push(BookingNoticeTarget::new(appointment_id, interpreter_id));
            }
            patient_added.push(PatientAppointmentChange::new(appointment_id));
            updated_targets.push((appointment_id, patient_id, target_date));
            created_targets.push((appointment_id, patient_id, target_date));
        }
    }
    if !recurrence_dates.is_empty() && recurrence_dates.len() < targets.len() {
        let trimmed_targets = &targets[recurrence_dates.len()..];
        let trimmed_ids: Vec<Uuid> = trimmed_targets.iter().map(|target| target.id).collect();
        if let Err(resp) =
            ensure_no_billed_reports_before_cancel_in_tx(&mut tx, &trimmed_ids, &deps).await
        {
            return resp;
        }
        if let Some(root) = trimmed_targets.first() {
            let archive_root_id = root.id;
            archived_series_id = Some(archive_root_id);
            for target in trimmed_targets {
                cancelled_target_ids.push(target.id);
                match sqlx::query(
                    r#"UPDATE appointments
                       SET status = 'cancelled',
                           recurrence_series_id = $2,
                           recurrence_parent_series_id = $3,
                           recurrence_split_from_appointment_id = $4,
                           recurrence_split_from_index = $5,
                           recurrence_frequency = $6,
                           recurrence_interval = $7,
                           recurrence_count = $8,
                           recurrence_until = $9,
                           recurrence_end_mode = $10
                       WHERE id = $1"#,
                )
                .bind(target.id)
                .bind(archive_root_id)
                .bind(effective_series_id)
                .bind(archive_root_id)
                .bind(recurrence_dates.len() as i32)
                .bind(resolved_recurrence_frequency)
                .bind(resolved_recurrence_interval)
                .bind(resolved_recurrence_count)
                .bind(resolved_recurrence_until_date)
                .bind(resolved_recurrence_end_mode)
                .execute(&mut *tx)
                .await
                {
                    Ok(result) if result.rows_affected() > 0 => {}
                    Ok(_) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
                    Err(e) => {
                        if let Some(resp) = appointment_write_error_response(&e) {
                            return resp;
                        }
                        tracing::error!(error = %e, appointment_id = %target.id, "archive trimmed recurring appointment tail");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            }
        }
    }
    let mut closed_artifacts = ClosedAppointmentArtifacts::default();
    if !cancelled_target_ids.is_empty() {
        match reject_pending_reports_for_cancelled_appointments_in_tx(
            &mut tx,
            &cancelled_target_ids,
            auth.user_id,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
        match notify_interpreters_of_cancellation_in_tx(
            &mut tx,
            &cancelled_target_ids,
            auth.user_id,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
        match close_terminal_appointment_artifacts_in_tx(
            &mut tx,
            &cancelled_target_ids,
            auth.user_id,
        )
        .await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
        match close_auto_concierge_artifacts_in_tx(&mut tx, &cancelled_target_ids, auth.user_id)
            .await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
        if let Err(resp) = cancel_planned_medical_lines_for_cancelled_appointments_in_tx(
            &mut tx,
            &cancelled_target_ids,
            auth.user_id,
            &deps,
        )
        .await
        {
            return resp;
        }
    }
    let updated_target_ids: Vec<Uuid> = updated_targets.iter().map(|(id, _, _)| *id).collect();
    let mut booking_decision_notifications = Vec::new();
    if current_type == "non_medical" && appointment_type != "non_medical" {
        match close_auto_concierge_artifacts_in_tx(&mut tx, &updated_target_ids, auth.user_id).await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
    } else if appointment_type == "non_medical" {
        let reactivate_service = current_type != "non_medical";
        for (target_id, _, target_date) in &updated_targets {
            if let Err(resp) = reconcile_auto_concierge_schedule_in_tx(
                &mut tx,
                *target_id,
                body.provider_id,
                &title,
                *target_date,
                end_date,
                time_start,
                time_end,
                reactivate_service,
                auth.user_id,
            )
            .await
            {
                return resp;
            }
        }
    }
    if !rescheduled_target_ids.is_empty() {
        match sqlx::query(
            r#"UPDATE concierge_services
               SET booking_decision_required_at = now(),
                   updated_at = now()
               WHERE appointment_id = ANY($1)
                 AND status IN ('booked', 'confirmed', 'in_service')
                 AND booking_decision_required_at IS NULL
               RETURNING id, patient_id, title, assigned_concierge_id"#,
        )
        .bind(&rescheduled_target_ids)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(flagged_rows) => {
                for svc in flagged_rows {
                    if let Some(concierge_id) = svc
                        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
                        .unwrap_or_default()
                    {
                        let svc_id: Uuid = svc.try_get("id").unwrap_or_default();
                        let svc_patient_id: Option<Uuid> =
                            svc.try_get("patient_id").unwrap_or_default();
                        let svc_title: String = svc.try_get("title").unwrap_or_default();
                        if let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
                            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id)
                               VALUES ($1, 'concierge_booking_decision', $2, $3, 'concierge_service', $4, $5)
                               RETURNING id"#,
                        )
                        .bind(concierge_id)
                        .bind(format!("Booking decision needed: {svc_title}"))
                        .bind(format!(
                            "The linked appointment \"{title}\" was rescheduled. Review partner booking \"{svc_title}\" to confirm or adjust dates."
                        ))
                        .bind(svc_id)
                        .bind(svc_patient_id)
                        .fetch_one(&mut *tx)
                        .await
                        {
                            booking_decision_notifications.push(
                                gmed_mod_concierge::concierge_service_tasks::PendingBookingDecisionNotification {
                                    id: notification_id,
                                    user_id: concierge_id,
                                    service_id: svc_id,
                                },
                            );
                        }
                    }
                }
            }
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "flag booked concierge services on appointment reschedule");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let mut impacted_series_ids = Vec::new();
    if let Some(series_id) = effective_series_id {
        impacted_series_ids.push(series_id);
    }
    if let Some(series_id) = archived_series_id
        && !impacted_series_ids.contains(&series_id)
    {
        impacted_series_ids.push(series_id);
    }
    if split_performed
        && let Some(series_id) = current_recurrence_series_id
        && !impacted_series_ids.contains(&series_id)
    {
        impacted_series_ids.push(series_id);
    }
    for series_id in impacted_series_ids {
        if let Err(resp) = recompute_appointment_series_metadata(&mut tx, series_id).await {
            return resp;
        }
    }
    let previous_pairs: Vec<booking_links::BookingPair> = targets
        .iter()
        .filter_map(|target| target.interpreter_id.map(|id| (target.patient_id, id)))
        .collect();
    if let Err(e) =
        booking_links::grant_in_tx(&mut tx, &booked_pairs, auth.user_id, "update_appointment").await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: link booked interpreter");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = booking_links::end_unbooked_in_tx(
        &mut tx,
        &previous_pairs,
        Some(auth.user_id),
        "update_appointment",
    )
    .await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: end interpreter patient links");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    for (notice, targets) in [
        (InterpreterBookingNotice::Unbooked, unbooked_notices),
        (InterpreterBookingNotice::Booked, booked_notices),
        (InterpreterBookingNotice::Rescheduled, rescheduled_notices),
    ] {
        match insert_interpreter_booking_notifications(
            &mut tx,
            notice,
            &one_notice_per_interpreter(targets),
            auth.user_id,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, notice = notice.kind(), "update appointment: notify interpreters");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let patient_notice: Option<(PatientAppointmentNotice, Vec<PatientAppointmentChange>)> =
        if !patient_moved.is_empty() {
            Some((PatientAppointmentNotice::Rescheduled, patient_moved))
        } else if !cancelled_target_ids.is_empty() {
            Some((
                PatientAppointmentNotice::Cancelled,
                cancelled_target_ids
                    .iter()
                    .map(|id| PatientAppointmentChange::new(*id))
                    .collect(),
            ))
        } else if !patient_added.is_empty() {
            Some((PatientAppointmentNotice::Added, patient_added))
        } else {
            None
        };
    let requested_interpreter_needed = if body.interpreter_id.is_some() {
        Some(true)
    } else {
        body.interpreter_needed
    };
    if !created_targets.is_empty() {
        let created_ids: Vec<Uuid> = created_targets.iter().map(|(id, _, _)| *id).collect();
        let inherited_interpreter_needed =
            requested_interpreter_needed.or(current_interpreter_needed);
        if (followup_milestone.is_some() || inherited_interpreter_needed.is_some())
            && let Err(e) = sqlx::query(
                "UPDATE appointments
                 SET followup_milestone = $2,
                     interpreter_needed = COALESCE($3, interpreter_needed)
                 WHERE id = ANY($1)",
            )
            .bind(&created_ids)
            .bind(&followup_milestone)
            .bind(inherited_interpreter_needed)
            .execute(&mut *tx)
            .await
        {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: propagate extended series metadata");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Some(interpreter_needed) = requested_interpreter_needed {
        let marked_ids: Vec<Uuid> = updated_targets
            .iter()
            .map(|(target_id, _, _)| *target_id)
            .collect();
        if let Err(e) =
            sqlx::query("UPDATE appointments SET interpreter_needed = $2 WHERE id = ANY($1)")
                .bind(&marked_ids)
                .bind(interpreter_needed)
                .execute(&mut *tx)
                .await
        {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: interpreter needed mark");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if body.patient_plan_text.is_some() || body.patient_preparation_note.is_some() {
        let set_plan_text = body.patient_plan_text.is_some();
        let plan_text = normalize_optional_text(body.patient_plan_text.clone().flatten());
        let set_preparation_note = body.patient_preparation_note.is_some();
        let preparation_note =
            normalize_optional_text(body.patient_preparation_note.clone().flatten());
        if let Err(e) = sqlx::query(
            r#"UPDATE appointments
               SET patient_plan_text = CASE WHEN $2 THEN $3 ELSE patient_plan_text END,
                   patient_preparation_note = CASE WHEN $4 THEN $5 ELSE patient_preparation_note END
               WHERE id = $1"#,
        )
        .bind(apt_id)
        .bind(set_plan_text)
        .bind(plan_text)
        .bind(set_preparation_note)
        .bind(preparation_note)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: patient plan texts");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Some((patient_notice, patient_changes)) = patient_notice {
        match insert_patient_appointment_notifications(
            &mut tx,
            patient_notice,
            &patient_changes,
            auth.user_id,
            true,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, notice = patient_notice.kind(), "update appointment: notify patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let now = chrono::Utc::now();
    let mut video_call_close_ids: Vec<Uuid> = Vec::new();
    for (target_id, _, target_date) in &updated_targets {
        if !online_appointment_call_allowed_at(
            is_online,
            &appointment_type,
            &locked_status,
            all_day,
            *target_date,
            end_date,
            time_start,
            time_end,
            now,
        ) {
            video_call_close_ids.push(*target_id);
        }
    }
    for target_id in &cancelled_target_ids {
        if !video_call_close_ids.contains(target_id) {
            video_call_close_ids.push(*target_id);
        }
    }
    let closed_video_calls = if video_call_close_ids.is_empty() {
        None
    } else {
        match deps
            .close_appointment_video_calls_in_tx(&mut tx, &video_call_close_ids, Some(auth.user_id))
            .await
        {
            Ok(closed) => Some(closed),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: close open video calls");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    };

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Some(closed) = closed_video_calls {
        deps.publish_closed_video_calls(&state, closed).await;
    }

    finalize_appointment_update(
        &state,
        &auth,
        apt_id,
        AppointmentUpdateFinalization {
            provider_id: body.provider_id,
            doctor_id: body.doctor_id,
            interpreter_id: body.interpreter_id,
            current_type,
            current_interpreter_needed,
            current_care_path_kind,
            current_status,
            current_checklist_phase,
            current_provider_id,
            current_doctor_id,
            current_owner_user_id,
            current_interpreter_id,
            current_title,
            current_date,
            current_end_date,
            current_time_start,
            current_time_end,
            current_location,
            current_is_online,
            current_category,
            current_notes,
            current_recurrence_series_id,
            current_recurrence_index,
            recurrence_scope,
            appointment_type,
            checklist_phase,
            care_path_kind,
            title,
            owner_user_id,
            date,
            time_start,
            time_end,
            end_date,
            is_online,
            location,
            category,
            notes,
            shift_days,
            effective_series_id,
            split_performed,
            resolved_recurrence_frequency: resolved_recurrence_frequency.map(str::to_string),
            resolved_recurrence_interval,
            resolved_recurrence_count,
            resolved_recurrence_until_date,
            updated_targets,
            created_targets,
            archived_series_id,
            notifications,
            current_additional_doctors_changed,
            effective_additional_by_target,
            closed_artifacts,
            booking_decision_notifications,
            requested_interpreter_needed,
        },
        &deps,
    )
    .await
}
