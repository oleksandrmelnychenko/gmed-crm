use super::*;

pub(super) async fn create_appointment<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateAppointment>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsEdit) {
        return e;
    }
    match ensure_patient_change_access(&state, &auth, body.patient_id, &deps).await {
        Ok(()) => {}
        Err(resp) => return resp,
    }
    if let Err(resp) = deps
        .ensure_patient_processing_allows(&state, body.patient_id, "creating an appointment")
        .await
    {
        return resp;
    }
    if let Some(interpreter_id) = body.interpreter_id {
        match load_active_interpreter_role(&state, &auth, interpreter_id).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "interpreter_id must reference an active interpreter or teamlead interpreter",
                );
            }
            Err(resp) => return resp,
        }
    }
    let effective_owner_user_id = resolve_owner_user_id_for_write(&auth, body.owner_user_id);
    let effective_owner_role = if let Some(owner_user_id) = effective_owner_user_id {
        match load_active_appointment_owner_role(&state, owner_user_id).await {
            Ok(Some(owner_role)) => {
                if let Err(resp) =
                    validate_owner_assignment_rules(&auth, owner_user_id, &owner_role)
                {
                    return resp;
                }
                Some(owner_role)
            }
            Ok(None) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, APPOINTMENT_OWNER_REFUSED);
            }
            Err(resp) => return resp,
        }
    } else {
        None
    };

    if !is_valid_appointment_type(&body.appointment_type) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid type");
    }
    if body.appointment_type == "medical"
        && body.provider_id.is_none()
        && !body.skip_medical_provider_binding.unwrap_or(false)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medical appointments require a provider or explicit provider binding opt-out",
        );
    }
    let care_path_kind = normalize_care_path_kind_input(body.care_path_kind.clone());
    if let Err(message) =
        validate_care_path_kind_for_appointment_type(&body.appointment_type, &care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    if auth.role == Role::Concierge
        && !matches!(body.appointment_type.as_str(), "non_medical" | "internal")
    {
        return coded_err(
            StatusCode::FORBIDDEN,
            CONCIERGE_APPOINTMENT_TYPE_FORBIDDEN_CODE,
            "Concierge can only create non-medical or internal appointments",
        );
    }
    let normalized_title = body.title.trim().to_string();
    if normalized_title.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "title is required");
    }

    if let Err(resp) = validate_provider_doctor_context(
        &state,
        body.provider_id,
        body.doctor_id,
        &body.appointment_type,
    )
    .await
    {
        return resp;
    }
    if let Err(resp) = ensure_provider_accepts_new_work(&state, body.provider_id).await {
        return resp;
    }
    let additional_doctors = match normalize_additional_doctors(
        &body.appointment_type,
        body.doctor_id,
        body.additional_doctors.as_deref(),
    ) {
        Ok(value) => value.unwrap_or_default(),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(resp) =
        validate_additional_doctors(&state, &additional_doctors, &HashSet::new()).await
    {
        return resp;
    }

    let date = match chrono::NaiveDate::parse_from_str(&body.date, "%Y-%m-%d") {
        Ok(d) => d,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid date (YYYY-MM-DD)",
            );
        }
    };

    let time_start = match parse_optional_time(body.time_start.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let time_end = match parse_optional_time(body.time_end.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let end_date = match parse_optional_end_date(body.end_date.as_deref(), date) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_appointment_time_range(time_start, time_end, end_date) {
        return appointment_time_range_refusal(message);
    }
    let all_day = body.all_day;
    if let Err(resp) = ensure_all_day_without_times(all_day, time_start, time_end) {
        return resp;
    }
    let is_online = body.is_online;
    if let Err(resp) = validate_appointment_online(
        is_online,
        &body.appointment_type,
        all_day,
        time_start,
        time_end,
    ) {
        return resp;
    }

    let recurrence = match parse_appointment_recurrence(&body, date) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if end_date.is_some() && recurrence.is_some() {
        return multi_day_recurrence_refused();
    }
    if all_day && recurrence.is_some() {
        return all_day_recurrence_refused();
    }
    let appointment_dates = match build_recurrence_dates(date, recurrence.as_ref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let CreateAppointment {
        patient_id,
        followup_milestone,
        provider_id,
        doctor_id,
        additional_doctors: _,
        owner_user_id: _,
        interpreter_id,
        interpreter_needed,
        order_id,
        appointment_type,
        skip_medical_provider_binding: _,
        care_path_kind: _,
        title: _,
        date: _,
        end_date: _,
        time_start: _,
        time_end: _,
        all_day: _,
        is_online: _,
        location,
        category,
        notes,
        recurrence_frequency: _,
        recurrence_interval: _,
        recurrence_count: _,
        recurrence_until: _,
        skip_concierge_bootstrap,
    } = body;
    let title = normalized_title;
    let interpreter_needed = if interpreter_id.is_some() {
        Some(true)
    } else {
        interpreter_needed
    };
    if let Some(order_id) = order_id
        && let Err(resp) =
            ensure_appointment_order_link_allowed(&state, &auth, patient_id, order_id, &deps).await
    {
        return resp;
    }
    let owner_user_id = effective_owner_user_id;
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "create appointment: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let root_appointment_id = Uuid::new_v4();
    let recurrence_series_id = recurrence.as_ref().map(|_| root_appointment_id);
    let materialized_recurrence_count = recurrence.as_ref().map(|_| appointment_dates.len() as i32);
    let materialized_recurrence_until = recurrence
        .as_ref()
        .and_then(|_| appointment_dates.last().copied());
    let mut created_at = String::new();
    let mut created_appointments = Vec::with_capacity(appointment_dates.len());

    let all_doctor_ids = collect_appointment_doctor_ids(doctor_id, &additional_doctors);
    for (index, occurrence_date) in appointment_dates.iter().copied().enumerate() {
        if let Err(resp) = acquire_appointment_schedule_locks(
            &mut tx,
            patient_id,
            interpreter_id,
            &all_doctor_ids,
            occurrence_date,
            end_date,
        )
        .await
        {
            return resp;
        }
        if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
            &mut tx,
            &auth,
            patient_id,
            interpreter_id,
            &all_doctor_ids,
            occurrence_date,
            end_date,
            time_start,
            time_end,
            &[],
            all_day,
        )
        .await
        {
            return resp;
        }

        let appointment_id = if index == 0 {
            root_appointment_id
        } else {
            Uuid::new_v4()
        };

        let insert_result = sqlx::query(
            "INSERT INTO appointments (id, patient_id, provider_id, doctor_id, owner_user_id, interpreter_id, order_id, appointment_type, care_path_kind, title, date, time_start, time_end, location, category, notes, recurrence_series_id, recurrence_frequency, recurrence_interval, recurrence_count, recurrence_until, recurrence_end_mode, recurrence_index, created_by, interpreter_response, portal_released_at, end_date, all_day, is_online)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,
                     CASE WHEN $7::uuid IS NULL OR $8 = 'internal' THEN now() END, $26, $27, $28)
             RETURNING created_at",
        )
        .bind(appointment_id)
        .bind(patient_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(owner_user_id)
        .bind(interpreter_id)
        .bind(order_id)
        .bind(&appointment_type)
        .bind(&care_path_kind)
        .bind(&title)
        .bind(occurrence_date)
        .bind(time_start)
        .bind(time_end)
        .bind(location.as_deref())
        .bind(category.as_deref())
        .bind(notes.as_deref())
        .bind(recurrence_series_id)
        .bind(recurrence.as_ref().map(|value| value.frequency.as_str()))
        .bind(recurrence.as_ref().map(|value| value.interval))
        .bind(materialized_recurrence_count)
        .bind(materialized_recurrence_until)
        .bind(recurrence.as_ref().map(|value| value.end_mode.as_str()))
        .bind(index as i32)
        .bind(auth.user_id)
        .bind(initial_interpreter_response(&auth, interpreter_id))
        .bind(end_date)
        .bind(all_day)
        .bind(is_online)
        .fetch_one(&mut *tx)
        .await;

        let row = match insert_result {
            Ok(value) => value,
            Err(e) => {
                if let Some(resp) = appointment_write_error_response(&e) {
                    return resp;
                }
                tracing::error!(error = %e, appointment_id = %appointment_id, "create appointment: insert");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };

        if index == 0 {
            created_at = row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|value| value.to_rfc3339())
                .unwrap_or_default();
        }

        if !additional_doctors.is_empty()
            && let Err(resp) = replace_appointment_additional_doctors_in_tx(
                &mut tx,
                appointment_id,
                &additional_doctors,
                auth.user_id,
            )
            .await
        {
            return resp;
        }

        created_appointments.push((appointment_id, occurrence_date));
    }

    if let Some(milestone) = followup_milestone
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if !is_valid_followup_milestone(milestone) {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid followup_milestone",
            );
        }
        if let Err(e) = sqlx::query("UPDATE appointments SET followup_milestone = $2 WHERE recurrence_series_id = $1 OR id = $1")
            .bind(root_appointment_id)
            .bind(milestone)
            .execute(&mut *tx)
            .await
        {
            tracing::error!(error = %e, "create appointment: followup milestone");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    if let Some(interpreter_needed) = interpreter_needed
        && let Err(e) = sqlx::query(
            "UPDATE appointments SET interpreter_needed = $2 WHERE recurrence_series_id = $1 OR id = $1",
        )
        .bind(root_appointment_id)
        .bind(interpreter_needed)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, "create appointment: interpreter needed mark");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Some(interpreter_id) = interpreter_id
        && let Err(e) = booking_links::grant_in_tx(
            &mut tx,
            &[(patient_id, interpreter_id)],
            auth.user_id,
            "create_appointment",
        )
        .await
    {
        tracing::error!(error = %e, "create appointment: link booked interpreter to patient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let booking_notifications = match interpreter_id {
        Some(interpreter_id) => {
            let targets = created_appointments
                .iter()
                .map(|(appointment_id, _)| {
                    BookingNoticeTarget::new(*appointment_id, interpreter_id)
                })
                .collect();
            match insert_interpreter_booking_notifications(
                &mut tx,
                InterpreterBookingNotice::Booked,
                &one_notice_per_interpreter(targets),
                auth.user_id,
            )
            .await
            {
                Ok(value) => value,
                Err(e) => {
                    tracing::error!(error = %e, "create appointment: notify booked interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        None => Vec::new(),
    };
    let patient_changes: Vec<PatientAppointmentChange> = created_appointments
        .iter()
        .map(|(appointment_id, _)| PatientAppointmentChange::new(*appointment_id))
        .collect();
    let patient_notifications = match insert_patient_appointment_notifications(
        &mut tx,
        PatientAppointmentNotice::Added,
        &patient_changes,
        auth.user_id,
        true,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "create appointment: notify patient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "create appointment: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_appointment_notifications(&state, &booking_notifications).await;
    publish_appointment_notifications(&state, &patient_notifications).await;

    for (appointment_id, occurrence_date) in &created_appointments {
        if appointment_type == "non_medical"
            && !skip_concierge_bootstrap
            && let Err(resp) = bootstrap_non_medical_artifacts(
                &state,
                auth.user_id,
                *appointment_id,
                patient_id,
                provider_id,
                &title,
                *occurrence_date,
                end_date,
                time_start,
                time_end,
                false,
            )
            .await
        {
            tracing::error!(
                appointment_id = %appointment_id,
                status = ?resp.status(),
                "post-create concierge workflow bootstrap failed"
            );
        }
        sync_interpreter_assignment_task(
            &state,
            *appointment_id,
            patient_id,
            order_id,
            &title,
            *occurrence_date,
            interpreter_needed.unwrap_or(false),
            interpreter_id,
            auth.user_id,
        )
        .await;
    }

    let mut conflict_payloads = Vec::with_capacity(created_appointments.len());
    for (appointment_id, occurrence_date) in &created_appointments {
        let conflicts = match build_conflicts_payload(
            &state,
            &auth,
            patient_id,
            interpreter_id,
            &all_doctor_ids,
            *occurrence_date,
            end_date,
            time_start,
            time_end,
            Some(*appointment_id),
            &deps,
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => {
                tracing::error!(
                    appointment_id = %appointment_id,
                    status = ?resp.status(),
                    "post-create conflict projection failed"
                );
                serde_json::json!({
                    "patient_conflict_count": 0,
                    "interpreter_conflict_count": 0,
                    "doctor_conflict_count": 0,
                    "has_conflicts": false,
                    "patient_conflicts": [],
                    "interpreter_conflicts": [],
                    "doctor_conflicts": [],
                })
            }
        };
        conflict_payloads.push(conflicts);
    }
    let conflicts = merge_conflicts_payload(&conflict_payloads);

    state.audit_sender.try_send(audit::domain_event(
        "create_appointment",
        Some(auth.user_id),
        "appointment",
        Some(root_appointment_id),
        serde_json::json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "additional_doctors": additional_doctors,
            "owner_user_id": owner_user_id,
            "interpreter_id": interpreter_id,
            "interpreter_needed": interpreter_needed,
            "care_path_kind": care_path_kind,
            "end_date": end_date,
            "is_online": is_online,
            "series_created_count": created_appointments.len(),
            "recurrence_frequency": recurrence.as_ref().map(|value| value.frequency.as_str()),
            "recurrence_interval": recurrence.as_ref().map(|value| value.interval),
            "recurrence_count": materialized_recurrence_count,
            "recurrence_until": materialized_recurrence_until.map(|date| date.to_string()),
        }),
    ));
    tracing::info!(by = %auth.user_id, apt = %root_appointment_id, series_created_count = created_appointments.len(), "Appointment created");
    gmed_server_core::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.created",
        root_appointment_id,
        serde_json::json!({ "series_created_count": created_appointments.len() }),
    )
    .await;
    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": root_appointment_id,
            "created_at": created_at,
            "owner_user_id": owner_user_id,
            "owner_role": effective_owner_role,
            "conflicts": conflicts,
            "series_created_count": created_appointments.len(),
        })),
    )
        .into_response()
}

pub(super) async fn get_appointment<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }

    match sqlx::query(
        r#"SELECT a.id, a.patient_id, a.provider_id, a.doctor_id, a.order_id, o.order_number, a.interpreter_id,
                  a.owner_user_id,
                  a.appointment_type, a.care_path_kind, a.followup_milestone, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.is_online, a.location,
                  a.category, a.status, a.interpreter_response, a.interpreter_response_comment,
                  a.checklist_phase,
                  a.preparation_notes, a.followup_notes, a.notes, a.patient_plan_text, a.patient_preparation_note, a.created_at,
                  -- The visit's own mark, else its order's planning
                  -- (access::APPOINTMENT_INTERPRETER_NEEDED_SQL).
                  COALESCE(
                      a.interpreter_needed,
                      EXISTS (
                          SELECT 1 FROM order_planning_preparation interpreter_need
                          WHERE interpreter_need.order_id = a.order_id
                            AND interpreter_need.interpreter_required
                      )
                  ) AS interpreter_needed,
                  a.recurrence_series_id, a.recurrence_frequency, a.recurrence_interval,
                  a.recurrence_count, a.recurrence_until, a.recurrence_end_mode, a.recurrence_index,
                  a.recurrence_parent_series_id, a.recurrence_split_from_appointment_id,
                  a.recurrence_split_from_index,
                  CASE
                      WHEN a.recurrence_series_id IS NULL THEN 1
                      ELSE (
                          SELECT COUNT(*)
                          FROM appointments series
                          WHERE series.recurrence_series_id = a.recurrence_series_id
                      )
                  END AS recurrence_series_size,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  -- When the interpreter was booked or answered last, from
                  -- the audit trail of this appointment: the timeline dates
                  -- the booking with it, not with the visit (QA D-17).
                  (SELECT max(trail.created_at)
                   FROM audit_log trail
                   WHERE trail.entity_type = 'appointment'
                     AND trail.entity_id = a.id
                     AND trail.action IN ('assign_interpreter', 'interpreter_response')
                  ) AS interpreter_state_at
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   COALESCE(
                       jsonb_agg(
                           jsonb_build_object(
                               'provider_id', adp.provider_id,
                               'provider_name', adp_provider.name,
                               'doctor_id', adp.doctor_id,
                               'doctor_name', adp_doctor.name
                           )
                           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                       ),
                       '[]'::jsonb
                   ) AS additional_doctors,
                   string_agg(
                       adp_doctor.name,
                       ', '
                       ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                   ) AS additional_doctor_names
               FROM appointment_doctor_participants adp
               JOIN providers adp_provider ON adp_provider.id = adp.provider_id
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               WHERE adp.appointment_id = a.id
                 AND adp.doctor_id IS DISTINCT FROM a.doctor_id
           ) extra_doctors ON TRUE
           LEFT JOIN orders o ON o.id = a.order_id
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           WHERE a.id = $1"#,
    )
    .bind(apt_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(a)) => {
            let appointment_id: Uuid = match a.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let patient_id: Uuid = match a.try_get("patient_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let interpreter_id: Option<Uuid> = match a.try_get("interpreter_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let owner_user_id: Option<Uuid> = match a.try_get("owner_user_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };

            match can_access_appointment(
                &state,
                &auth,
                appointment_id,
                Some(patient_id),
                interpreter_id,
                owner_user_id,
            )
            .await
            {
                Ok(true) => {}
                Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
                Err(resp) => return resp,
            }

            let appointment_type: String = a.try_get("appointment_type").unwrap_or_default();
            let can_edit = if auth.can(Capability::AppointmentsEdit)
                && !is_blocked_slot(&auth, &appointment_type)
            {
                match can_change_appointment(
                    &state,
                    &auth,
                    appointment_id,
                    Some(patient_id),
                    interpreter_id,
                    owner_user_id,
                )
                .await
                {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            } else {
                false
            };

            let recurrence_series_id: Option<Uuid> = match a.try_get("recurrence_series_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let expose_series_siblings = !is_blocked_slot(&auth, &appointment_type)
                && auth.role != Role::Interpreter
                && (auth.role != Role::TeamleadInterpreter || can_edit);
            let (recurring_scope_preview, recurring_lineage_history, can_open_patient, video_call) =
                match tokio::try_join!(
                    Box::pin(async {
                        match (expose_series_siblings, recurrence_series_id) {
                            (true, Some(series_id)) => {
                                load_active_recurring_scope_preview(&state, series_id).await
                            }
                            _ => Ok(Vec::new()),
                        }
                    }),
                    Box::pin(async {
                        match (expose_series_siblings, recurrence_series_id) {
                            (true, Some(series_id)) => {
                                load_recurring_series_lineage_history(&state, series_id).await
                            }
                            _ => Ok(Vec::new()),
                        }
                    }),
                    Box::pin(async {
                        if auth.can(Capability::PatientsView) {
                            deps.has_patient_access(&state, &auth, patient_id).await
                        } else {
                            Ok(false)
                        }
                    }),
                    Box::pin(async {
                        if is_blocked_slot(&auth, &appointment_type) {
                            Ok(None)
                        } else {
                            load_latest_appointment_video_calls(&state, &[appointment_id])
                                .await
                                .map(|mut calls| calls.remove(&appointment_id))
                        }
                    }),
                ) {
                    Ok(values) => values,
                    Err(resp) => return resp,
                };

            let mut detail = build_appointment_detail_json(
                &auth,
                &a,
                appointment_id,
                patient_id,
                interpreter_id,
                recurring_scope_preview,
                recurring_lineage_history,
                can_edit,
                video_call.as_ref(),
            );
            detail["can_open_patient"] = serde_json::json!(can_open_patient);
            Json(detail).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, "get appointment");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn delete_appointment<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::AppointmentsDelete) {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "begin appointment delete transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let current = match sqlx::query(
        r#"SELECT patient_id, owner_user_id, interpreter_id, order_id, title, date, status,
                  recurrence_series_id, recurrence_index,
                  (portal_released_at IS NOT NULL) AS portal_released
           FROM appointments
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "load appointment for delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let patient_id: Uuid = match current.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    let owner_user_id: Option<Uuid> = current.try_get("owner_user_id").unwrap_or_default();
    let interpreter_id: Option<Uuid> = current.try_get("interpreter_id").unwrap_or_default();
    let order_id: Option<Uuid> = current.try_get("order_id").unwrap_or_default();
    let title: String = current.try_get("title").unwrap_or_default();
    let date: chrono::NaiveDate = match current.try_get("date") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    let status: String = current.try_get("status").unwrap_or_default();
    let recurrence_series_id: Option<Uuid> =
        current.try_get("recurrence_series_id").unwrap_or_default();
    let recurrence_index: i32 = current.try_get("recurrence_index").unwrap_or_default();
    let portal_released: bool = current.try_get("portal_released").unwrap_or(false);

    match can_change_appointment(
        &state,
        &auth,
        apt_id,
        Some(patient_id),
        interpreter_id,
        owner_user_id,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    if matches!(status.as_str(), "in_progress" | "completed") {
        return err(
            StatusCode::CONFLICT,
            "In-progress or completed appointments cannot be deleted",
        );
    }
    match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM interpreter_reports
               WHERE appointment_id = $1
                 AND approval_status IN ('pending', 'approved')
           )"#,
    )
    .bind(apt_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(false) => {}
        Ok(true) => {
            return err(
                StatusCode::CONFLICT,
                "An appointment with a submitted or approved interpreter report cannot be deleted; cancel it instead",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "check interpreter reports before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    }

    let replacement_series_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM appointments
           WHERE recurrence_series_id = $1
             AND id <> $1
           ORDER BY recurrence_index, date, id
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "select replacement appointment series root");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let recurrence_update_result = if let Some(replacement_id) = replacement_series_id {
        sqlx::query(
            r#"UPDATE appointments
               SET recurrence_series_id = CASE
                       WHEN recurrence_series_id = $1 THEN $2
                       ELSE recurrence_series_id
                   END,
                   recurrence_parent_series_id = CASE
                       WHEN recurrence_parent_series_id = $1 THEN $2
                       ELSE recurrence_parent_series_id
                   END,
                   recurrence_split_from_appointment_id = CASE
                       WHEN recurrence_split_from_appointment_id = $1 THEN NULL
                       ELSE recurrence_split_from_appointment_id
                   END
               WHERE recurrence_series_id = $1
                  OR recurrence_parent_series_id = $1
                  OR recurrence_split_from_appointment_id = $1"#,
        )
        .bind(apt_id)
        .bind(replacement_id)
        .execute(&mut *tx)
        .await
    } else {
        sqlx::query(
            r#"UPDATE appointments
               SET recurrence_series_id = CASE
                       WHEN recurrence_series_id = $1 THEN NULL
                       ELSE recurrence_series_id
                   END,
                   recurrence_parent_series_id = CASE
                       WHEN recurrence_parent_series_id = $1 THEN NULL
                       ELSE recurrence_parent_series_id
                   END,
                   recurrence_split_from_appointment_id = CASE
                       WHEN recurrence_split_from_appointment_id = $1 THEN NULL
                       ELSE recurrence_split_from_appointment_id
                   END
               WHERE recurrence_series_id = $1
                  OR recurrence_parent_series_id = $1
                  OR recurrence_split_from_appointment_id = $1"#,
        )
        .bind(apt_id)
        .execute(&mut *tx)
        .await
    };

    if let Err(error) = recurrence_update_result {
        tracing::error!(error = %error, appointment_id = %apt_id, "repair appointment recurrence links before delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete appointment",
        );
    }

    let has_active_or_invoiced_medical_line = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM order_leistungen ol
               WHERE ol.source_medical_appointment_id = $1
                 AND (
                     ol.status NOT IN ('planned', 'cancelled')
                     OR EXISTS (
                         SELECT 1
                         FROM invoice_order_line_allocations allocation
                         JOIN invoices i ON i.id = allocation.invoice_id
                         WHERE allocation.order_leistung_id = ol.id
                           AND i.status <> 'cancelled'
                     )
                     -- A line billed outside the estimate is linked only in
                     -- the invoice's own lines.
                     OR EXISTS (
                         SELECT 1
                         FROM invoices i
                         WHERE i.status <> 'cancelled'
                           AND i.line_items @> jsonb_build_array(
                               jsonb_build_object('source_order_leistung_id', ol.id::text)
                           )
                     )
                 )
           )"#,
    )
    .bind(apt_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "check active order lines before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    if has_active_or_invoiced_medical_line {
        return err(
            StatusCode::CONFLICT,
            "An appointment linked to a delivered, approved, or invoiced order service cannot be deleted; cancel it instead",
        );
    }

    if let Err(resp) = cancel_planned_medical_lines_for_cancelled_appointments_in_tx(
        &mut tx,
        &[apt_id],
        auth.user_id,
        &deps,
    )
    .await
    {
        return resp;
    }

    let closed_artifacts =
        match close_terminal_appointment_artifacts_in_tx(&mut tx, &[apt_id], auth.user_id).await {
            Ok(artifacts) => artifacts,
            Err(resp) => return resp,
        };

    let detached_documents = match sqlx::query(
        "UPDATE documents SET appointment_id = NULL WHERE appointment_id = $1",
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach documents before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let detached_tasks = match sqlx::query(
        "UPDATE tasks SET appointment_id = NULL WHERE appointment_id = $1",
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach tasks before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let detached_billing_rows = match sqlx::query(
        "UPDATE order_leistungen SET source_medical_appointment_id = NULL WHERE source_medical_appointment_id = $1",
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach billing rows before appointment delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete appointment");
        }
    };

    if let Err(error) = sqlx::query(
        r#"DELETE FROM interpreter_report_invoiced_line_consumptions
           WHERE report_id IN (
               SELECT id FROM interpreter_reports WHERE appointment_id = $1
           )"#,
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, appointment_id = %apt_id, "clear interpreter invoiced consumptions before appointment delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete appointment",
        );
    }

    let detached_interpreter_billing_rows = match sqlx::query(
        r#"UPDATE order_leistungen
           SET source_interpreter_report_id = NULL
           WHERE source_interpreter_report_id IN (
               SELECT id
               FROM interpreter_reports
               WHERE appointment_id = $1
           )"#,
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach interpreter billing rows before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let has_billed_concierge_service = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM concierge_services
               WHERE appointment_id = $1
                 AND billing_status IN ('billed', 'settled')
           )"#,
    )
    .bind(apt_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "check billed concierge services before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    if has_billed_concierge_service {
        return err(
            StatusCode::CONFLICT,
            "Cannot delete an appointment linked to a billed or settled concierge service",
        );
    }

    let flagged_concierge_services = match sqlx::query(
        r#"UPDATE concierge_services
           SET appointment_id = NULL,
               order_id = COALESCE(order_id, $2),
               booking_decision_required_at = CASE
                   WHEN status IN ('booked', 'confirmed', 'in_service')
                     THEN COALESCE(booking_decision_required_at, now())
                   ELSE booking_decision_required_at
               END,
               updated_at = now()
           WHERE appointment_id = $1
           RETURNING id, patient_id, title, assigned_concierge_id,
                     (status IN ('booked', 'confirmed', 'in_service')) AS needs_decision"#,
    )
    .bind(apt_id)
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach concierge services before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    let detached_concierge_services = flagged_concierge_services.len() as u64;
    let mut booking_decision_notifications = Vec::new();
    for svc in &flagged_concierge_services {
        if svc.try_get::<bool, _>("needs_decision").unwrap_or(false)
            && let Some(concierge_id) = svc
                .try_get::<Option<Uuid>, _>("assigned_concierge_id")
                .unwrap_or_default()
        {
            let svc_id: Uuid = svc.try_get("id").unwrap_or_default();
            let svc_title: String = svc.try_get("title").unwrap_or_default();
            if let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   VALUES ($1, 'concierge_booking_decision', $2, $3, 'concierge_service', $4)
                   RETURNING id"#,
            )
            .bind(concierge_id)
            .bind(format!("Booking decision needed: {svc_title}"))
            .bind(format!(
                "The linked appointment \"{title}\" was deleted. Confirm whether partner booking \"{svc_title}\" should remain or be cancelled."
            ))
            .bind(svc_id)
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

    let mut booking_notifications = if status == "cancelled" {
        Vec::new()
    } else {
        let targets = match load_booked_interpreter_targets_in_tx(&mut tx, &[apt_id]).await {
            Ok(targets) => targets
                .into_iter()
                .map(|mut target| {
                    target.extra = serde_json::json!({ "deleted": true });
                    target
                })
                .collect::<Vec<_>>(),
            Err(error) => {
                tracing::error!(error = %error, appointment_id = %apt_id, "load booked interpreter before appointment delete");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete appointment",
                );
            }
        };
        match insert_interpreter_booking_notifications(
            &mut tx,
            InterpreterBookingNotice::AppointmentCancelled,
            &targets,
            auth.user_id,
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, appointment_id = %apt_id, "notify interpreter before appointment delete");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete appointment",
                );
            }
        }
    };
    if status != "cancelled" {
        match insert_patient_appointment_notifications(
            &mut tx,
            PatientAppointmentNotice::Cancelled,
            &[PatientAppointmentChange::new(apt_id)],
            auth.user_id,
            false,
        )
        .await
        {
            Ok(value) => booking_notifications.extend(value),
            Err(error) => {
                tracing::error!(error = %error, appointment_id = %apt_id, "notify patient before appointment delete");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete appointment",
                );
            }
        }
    }

    // Close any open appointment video call BEFORE deleting the appointment
    // row, because `video_calls.appointment_id` uses `ON DELETE SET NULL`.
    let closed_video_calls = match deps
        .close_appointment_video_calls_in_tx(&mut tx, &[apt_id], Some(auth.user_id))
        .await
    {
        Ok(closed) => closed,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "close open video calls before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let deleted = match sqlx::query("DELETE FROM appointments WHERE id = $1")
        .bind(apt_id)
        .execute(&mut *tx)
        .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "delete appointment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    if deleted != 1 {
        return err(StatusCode::NOT_FOUND, "Appointment not found");
    }

    if let Some(surviving_series_id) = replacement_series_id
        .or_else(|| recurrence_series_id.filter(|series_id| *series_id != apt_id))
        && let Err(resp) = recompute_appointment_series_metadata(&mut tx, surviving_series_id).await
    {
        return resp;
    }

    if let Some(interpreter_id) = interpreter_id
        && let Err(error) = booking_links::end_unbooked_in_tx(
            &mut tx,
            &[(patient_id, interpreter_id)],
            Some(auth.user_id),
            "delete_appointment",
        )
        .await
    {
        tracing::error!(error = %error, appointment_id = %apt_id, "end interpreter patient link after appointment delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete appointment",
        );
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, appointment_id = %apt_id, "commit appointment delete transaction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete appointment",
        );
    }
    deps.publish_closed_video_calls(&state, closed_video_calls)
        .await;
    closed_artifacts
        .publish(&state, auth.user_id, "appointment_deleted")
        .await;
    publish_appointment_notifications(&state, &booking_notifications).await;
    gmed_mod_concierge::concierge_service_tasks::publish_booking_decision_notifications(
        &state,
        &booking_decision_notifications,
    )
    .await;

    state.audit_sender.try_send(audit::domain_event(
        "delete_appointment",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "patient_id": patient_id,
            "title": title,
            "date": date,
            "status": status,
            "recurrence_series_id": recurrence_series_id,
            "recurrence_index": recurrence_index,
            "replacement_series_id": replacement_series_id,
            "detached_documents": detached_documents,
            "detached_tasks": detached_tasks,
            "detached_billing_rows": detached_billing_rows,
            "detached_interpreter_billing_rows": detached_interpreter_billing_rows,
            "detached_concierge_services": detached_concierge_services,
        }),
    ));

    gmed_server_core::realtime::publish_deleted_appointment_event(
        &state,
        Some(auth.user_id),
        apt_id,
        patient_id,
        owner_user_id,
        interpreter_id,
        serde_json::json!({
            "appointment_id": apt_id,
            "replacement_series_id": replacement_series_id,
            "portal_released": portal_released,
            "owner_user_id": owner_user_id,
            "interpreter_id": interpreter_id,
        }),
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "id": apt_id,
        "replacement_series_id": replacement_series_id,
    }))
    .into_response()
}
