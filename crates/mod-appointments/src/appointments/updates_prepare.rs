use super::*;

pub(super) struct PreparedAppointmentUpdate {
    pub(super) patient_id: Uuid,
    pub(super) current_type: String,
    pub(super) current_interpreter_needed: Option<bool>,
    pub(super) current_care_path_kind: String,
    pub(super) current_status: String,
    pub(super) current_checklist_phase: String,
    pub(super) current_provider_id: Option<Uuid>,
    pub(super) current_doctor_id: Option<Uuid>,
    pub(super) current_owner_user_id: Option<Uuid>,
    pub(super) current_interpreter_id: Option<Uuid>,
    pub(super) current_interpreter_response: Option<String>,
    pub(super) current_title: String,
    pub(super) current_date: chrono::NaiveDate,
    pub(super) current_end_date: Option<chrono::NaiveDate>,
    pub(super) current_time_start: Option<chrono::NaiveTime>,
    pub(super) current_time_end: Option<chrono::NaiveTime>,
    pub(super) current_location: Option<String>,
    pub(super) followup_milestone: Option<String>,
    pub(super) order_id: Option<Uuid>,
    pub(super) current_category: Option<String>,
    pub(super) current_notes: Option<String>,
    pub(super) current_recurrence_series_id: Option<Uuid>,
    pub(super) current_recurrence_index: i32,
    pub(super) current_recurrence_frequency: Option<String>,
    pub(super) current_recurrence_interval: Option<i32>,
    pub(super) current_recurrence_count: Option<i32>,
    pub(super) current_recurrence_until: Option<chrono::NaiveDate>,
    pub(super) current_recurrence_end_mode: Option<String>,
    pub(super) current_updated_at: chrono::DateTime<chrono::Utc>,
    pub(super) recurrence_fields_supplied: bool,
    pub(super) recurrence_scope: AppointmentRecurrenceScope,
    pub(super) appointment_type: String,
    pub(super) checklist_phase: String,
    pub(super) care_path_kind: String,
    pub(super) title: String,
    pub(super) requested_additional_doctors: Option<Vec<AdditionalAppointmentDoctorInput>>,
    pub(super) owner_user_id: Option<Uuid>,
    pub(super) date: chrono::NaiveDate,
    pub(super) time_start: Option<chrono::NaiveTime>,
    pub(super) time_end: Option<chrono::NaiveTime>,
    pub(super) end_date: Option<chrono::NaiveDate>,
    pub(super) all_day: bool,
    pub(super) current_is_online: bool,
    pub(super) is_online: bool,
}

pub(super) async fn prepare_appointment_update<D: AppointmentsDeps>(
    state: &AppState,
    auth: &AuthUser,
    apt_id: Uuid,
    body: &mut UpdateAppointment,
    deps: &D,
) -> Result<PreparedAppointmentUpdate, axum::response::Response> {
    auth.require_capability(Capability::AppointmentsEdit)?;

    let current = match sqlx::query(
        r#"SELECT patient_id, appointment_type, care_path_kind, status, checklist_phase, provider_id, doctor_id, owner_user_id,
                  interpreter_id, interpreter_needed, interpreter_response, title, date, end_date, time_start, time_end,
                  all_day, is_online, location, order_id, followup_milestone, category, notes, recurrence_series_id, recurrence_index,
                  recurrence_frequency, recurrence_interval, recurrence_count, recurrence_until,
                  recurrence_end_mode, updated_at
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(apt_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Err(err(StatusCode::NOT_FOUND, "Appointment not found")),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load appointment for update");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    };

    let patient_id: Uuid = match current.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")),
    };
    let current_type: String = current
        .try_get("appointment_type")
        .unwrap_or_else(|_| String::new());
    let current_interpreter_needed: Option<bool> = current
        .try_get::<Option<bool>, _>("interpreter_needed")
        .unwrap_or_default();
    let current_care_path_kind: String = current
        .try_get("care_path_kind")
        .unwrap_or_else(|_| "regular".to_string());
    let current_status: String = current.try_get("status").unwrap_or_else(|_| String::new());
    let current_checklist_phase: String = current
        .try_get("checklist_phase")
        .unwrap_or_else(|_| "preparation".to_string());
    let current_provider_id: Option<Uuid> = current.try_get("provider_id").unwrap_or_default();
    let current_doctor_id: Option<Uuid> = current.try_get("doctor_id").unwrap_or_default();
    let current_owner_user_id: Option<Uuid> = current.try_get("owner_user_id").unwrap_or_default();
    let current_interpreter_id: Option<Uuid> =
        current.try_get("interpreter_id").unwrap_or_default();

    match can_change_appointment(
        state,
        auth,
        apt_id,
        Some(patient_id),
        current_interpreter_id,
        current_owner_user_id,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => return Err(resp),
    }
    if is_blocked_slot(auth, &current_type) {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let current_interpreter_response: Option<String> =
        current.try_get("interpreter_response").unwrap_or_default();
    let current_title: String = current.try_get("title").unwrap_or_else(|_| String::new());
    let current_date: chrono::NaiveDate = match current.try_get("date") {
        Ok(value) => value,
        Err(_) => return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")),
    };
    let current_end_date: Option<chrono::NaiveDate> =
        current.try_get("end_date").unwrap_or_default();
    let current_time_start: Option<chrono::NaiveTime> =
        current.try_get("time_start").unwrap_or_default();
    let current_time_end: Option<chrono::NaiveTime> =
        current.try_get("time_end").unwrap_or_default();
    let current_location: Option<String> = current.try_get("location").unwrap_or_default();
    let current_order_id: Option<Uuid> = current.try_get("order_id").unwrap_or_default();
    let current_followup_milestone: Option<String> =
        current.try_get("followup_milestone").unwrap_or_default();
    let followup_milestone = match body.followup_milestone.clone() {
        Some(value) => value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()),
        None => current_followup_milestone,
    };
    if followup_milestone
        .as_deref()
        .is_some_and(|v| !is_valid_followup_milestone(v))
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid followup_milestone",
        ));
    }
    let order_id = body.order_id.unwrap_or(current_order_id);
    if order_id != current_order_id {
        if let Some(next_order_id) = order_id
            && let Err(resp) =
                ensure_appointment_order_link_allowed(state, auth, patient_id, next_order_id, deps)
                    .await
        {
            return Err(resp);
        }
        if current_order_id.is_some() {
            let has_old_order_links = match sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1 FROM external_invoice_appointments WHERE appointment_id = $1
                   ) OR EXISTS(
                       SELECT 1 FROM order_leistungen
                       WHERE source_medical_appointment_id = $1
                         AND status <> 'cancelled'
                   ) OR EXISTS(
                       SELECT 1 FROM interpreter_reports
                       WHERE appointment_id = $1
                         AND approval_status IN ('pending', 'approved')
                         AND billing_reversed_at IS NULL
                   )"#,
            )
            .bind(apt_id)
            .fetch_one(&state.db)
            .await
            {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(error = %error, appointment_id = %apt_id, "check old order links before changing appointment order_id");
                    return Err(err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate appointment order change",
                    ));
                }
            };
            if has_old_order_links {
                return Err(err(
                    StatusCode::CONFLICT,
                    "Cannot change order while the appointment is linked to clinic invoices, active order services, or active interpreter reports",
                ));
            }
        }
    }
    let current_category: Option<String> = current.try_get("category").unwrap_or_default();
    let current_notes: Option<String> = current.try_get("notes").unwrap_or_default();
    let current_recurrence_series_id: Option<Uuid> =
        current.try_get("recurrence_series_id").unwrap_or_default();
    let current_recurrence_index: i32 = current.try_get("recurrence_index").unwrap_or(0);
    let current_recurrence_frequency: Option<String> =
        current.try_get("recurrence_frequency").unwrap_or_default();
    let current_recurrence_interval: Option<i32> =
        current.try_get("recurrence_interval").unwrap_or_default();
    let current_recurrence_count: Option<i32> =
        current.try_get("recurrence_count").unwrap_or_default();
    let current_recurrence_until: Option<chrono::NaiveDate> =
        current.try_get("recurrence_until").unwrap_or_default();
    let current_recurrence_end_mode: Option<String> =
        current.try_get("recurrence_end_mode").unwrap_or_default();
    let current_updated_at: chrono::DateTime<chrono::Utc> = match current.try_get("updated_at") {
        Ok(value) => value,
        Err(_) => return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")),
    };
    let recurrence_fields_supplied = body.recurrence_frequency.is_some()
        || body.recurrence_interval.is_some()
        || body.recurrence_count.is_some()
        || body.recurrence_until.is_some();
    let recurrence_scope = match parse_appointment_recurrence_scope(
        body.recurrence_scope.as_deref(),
        current_recurrence_series_id,
    ) {
        Ok(value) => value,
        Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
    };
    if recurrence_fields_supplied && current_recurrence_series_id.is_none() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence fields can only be updated for recurring appointments",
        ));
    }
    if recurrence_fields_supplied && recurrence_scope == AppointmentRecurrenceScope::Single {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence rule updates require following or series scope",
        ));
    }

    let appointment_type = match body.appointment_type.clone() {
        Some(value) => value.trim().to_lowercase().replace('-', "_"),
        None => current_type.clone(),
    };
    if !is_valid_appointment_type(&appointment_type) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid appointment_type",
        ));
    }
    if appointment_type == "medical"
        && body.provider_id.is_none()
        && !body.skip_medical_provider_binding.unwrap_or(false)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medical appointments require a provider or explicit provider binding opt-out",
        ));
    }
    if appointment_type != current_type
        && !(auth.role.has_full_access() || auth.role == Role::PatientManager)
    {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Only CEO, IT admin or patient manager can change appointment type",
        ));
    }

    let checklist_phase = match body.checklist_phase.clone() {
        Some(value) => value.trim().to_lowercase().replace('-', "_"),
        None => current_checklist_phase.clone(),
    };
    if !is_valid_checklist_phase(&checklist_phase) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid checklist_phase",
        ));
    }
    if checklist_phase != current_checklist_phase
        && !(auth.role.has_full_access()
            || matches!(auth.role, Role::PatientManager | Role::Concierge))
    {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Only CEO, IT admin, patient manager or concierge can change checklist phase",
        ));
    }

    if auth.role == Role::Concierge
        && !matches!(appointment_type.as_str(), "non_medical" | "internal")
    {
        return Err(coded_err(
            StatusCode::FORBIDDEN,
            CONCIERGE_APPOINTMENT_TYPE_FORBIDDEN_CODE,
            "Concierge can only reschedule non-medical or internal appointments",
        ));
    }
    let care_path_kind = match body.care_path_kind.clone() {
        Some(value) => normalize_care_path_kind_input(Some(value)),
        None => current_care_path_kind.clone(),
    };
    if let Err(message) =
        validate_care_path_kind_for_appointment_type(&appointment_type, &care_path_kind)
    {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    }
    if matches!(current_status.as_str(), "completed" | "cancelled") {
        return Err(err(
            StatusCode::CONFLICT,
            "Completed or cancelled appointments cannot be rescheduled",
        ));
    }

    let title = body.title.trim().to_string();
    if title.is_empty() {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "title is required"));
    }

    validate_provider_doctor_context(state, body.provider_id, body.doctor_id, &appointment_type)
        .await?;
    if body.provider_id != current_provider_id
        && let Err(resp) = ensure_provider_accepts_new_work(state, body.provider_id).await
    {
        return Err(resp);
    }
    let requested_additional_doctors = if appointment_type != "medical" {
        if body
            .additional_doctors
            .as_deref()
            .is_some_and(|list| !list.is_empty())
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Additional doctors are only allowed for medical appointments",
            ));
        }
        Some(Vec::new())
    } else {
        match normalize_additional_doctors(
            &appointment_type,
            body.doctor_id,
            body.additional_doctors.as_deref(),
        ) {
            Ok(value) => value,
            Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
        }
    };
    if let Some(ref next_additional) = requested_additional_doctors
        && !next_additional.is_empty()
    {
        let mut existing_provider_ids: HashSet<Uuid> = match sqlx::query_scalar(
            "SELECT DISTINCT provider_id FROM appointment_doctor_participants WHERE appointment_id = $1",
        )
        .bind(apt_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(ids) => ids.into_iter().collect(),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "load existing appointment participant providers");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        };
        if let Some(provider_id) = current_provider_id {
            existing_provider_ids.insert(provider_id);
        }
        validate_additional_doctors(state, next_additional, &existing_provider_ids).await?;
    }

    if auth.role == Role::Concierge {
        if body.interpreter_id.is_some() && body.interpreter_id != current_interpreter_id {
            return Err(err(
                StatusCode::FORBIDDEN,
                "Concierge cannot assign interpreters during rescheduling",
            ));
        }
        body.interpreter_id = current_interpreter_id;
    }
    if let Some(interpreter_id) = body.interpreter_id
        && body.interpreter_id != current_interpreter_id
    {
        match load_active_interpreter_role(state, auth, interpreter_id).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "interpreter_id must reference an active interpreter or teamlead interpreter",
                ));
            }
            Err(resp) => return Err(resp),
        }
    }

    let owner_user_id = resolve_owner_user_id_for_write(auth, body.owner_user_id);
    if let Some(owner_user_id) = owner_user_id
        && Some(owner_user_id) != current_owner_user_id
    {
        match load_active_appointment_owner_role(state, owner_user_id).await {
            Ok(Some(owner_role)) => {
                validate_owner_assignment_rules(auth, owner_user_id, &owner_role)?;
            }
            Ok(None) => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    APPOINTMENT_OWNER_REFUSED,
                ));
            }
            Err(resp) => return Err(resp),
        }
    }

    let date = match chrono::NaiveDate::parse_from_str(&body.date, "%Y-%m-%d") {
        Ok(d) => d,
        Err(_) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid date (YYYY-MM-DD)",
            ));
        }
    };

    let time_start = match parse_optional_time(body.time_start.as_deref()) {
        Ok(value) => value,
        Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
    };
    let time_end = match parse_optional_time(body.time_end.as_deref()) {
        Ok(value) => value,
        Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
    };
    let end_date = match body.end_date.as_ref() {
        Some(value) => match parse_optional_end_date(value.as_deref(), date) {
            Ok(value) => value,
            Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
        },
        None => current_end_date.and_then(|current_end| {
            date.checked_add_signed(current_end.signed_duration_since(current_date))
        }),
    };
    if let Err(message) = validate_appointment_time_range(time_start, time_end, end_date) {
        return Err(appointment_time_range_refusal(message));
    }
    if end_date.is_some()
        && (current_recurrence_series_id.is_some()
            || recurrence_scope != AppointmentRecurrenceScope::Single)
    {
        return Err(multi_day_recurrence_refused());
    }
    let all_day = if time_start.is_some() || time_end.is_some() {
        if body.all_day == Some(true) {
            return Err(all_day_with_times_refused());
        }
        false
    } else {
        body.all_day
            .unwrap_or_else(|| current.try_get::<bool, _>("all_day").unwrap_or(false))
    };
    if all_day
        && (current_recurrence_series_id.is_some()
            || recurrence_scope != AppointmentRecurrenceScope::Single)
    {
        return Err(all_day_recurrence_refused());
    }
    let current_is_online: bool = current.try_get("is_online").unwrap_or(false);
    let online_eligible = matches!(appointment_type.as_str(), "medical" | "non_medical")
        && !all_day
        && time_start.is_some()
        && time_end.is_some();
    let is_online = match body.is_online {
        Some(value) => {
            validate_appointment_online(value, &appointment_type, all_day, time_start, time_end)?;
            value
        }
        None => current_is_online && online_eligible,
    };

    Ok(PreparedAppointmentUpdate {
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
    })
}

pub(super) struct AppointmentUpdateFinalization {
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) current_type: String,
    pub(super) current_interpreter_needed: Option<bool>,
    pub(super) current_care_path_kind: String,
    pub(super) current_status: String,
    pub(super) current_checklist_phase: String,
    pub(super) current_provider_id: Option<Uuid>,
    pub(super) current_doctor_id: Option<Uuid>,
    pub(super) current_owner_user_id: Option<Uuid>,
    pub(super) current_interpreter_id: Option<Uuid>,
    pub(super) current_title: String,
    pub(super) current_date: chrono::NaiveDate,
    pub(super) current_end_date: Option<chrono::NaiveDate>,
    pub(super) current_time_start: Option<chrono::NaiveTime>,
    pub(super) current_time_end: Option<chrono::NaiveTime>,
    pub(super) current_location: Option<String>,
    pub(super) current_is_online: bool,
    pub(super) current_category: Option<String>,
    pub(super) current_notes: Option<String>,
    pub(super) current_recurrence_series_id: Option<Uuid>,
    pub(super) current_recurrence_index: i32,
    pub(super) recurrence_scope: AppointmentRecurrenceScope,
    pub(super) appointment_type: String,
    pub(super) checklist_phase: String,
    pub(super) care_path_kind: String,
    pub(super) title: String,
    pub(super) owner_user_id: Option<Uuid>,
    pub(super) date: chrono::NaiveDate,
    pub(super) time_start: Option<chrono::NaiveTime>,
    pub(super) time_end: Option<chrono::NaiveTime>,
    pub(super) end_date: Option<chrono::NaiveDate>,
    pub(super) is_online: bool,
    pub(super) location: Option<String>,
    pub(super) category: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) shift_days: i64,
    pub(super) effective_series_id: Option<Uuid>,
    pub(super) split_performed: bool,
    pub(super) resolved_recurrence_frequency: Option<String>,
    pub(super) resolved_recurrence_interval: Option<i32>,
    pub(super) resolved_recurrence_count: Option<i32>,
    pub(super) resolved_recurrence_until_date: Option<chrono::NaiveDate>,
    pub(super) updated_targets: Vec<(Uuid, Uuid, chrono::NaiveDate)>,
    pub(super) created_targets: Vec<(Uuid, Uuid, chrono::NaiveDate)>,
    pub(super) archived_series_id: Option<Uuid>,
    pub(super) notifications: Vec<PendingAppointmentNotification>,
    pub(super) current_additional_doctors_changed: bool,
    pub(super) effective_additional_by_target: HashMap<Uuid, Vec<AdditionalAppointmentDoctorInput>>,
    pub(super) closed_artifacts: ClosedAppointmentArtifacts,
    pub(super) booking_decision_notifications:
        Vec<gmed_mod_concierge::concierge_service_tasks::PendingBookingDecisionNotification>,
    pub(super) requested_interpreter_needed: Option<bool>,
}

pub(super) async fn finalize_appointment_update<D: AppointmentsDeps>(
    state: &AppState,
    auth: &AuthUser,
    apt_id: Uuid,
    finalization: AppointmentUpdateFinalization,
    deps: &D,
) -> axum::response::Response {
    let AppointmentUpdateFinalization {
        provider_id,
        doctor_id,
        interpreter_id,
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
        resolved_recurrence_frequency,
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
    } = finalization;

    closed_artifacts
        .publish(state, auth.user_id, "appointment_updated")
        .await;
    publish_appointment_notifications(state, &notifications).await;
    gmed_mod_concierge::concierge_service_tasks::publish_booking_decision_notifications(
        state,
        &booking_decision_notifications,
    )
    .await;
    if appointment_type == "non_medical" {
        let created_ids: HashSet<Uuid> = created_targets.iter().map(|(id, _, _)| *id).collect();
        for (appointment_id, target_patient_id, target_date) in &updated_targets {
            if current_type == "non_medical" && !created_ids.contains(appointment_id) {
                continue;
            }
            if let Err(resp) = bootstrap_non_medical_artifacts(
                state,
                auth.user_id,
                *appointment_id,
                *target_patient_id,
                provider_id,
                &title,
                *target_date,
                end_date,
                time_start,
                time_end,
                current_type != "non_medical",
            )
            .await
            {
                tracing::error!(
                    appointment_id = %appointment_id,
                    status = ?resp.status(),
                    "post-update concierge artifact bootstrap failed"
                );
            }
        }
    }
    let appointment_is_terminal = matches!(current_status.as_str(), "completed" | "cancelled");
    let effective_interpreter_needed = if appointment_is_terminal {
        false
    } else {
        requested_interpreter_needed
            .or(current_interpreter_needed)
            .unwrap_or(false)
    };
    for (target_id, target_patient_id, target_date) in &updated_targets {
        sync_interpreter_assignment_task(
            state,
            *target_id,
            *target_patient_id,
            None,
            &title,
            *target_date,
            effective_interpreter_needed,
            interpreter_id,
            auth.user_id,
        )
        .await;
    }
    let mut conflict_payloads = Vec::with_capacity(updated_targets.len());
    for (target_id, target_patient_id, target_date) in &updated_targets {
        let target_additional = effective_additional_by_target
            .get(target_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let target_doctor_ids = collect_appointment_doctor_ids(doctor_id, target_additional);
        let conflicts = match build_conflicts_payload(
            state,
            auth,
            *target_patient_id,
            interpreter_id,
            &target_doctor_ids,
            *target_date,
            end_date,
            time_start,
            time_end,
            Some(*target_id),
            deps,
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => {
                tracing::error!(
                    appointment_id = %target_id,
                    status = ?resp.status(),
                    "post-update conflict projection failed"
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
        "update_appointment",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "recurrence_scope": match recurrence_scope {
                AppointmentRecurrenceScope::Single => "single",
                AppointmentRecurrenceScope::Following => "following",
                AppointmentRecurrenceScope::Series => "series",
            },
            "split_performed": split_performed,
            "previous_series_id": current_recurrence_series_id,
            "effective_series_id": effective_series_id,
            "affected_count": updated_targets.len(),
            "created_occurrence_count": created_targets.len(),
            "archived_tail_series_id": archived_series_id,
            "starting_recurrence_index": if recurrence_scope == AppointmentRecurrenceScope::Single { None::<i32> } else { Some(current_recurrence_index) },
            "series_shift_days": if recurrence_scope == AppointmentRecurrenceScope::Single { None::<i64> } else { Some(shift_days) },
            "previous_provider_id": current_provider_id,
            "previous_doctor_id": current_doctor_id,
            "previous_owner_user_id": current_owner_user_id,
            "previous_interpreter_id": current_interpreter_id,
            "previous_interpreter_needed": current_interpreter_needed,
            "previous_date": current_date,
            "previous_end_date": current_end_date,
            "previous_time_start": current_time_start,
            "previous_time_end": current_time_end,
            "previous_location": current_location,
            "previous_is_online": current_is_online,
            "previous_category": current_category,
            "previous_notes": current_notes,
            "previous_title": current_title,
            "previous_appointment_type": current_type,
            "previous_care_path_kind": current_care_path_kind,
            "previous_checklist_phase": current_checklist_phase,
            "previous_status": current_status,
            "confirmation_reset": current_status == "confirmed"
                && (current_date != date
                    || current_end_date != end_date
                    || current_time_start != time_start
                    || current_time_end != time_end
                    || current_provider_id != provider_id
                    || current_doctor_id != doctor_id
                    || current_additional_doctors_changed),
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "additional_doctors": effective_additional_by_target.get(&apt_id).cloned().unwrap_or_default(),
            "owner_user_id": owner_user_id,
            "interpreter_id": interpreter_id,
            "interpreter_needed": requested_interpreter_needed.or(current_interpreter_needed),
            "date": date,
            "end_date": end_date,
            "time_start": time_start,
            "time_end": time_end,
            "location": location,
            "is_online": is_online,
            "category": category,
            "notes": notes,
            "title": title,
            "appointment_type": appointment_type,
            "care_path_kind": care_path_kind,
            "checklist_phase": checklist_phase,
            "recurrence_frequency": resolved_recurrence_frequency,
            "recurrence_interval": resolved_recurrence_interval,
            "recurrence_count": resolved_recurrence_count,
            "recurrence_until": resolved_recurrence_until_date,
        }),
    ));

    for (target_id, _, _) in &updated_targets {
        gmed_server_core::realtime::publish_appointment_event(
            state,
            Some(auth.user_id),
            "appointment.updated",
            *target_id,
            serde_json::json!({
                "recurrence_scope": match recurrence_scope {
                    AppointmentRecurrenceScope::Single => "single",
                    AppointmentRecurrenceScope::Following => "following",
                    AppointmentRecurrenceScope::Series => "series",
                },
                "split_performed": split_performed,
                "affected_count": updated_targets.len(),
                "created_occurrence_count": created_targets.len(),
            }),
        )
        .await;
    }

    Json(serde_json::json!({
        "ok": true,
        "owner_user_id": owner_user_id,
        "conflicts": conflicts,
        "recurrence_scope": match recurrence_scope {
            AppointmentRecurrenceScope::Single => "single",
            AppointmentRecurrenceScope::Following => "following",
            AppointmentRecurrenceScope::Series => "series",
        },
        "split_performed": split_performed,
        "affected_count": updated_targets.len(),
        "created_occurrence_count": created_targets.len(),
        "archived_tail_series_id": archived_series_id,
    }))
    .into_response()
}
