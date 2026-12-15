use super::*;

pub(super) async fn convert_appointment_request<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<ConvertAppointmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::AppointmentsStatus) {
        return resp;
    }

    let request_row = match load_appointment_request_row(&state, id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => return resp,
    };
    let patient_id = request_row
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    let requested_by = request_row
        .try_get::<Uuid, _>("requested_by")
        .unwrap_or_else(|_| Uuid::nil());
    let request_status = request_row
        .try_get::<String, _>("status")
        .unwrap_or_default();
    let request_type = request_row
        .try_get::<String, _>("appointment_type")
        .unwrap_or_default();
    let request_care_path_kind = request_row
        .try_get::<String, _>("care_path_kind")
        .unwrap_or_else(|_| "regular".to_string());
    let request_order_id = request_row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();

    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id, &deps).await
        && auth.role != Role::Ceo
    {
        return resp;
    }
    if request_status != "approved" {
        return err(
            StatusCode::CONFLICT,
            "Only approved appointment requests can be converted",
        );
    }
    if let Err(resp) = deps
        .ensure_patient_processing_allows(&state, patient_id, "creating an appointment")
        .await
    {
        return resp;
    }
    let title = body.title.trim().to_string();
    if title.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "title is required");
    }
    if request_type == "medical"
        && body.provider_id.is_none()
        && !body.skip_medical_provider_binding.unwrap_or(false)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medical appointment requests require a provider or explicit provider binding opt-out",
        );
    }
    if let Err(resp) =
        validate_provider_doctor_context(&state, body.provider_id, body.doctor_id, &request_type)
            .await
    {
        return resp;
    }
    if let Err(resp) = ensure_provider_accepts_new_work(&state, body.provider_id).await {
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

    let owner_user_id = resolve_owner_user_id_for_write(&auth, body.owner_user_id);
    if let Some(owner_user_id) = owner_user_id {
        match load_active_appointment_owner_role(&state, owner_user_id).await {
            Ok(Some(owner_role)) => {
                if let Err(resp) =
                    validate_owner_assignment_rules(&auth, owner_user_id, &owner_role)
                {
                    return resp;
                }
            }
            Ok(None) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, APPOINTMENT_OWNER_REFUSED);
            }
            Err(resp) => return resp,
        }
    }

    let date = match chrono::NaiveDate::parse_from_str(&body.date, "%Y-%m-%d") {
        Ok(value) => value,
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
    if let Err(resp) =
        validate_appointment_online(body.is_online, &request_type, false, time_start, time_end)
    {
        return resp;
    }

    let order_id = body.order_id.or(request_order_id);
    if let Some(order_id) = order_id
        && let Err(resp) =
            ensure_appointment_order_link_allowed(&state, &auth, patient_id, order_id, &deps).await
    {
        return resp;
    }

    let category = normalize_optional_text(body.category);
    let location = normalize_optional_text(body.location);
    let notes = normalize_optional_text(body.notes);

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "convert appointment request: begin tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert appointment request",
            );
        }
    };
    let locked_request = match sqlx::query(
        r#"SELECT patient_id, status, converted_appointment_id
           FROM patient_appointment_requests
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "lock appointment request for conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert appointment request",
            );
        }
    };
    let locked_patient_id: Uuid = match locked_request.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert appointment request",
            );
        }
    };
    let locked_status: String = locked_request.try_get("status").unwrap_or_default();
    let converted_appointment_id: Option<Uuid> = locked_request
        .try_get("converted_appointment_id")
        .unwrap_or_default();
    if locked_patient_id != patient_id {
        return err(
            StatusCode::CONFLICT,
            "Appointment request changed while it was being converted",
        );
    }
    if locked_status != "approved" || converted_appointment_id.is_some() {
        return err(
            StatusCode::CONFLICT,
            "Appointment request has already been converted or is no longer approved",
        );
    }

    if let Err(resp) = acquire_appointment_schedule_locks(
        &mut tx,
        patient_id,
        body.interpreter_id,
        body.doctor_id.as_slice(),
        date,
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
        body.interpreter_id,
        body.doctor_id.as_slice(),
        date,
        end_date,
        time_start,
        time_end,
        &[],
        false,
    )
    .await
    {
        return resp;
    }

    let inserted = match sqlx::query(
        "INSERT INTO appointments (patient_id, provider_id, doctor_id, owner_user_id, interpreter_id, order_id, appointment_type, care_path_kind, title, date, time_start, time_end, location, category, notes, created_by, interpreter_response, end_date, is_online, portal_released_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,CASE WHEN $6::uuid IS NULL THEN now() ELSE NULL END)
         RETURNING id, created_at",
    )
    .bind(patient_id)
    .bind(body.provider_id)
    .bind(body.doctor_id)
    .bind(owner_user_id)
    .bind(body.interpreter_id)
    .bind(order_id)
    .bind(&request_type)
    .bind(&request_care_path_kind)
    .bind(&title)
    .bind(date)
    .bind(time_start)
    .bind(time_end)
    .bind(location.clone())
    .bind(category.clone())
    .bind(notes.clone())
    .bind(auth.user_id)
    .bind(initial_interpreter_response(&auth, body.interpreter_id))
    .bind(end_date)
    .bind(body.is_online)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return resp;
            }
            tracing::error!(error = %e, request_id = %id, "convert appointment request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert appointment request",
            );
        }
    };

    let appointment_id = inserted
        .try_get::<Uuid, _>("id")
        .unwrap_or_else(|_| Uuid::nil());

    if let Some(interpreter_id) = body.interpreter_id
        && let Err(e) = booking_links::grant_in_tx(
            &mut tx,
            &[(patient_id, interpreter_id)],
            auth.user_id,
            "convert_appointment_request",
        )
        .await
    {
        tracing::error!(error = %e, request_id = %id, interpreter_id = %interpreter_id, "assign interpreter during request conversion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert appointment request",
        );
    }
    let booking_notifications = match body.interpreter_id {
        Some(interpreter_id) => match insert_interpreter_booking_notifications(
            &mut tx,
            InterpreterBookingNotice::Booked,
            &[BookingNoticeTarget::new(appointment_id, interpreter_id)],
            auth.user_id,
        )
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, request_id = %id, "notify interpreter booked during request conversion");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to convert appointment request",
                );
            }
        },
        None => Vec::new(),
    };

    let request_update = sqlx::query(
        r#"UPDATE patient_appointment_requests
           SET status = 'converted',
               reviewed_by = COALESCE(reviewed_by, $2),
               reviewed_at = COALESCE(reviewed_at, now()),
               converted_appointment_id = $3
           WHERE id = $1
             AND status = 'approved'
             AND converted_appointment_id IS NULL"#,
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(appointment_id)
    .execute(&mut *tx)
    .await;
    match request_update {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::CONFLICT,
                "Appointment request has already been converted or is no longer approved",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, appointment_id = %appointment_id, "mark appointment request converted");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to finalize appointment conversion",
            );
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, request_id = %id, appointment_id = %appointment_id, "commit appointment request conversion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert appointment request",
        );
    }
    publish_appointment_notifications(&state, &booking_notifications).await;

    if request_type == "non_medical"
        && let Err(resp) = bootstrap_non_medical_artifacts(
            &state,
            auth.user_id,
            appointment_id,
            patient_id,
            body.provider_id,
            &title,
            date,
            end_date,
            time_start,
            time_end,
            false,
        )
        .await
    {
        tracing::error!(
            request_id = %id,
            appointment_id = %appointment_id,
            status = ?resp.status(),
            "post-conversion concierge workflow bootstrap failed"
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "convert_appointment_request",
        Some(auth.user_id),
        "appointment_request",
        Some(id),
        serde_json::json!({
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "appointment_type": request_type.clone(),
            "provider_id": body.provider_id,
            "doctor_id": body.doctor_id,
            "owner_user_id": owner_user_id,
            "interpreter_id": body.interpreter_id,
            "order_id": order_id,
            "is_online": body.is_online,
        }),
    ));

    if requested_by != Uuid::nil()
        && let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params) VALUES ($1, 'appointment_request_update', $2, $3, 'appointment_request', $4, $5) RETURNING id",
        )
        .bind(requested_by)
        .bind("Appointment request scheduled")
        .bind("Your appointment request was converted into a scheduled appointment.")
        .bind(id)
        .bind(serde_json::json!({ "status": "converted" }))
        .fetch_one(&state.db)
        .await
    {
        gmed_server_core::realtime::publish_notification_event(
            &state,
            requested_by,
            "notification.created",
            Some(notification_id),
            serde_json::json!({
                "entity_type": "appointment_request",
                "entity_id": id,
            }),
        )
        .await;
    }

    gmed_server_core::realtime::publish_appointment_request_event(
        &state,
        Some(auth.user_id),
        "appointment_request.converted",
        id,
        patient_id,
        (requested_by != Uuid::nil()).then_some(requested_by),
        serde_json::json!({
            "appointment_id": appointment_id,
            "status": "converted",
        }),
    )
    .await;

    gmed_server_core::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.created",
        appointment_id,
        serde_json::json!({
            "source": "appointment_request",
            "request_id": id,
            "appointment_type": request_type,
            "care_path_kind": request_care_path_kind,
        }),
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "request_id": id,
        "appointment_id": appointment_id,
        "status": "converted",
    }))
    .into_response()
}

pub(super) async fn release_order_appointments_to_portal<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsStatus) {
        return e;
    }
    if !auth.can(Capability::AppointmentsEdit) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let order_patient_id =
        match sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_id, "release plan: load order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
    let Some(order_patient_id) = order_patient_id else {
        return Json(serde_json::json!({ "released": 0, "appointment_ids": [] })).into_response();
    };
    if let Err(resp) = ensure_patient_change_access(&state, &auth, order_patient_id, &deps).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "release plan: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let released = match sqlx::query(
        r#"WITH before AS (
                SELECT id, updated_at
                FROM appointments
                WHERE order_id = $1
                  AND portal_released_at IS NULL
                  AND status <> 'cancelled'
                FOR UPDATE
           )
           UPDATE appointments a
           SET portal_released_at = now(),
               portal_released_by = $2
           FROM before
           WHERE a.id = before.id
           RETURNING a.id, a.patient_id, a.appointment_type, a.status, a.date, a.time_start,
                     before.updated_at AS previous_updated_at"#,
    )
    .bind(order_id)
    .bind(auth.user_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "release plan: update appointments");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    struct ReleasedAppointment {
        id: Uuid,
        patient_id: Uuid,
        appointment_type: String,
        status: String,
        date: chrono::NaiveDate,
        time_start: Option<chrono::NaiveTime>,
        previous_updated_at: Option<chrono::DateTime<chrono::Utc>>,
    }
    let mut released: Vec<ReleasedAppointment> = released
        .iter()
        .filter_map(|row| {
            Some(ReleasedAppointment {
                id: row.try_get("id").ok()?,
                patient_id: row.try_get("patient_id").ok()?,
                appointment_type: row.try_get("appointment_type").unwrap_or_default(),
                status: row.try_get("status").unwrap_or_default(),
                date: row.try_get("date").ok()?,
                time_start: row.try_get("time_start").unwrap_or_default(),
                previous_updated_at: row.try_get("previous_updated_at").unwrap_or_default(),
            })
        })
        .collect();
    released.sort_by_key(|item| (item.date, item.time_start, item.id));

    for item in &released {
        if let Err(e) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "release_appointment_to_portal",
                Some(auth.user_id),
                "appointment",
                Some(item.id),
                serde_json::json!({
                    "order_id": order_id,
                    "patient_id": item.patient_id,
                    "previous_updated_at": item.previous_updated_at,
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %e, appointment_id = %item.id, "release plan: audit");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    let mut notify_patient_ids: Vec<Uuid> = Vec::new();
    let mut notify_appointment_ids: Vec<Uuid> = Vec::new();
    let mut notify_appointment_counts: Vec<i64> = Vec::new();
    let mut notified_patients = HashSet::new();
    for item in released
        .iter()
        .filter(|item| item.appointment_type != "internal")
    {
        if !notified_patients.insert(item.patient_id) {
            continue;
        }
        let appointment_count = released
            .iter()
            .filter(|other| {
                other.patient_id == item.patient_id && other.appointment_type != "internal"
            })
            .count() as i64;
        notify_patient_ids.push(item.patient_id);
        notify_appointment_ids.push(item.id);
        notify_appointment_counts.push(appointment_count);
    }

    let notifications = if notify_patient_ids.is_empty() {
        Vec::new()
    } else {
        let inserted = sqlx::query(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
               SELECT DISTINCT u.id, 'appointment_plan_released'::text,
                      'Your appointment plan is available'::text,
                      'Your appointments are now shown in the patient portal.'::text,
                      'appointment'::text, req.appointment_id, req.patient_id,
                      jsonb_build_object('appointment_count', req.appointment_count)
               FROM UNNEST($1::uuid[], $2::uuid[], $3::int8[])
                    AS req(patient_id, appointment_id, appointment_count)
               JOIN patient_assignments pa ON pa.patient_id = req.patient_id
               JOIN users u ON u.id = pa.user_id
               WHERE pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role = 'patient'
               RETURNING id, user_id, entity_id"#,
        )
        .bind(&notify_patient_ids)
        .bind(&notify_appointment_ids)
        .bind(&notify_appointment_counts)
        .fetch_all(&mut *tx)
        .await;
        match inserted {
            Ok(rows) => rows
                .iter()
                .filter_map(|row| {
                    Some(PendingAppointmentNotification {
                        id: row.try_get("id").ok()?,
                        user_id: row.try_get("user_id").ok()?,
                        appointment_id: row.try_get::<Option<Uuid>, _>("entity_id").ok()?,
                    })
                })
                .collect(),
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_id, "release plan: notify patients");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    };

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, order_id = %order_id, "release plan: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_appointment_notifications(&state, &notifications).await;
    for item in &released {
        gmed_server_core::realtime::publish_appointment_event(
            &state,
            Some(auth.user_id),
            "appointment.portal_released",
            item.id,
            serde_json::json!({ "order_id": order_id }),
        )
        .await;
    }

    for item in released
        .iter()
        .filter(|item| item.status == "confirmed" && item.appointment_type == "medical")
    {
        if let Err(response) = deps
            .auto_send_provider_preparation_documents(&state, auth.user_id, item.id)
            .await
        {
            tracing::error!(
                appointment_id = %item.id,
                status = ?response.status(),
                "auto-send preparation documents after plan release failed"
            );
        }
    }

    Json(serde_json::json!({
        "released": released.len(),
        "appointment_ids": released.iter().map(|item| item.id).collect::<Vec<_>>(),
    }))
    .into_response()
}
