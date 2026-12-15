use super::*;

pub(super) fn is_valid_patient_request_time_of_day(value: &str) -> bool {
    matches!(
        value,
        "morning" | "midday" | "afternoon" | "evening" | "flexible"
    )
}

pub(super) fn is_valid_appointment_request_status(value: &str) -> bool {
    matches!(
        value,
        "requested" | "approved" | "rejected" | "converted" | "cancelled"
    )
}

pub(super) fn is_valid_review_status(value: &str) -> bool {
    matches!(value, "approved" | "rejected")
}

pub(super) fn patient_visit_took_place(
    status: &str,
    date: Option<chrono::NaiveDate>,
    today: chrono::NaiveDate,
) -> bool {
    status == "completed" || date.is_some_and(|day| day < today)
}

pub(super) fn patient_visit_title(
    title: &str,
    doctor_name: Option<&str>,
    provider_name: Option<&str>,
    took_place: bool,
) -> String {
    let doctor = doctor_name.map(str::trim).unwrap_or_default();
    if took_place || doctor.is_empty() {
        return title.to_string();
    }
    let rest = if title.trim().to_lowercase() == doctor.to_lowercase() {
        String::new()
    } else if title.contains(doctor) {
        title.replace(doctor, " ")
    } else {
        return title.to_string();
    };
    let rest = rest
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '–' | '—' | ':' | ',' | '·' | '/' | '(' | ')')
        })
        .to_string();
    if !rest.is_empty() {
        return rest;
    }
    provider_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("Termin")
        .to_string()
}

pub(super) fn build_patient_appointment_json(
    row: &sqlx::postgres::PgRow,
    video_call: Option<&AppointmentVideoCallSummary>,
) -> serde_json::Value {
    let took_place = patient_visit_took_place(
        &row.try_get::<String, _>("status").unwrap_or_default(),
        row.try_get::<chrono::NaiveDate, _>("date")
            .ok()
            .map(|date| {
                appointment_last_day(
                    date,
                    row.try_get::<Option<chrono::NaiveDate>, _>("end_date")
                        .unwrap_or_default(),
                )
            }),
        gmed_doc_engine::app_time::today(),
    );
    let doctor_name = row
        .try_get::<Option<String>, _>("doctor_name")
        .unwrap_or_default();
    let provider_name = row
        .try_get::<Option<String>, _>("provider_name")
        .unwrap_or_default();
    let title = {
        let mut cleaned = row.try_get::<String, _>("title").unwrap_or_default();
        if !took_place {
            let names: Vec<String> = row
                .try_get::<Option<String>, _>("primary_doctor_name")
                .unwrap_or_default()
                .into_iter()
                .chain(
                    row.try_get::<serde_json::Value, _>("additional_doctors")
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|item| {
                            item.get("doctor_name")
                                .and_then(|value| value.as_str())
                                .map(ToOwned::to_owned)
                        }),
                )
                .chain(doctor_name.clone())
                .collect();
            for name in names {
                cleaned =
                    patient_visit_title(&cleaned, Some(&name), provider_name.as_deref(), false);
            }
        }
        cleaned
    };
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "title": title,
        "date": row.try_get::<chrono::NaiveDate, _>("date").map(|value| value.to_string()).unwrap_or_default(),
        "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
        "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
        "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
        "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
        "is_online": row.try_get::<bool, _>("is_online").unwrap_or(false),
        "video_call": video_call,
        "appointment_type": row.try_get::<String, _>("appointment_type").unwrap_or_default(),
        "care_path_kind": row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string()),
        "followup_milestone": row.try_get::<Option<String>, _>("followup_milestone").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "location": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
        "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "doctor_name": if took_place {
            doctor_name
        } else {
            None
        },
        "additional_doctors": if took_place {
            row.try_get::<serde_json::Value, _>("additional_doctors")
                .unwrap_or_else(|_| serde_json::json!([]))
        } else {
            serde_json::json!([])
        },
        "has_interpreter": row.try_get::<bool, _>("has_interpreter").unwrap_or(false),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

pub(super) fn build_appointment_request_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
        "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
        "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default(),
        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        "appointment_type": row.try_get::<String, _>("appointment_type").unwrap_or_default(),
        "care_path_kind": row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string()),
        "followup_milestone": row.try_get::<Option<String>, _>("followup_milestone").unwrap_or_default(),
        "preferred_date_from": row.try_get::<Option<chrono::NaiveDate>, _>("preferred_date_from").unwrap_or_default().map(|value| value.to_string()),
        "preferred_date_to": row.try_get::<Option<chrono::NaiveDate>, _>("preferred_date_to").unwrap_or_default().map(|value| value.to_string()),
        "preferred_time_of_day": row.try_get::<Option<String>, _>("preferred_time_of_day").unwrap_or_default(),
        "requested_provider_id": row.try_get::<Option<Uuid>, _>("requested_provider_id").unwrap_or_default(),
        "requested_provider_name": row.try_get::<Option<String>, _>("requested_provider_name").unwrap_or_default(),
        "requested_doctor_id": row.try_get::<Option<Uuid>, _>("requested_doctor_id").unwrap_or_default(),
        "requested_doctor_name": row.try_get::<Option<String>, _>("requested_doctor_name").unwrap_or_default(),
        "specialty": row.try_get::<Option<String>, _>("specialty").unwrap_or_default(),
        "location": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
        "reason": row.try_get::<Option<String>, _>("reason").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "review_note": row.try_get::<Option<String>, _>("review_note").unwrap_or_default(),
        "reviewed_by": row.try_get::<Option<Uuid>, _>("reviewed_by").unwrap_or_default(),
        "reviewed_by_name": row.try_get::<Option<String>, _>("reviewed_by_name").unwrap_or_default(),
        "reviewed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("reviewed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "requested_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "converted_appointment_id": row.try_get::<Option<Uuid>, _>("converted_appointment_id").unwrap_or_default(),
        "converted_appointment_title": row.try_get::<Option<String>, _>("converted_appointment_title").unwrap_or_default(),
        "converted_appointment_date": row.try_get::<Option<chrono::NaiveDate>, _>("converted_appointment_date").unwrap_or_default().map(|value| value.to_string()),
        "cancelled_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("cancelled_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "cancellation_reason": row.try_get::<Option<String>, _>("cancellation_reason").unwrap_or_default(),
        "cancelled_by_patient": row.try_get::<bool, _>("cancelled_by_patient").unwrap_or(false),
    })
}

pub(super) fn build_portal_appointment_request_json(
    row: &sqlx::postgres::PgRow,
) -> serde_json::Value {
    let mut value = build_appointment_request_json(row);
    if let Some(map) = value.as_object_mut() {
        map.remove("reviewed_by");
        map.remove("reviewed_by_name");
        let converted_released = row
            .try_get::<Option<bool>, _>("converted_appointment_released")
            .ok()
            .flatten()
            .unwrap_or(true);
        if !converted_released {
            map.insert(
                "converted_appointment_id".to_string(),
                serde_json::Value::Null,
            );
            map.insert(
                "converted_appointment_title".to_string(),
                serde_json::Value::Null,
            );
            map.insert(
                "converted_appointment_date".to_string(),
                serde_json::Value::Null,
            );
        }
    }
    value
}

pub(super) async fn load_appointment_request_row(
    state: &AppState,
    request_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(
        r#"SELECT par.id, par.patient_id, par.requested_by, par.order_id, par.appointment_type,
                  par.care_path_kind,
                  par.preferred_date_from, par.preferred_date_to, par.preferred_time_of_day,
                  par.requested_provider_id, par.requested_doctor_id, par.specialty, par.location,
                  par.reason, par.notes, par.status, par.review_note, par.reviewed_by,
                  par.reviewed_at, par.requested_at, par.converted_appointment_id,
                  par.cancelled_at, par.cancellation_reason, par.cancelled_by_patient,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  o.order_number,
                  provider.name AS requested_provider_name,
                  doctor.name AS requested_doctor_name,
                  reviewer.name AS reviewed_by_name,
                  converted.title AS converted_appointment_title,
                  converted.date AS converted_appointment_date,
                  (converted.portal_released_at IS NOT NULL) AS converted_appointment_released
           FROM patient_appointment_requests par
           JOIN patients p ON p.id = par.patient_id
           LEFT JOIN orders o ON o.id = par.order_id
           LEFT JOIN providers provider ON provider.id = par.requested_provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = par.requested_doctor_id
           LEFT JOIN users reviewer ON reviewer.id = par.reviewed_by
           LEFT JOIN appointments converted ON converted.id = par.converted_appointment_id
           WHERE par.id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "load appointment request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load appointment request",
        )
    })
}

pub(super) async fn list_my_appointments<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.is_online, a.appointment_type,
                  a.care_path_kind, a.followup_milestone,
                  a.status, a.location, a.category, a.created_at,
                  (a.interpreter_id IS NOT NULL AND a.interpreter_response IS DISTINCT FROM 'declined') AS has_interpreter,
                  provider.name AS provider_name,
                  doctor.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(doctor.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors
           FROM appointments a
           LEFT JOIN providers provider ON provider.id = a.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = a.doctor_id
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
           WHERE a.patient_id = $1
             AND a.appointment_type <> 'internal'
             -- Only the plan released to the patient (owner decision 2026-11-02).
             AND a.portal_released_at IS NOT NULL
             AND portal_item_visible(a.patient_id, 'appointment', a.id::text)
           ORDER BY CASE WHEN COALESCE(a.end_date, a.date) >= current_date THEN 0 ELSE 1 END,
                    CASE WHEN COALESCE(a.end_date, a.date) >= current_date THEN a.date END ASC,
                    CASE WHEN COALESCE(a.end_date, a.date) < current_date THEN a.date END DESC,
                    a.time_start"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let appointment_ids: Vec<Uuid> = rows
                .iter()
                .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
                .collect();
            let video_calls =
                match load_latest_appointment_video_calls(&state, &appointment_ids).await {
                    Ok(map) => map,
                    Err(resp) => return resp,
                };
            Json(
                rows.iter()
                    .map(|row| {
                        let appointment_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
                        build_patient_appointment_json(row, video_calls.get(&appointment_id))
                    })
                    .collect::<Vec<_>>(),
            )
            .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my appointments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointments",
            )
        }
    }
}

pub(super) async fn list_my_appointment_requests<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT par.id, par.patient_id, par.requested_by, par.order_id, par.appointment_type,
                  par.care_path_kind,
                  par.preferred_date_from, par.preferred_date_to, par.preferred_time_of_day,
                  par.requested_provider_id, par.requested_doctor_id, par.specialty, par.location,
                  par.reason, par.notes, par.status, par.review_note, par.reviewed_by,
                  par.reviewed_at, par.requested_at,
                  CASE WHEN converted.portal_released_at IS NOT NULL THEN par.converted_appointment_id ELSE NULL END AS converted_appointment_id,
                  par.cancelled_at, par.cancellation_reason, par.cancelled_by_patient,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  o.order_number,
                  provider.name AS requested_provider_name,
                  doctor.name AS requested_doctor_name,
                  reviewer.name AS reviewed_by_name,
                  CASE WHEN converted.portal_released_at IS NOT NULL THEN converted.title ELSE NULL END AS converted_appointment_title,
                  CASE WHEN converted.portal_released_at IS NOT NULL THEN converted.date ELSE NULL END AS converted_appointment_date
           FROM patient_appointment_requests par
           JOIN patients p ON p.id = par.patient_id
           LEFT JOIN orders o ON o.id = par.order_id
           LEFT JOIN providers provider ON provider.id = par.requested_provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = par.requested_doctor_id
           LEFT JOIN users reviewer ON reviewer.id = par.reviewed_by
           LEFT JOIN appointments converted ON converted.id = par.converted_appointment_id
           WHERE par.patient_id = $1
             AND par.requested_by = $2
             -- A closed cabinet keeps a request only with its kept visit.
             AND portal_item_visible(par.patient_id, 'appointment', par.converted_appointment_id::text)
           ORDER BY par.requested_at DESC"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(build_portal_appointment_request_json)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my appointment requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment requests",
            )
        }
    }
}

pub(super) async fn create_my_appointment_request<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateMyAppointmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if !matches!(body.appointment_type.as_str(), "medical" | "non_medical") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Appointment request type must be medical or non_medical",
        );
    }
    let care_path_kind = normalize_care_path_kind_input(body.care_path_kind.clone());
    if let Err(message) =
        validate_care_path_kind_for_appointment_type(&body.appointment_type, &care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }

    let preferred_date_from = match parse_query_date(body.preferred_date_from.clone(), "date_from")
    {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid preferred_date_from (YYYY-MM-DD)",
            );
        }
    };
    let preferred_date_to = match parse_query_date(body.preferred_date_to.clone(), "date_to") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid preferred_date_to (YYYY-MM-DD)",
            );
        }
    };

    if let (Some(from), Some(to)) = (preferred_date_from, preferred_date_to)
        && to < from
    {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "appointment_request_dates_inverted",
            "preferred_date_to must be on or after preferred_date_from",
        );
    }
    let today = gmed_doc_engine::app_time::today();
    if preferred_date_from.is_some_and(|date| date < today)
        || preferred_date_to.is_some_and(|date| date < today)
    {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "appointment_request_date_in_past",
            "Preferred dates must not lie in the past",
        );
    }

    let preferred_time_of_day = normalize_optional_text(body.preferred_time_of_day);
    if let Some(ref value) = preferred_time_of_day
        && !is_valid_patient_request_time_of_day(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "preferred_time_of_day must be morning, midday, afternoon, evening or flexible",
        );
    }

    if (body.requested_provider_id.is_some() || body.requested_doctor_id.is_some())
        && let Err(resp) = validate_provider_doctor_context(
            &state,
            body.requested_provider_id,
            body.requested_doctor_id,
            &body.appointment_type,
        )
        .await
    {
        return resp;
    }
    if let Err(resp) = ensure_provider_accepts_new_work(&state, body.requested_provider_id).await {
        return resp;
    }

    if let Some(order_id) = body.order_id
        && let Err(resp) =
            ensure_appointment_order_link_allowed(&state, &auth, patient_id, order_id, &deps).await
    {
        return resp;
    }

    let reason = normalize_optional_text(body.reason);
    let notes = normalize_optional_text(body.notes);
    let specialty = normalize_optional_text(body.specialty);
    let location = normalize_optional_text(body.location);

    if preferred_date_from.is_none() && preferred_date_to.is_none() && reason.is_none() {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "appointment_request_date_or_reason_required",
            "Appointment request must include a preferred date or a reason",
        );
    }

    let open_request_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM patient_appointment_requests
               WHERE patient_id = $1
                 AND requested_by = $2
                 AND appointment_type = $3
                 AND care_path_kind = $4
                 AND status IN ('requested', 'approved')
           )"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(&body.appointment_type)
    .bind(&care_path_kind)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);

    if open_request_exists {
        return coded_err(
            StatusCode::CONFLICT,
            "appointment_request_open_exists",
            "An open appointment request of this type already exists",
        );
    }

    let request_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_appointment_requests (
                patient_id, requested_by, order_id, appointment_type, care_path_kind, preferred_date_from,
                preferred_date_to, preferred_time_of_day, requested_provider_id,
                requested_doctor_id, specialty, location, reason, notes
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9,
                $10, $11, $12, $13, $14
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(body.order_id)
    .bind(&body.appointment_type)
    .bind(&care_path_kind)
    .bind(preferred_date_from)
    .bind(preferred_date_to)
    .bind(preferred_time_of_day.clone())
    .bind(body.requested_provider_id)
    .bind(body.requested_doctor_id)
    .bind(specialty.clone())
    .bind(location.clone())
    .bind(reason.clone())
    .bind(notes.clone())
    .fetch_one(&state.db)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            if e.as_database_error()
                .is_some_and(|db| db.is_unique_violation())
            {
                return coded_err(
                    StatusCode::CONFLICT,
                    "appointment_request_open_exists",
                    "An open appointment request of this type already exists",
                );
            }
            tracing::error!(error = %e, user_id = %auth.user_id, "create appointment request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment request",
            );
        }
    };

    let appointment_type = body.appointment_type.clone();

    state.audit_sender.try_send(audit::domain_event(
        "create_appointment_request",
        Some(auth.user_id),
        "appointment_request",
        Some(request_id),
        serde_json::json!({
            "patient_id": patient_id,
            "appointment_type": appointment_type.clone(),
            "care_path_kind": care_path_kind.clone(),
            "preferred_date_from": preferred_date_from.map(|value| value.to_string()),
            "preferred_date_to": preferred_date_to.map(|value| value.to_string()),
            "preferred_time_of_day": preferred_time_of_day,
            "requested_provider_id": body.requested_provider_id,
            "requested_doctor_id": body.requested_doctor_id,
            "order_id": body.order_id,
        }),
    ));

    let patient_label = sqlx::query(
        r#"SELECT patient_id, trim(concat_ws(' ', first_name, last_name)) AS patient_name
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|row| {
        let pid = row.try_get::<String, _>("patient_id").unwrap_or_default();
        let name = row.try_get::<String, _>("patient_name").unwrap_or_default();
        if pid.is_empty() {
            name
        } else if name.is_empty() {
            pid
        } else {
            format!("{pid} · {name}")
        }
    })
    .unwrap_or_else(|| "Patient".to_string());

    let recipients = gmed_mod_finance_ops::portal_requests::patient_request_recipients(
        &state.db, patient_id, None,
    )
    .await
    .unwrap_or_default();
    if let Ok(notification_rows) = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           SELECT recipient_id, 'appointment_request', $2, $3, 'appointment_request', $1, $5
           FROM unnest($4::uuid[]) AS recipient_id
           RETURNING id, user_id"#,
    )
    .bind(request_id)
    .bind(format!("New appointment request: {patient_label}"))
    .bind("A patient requested appointment planning through the portal.")
    .bind(&recipients)
    .bind(serde_json::json!({
        "patient_label": patient_label,
        "appointment_type": appointment_type.clone(),
        "specialty": specialty.clone(),
        "preferred_date_from": preferred_date_from.map(|value| value.to_string()),
    }))
    .fetch_all(&state.db)
    .await
    {
        for notification_row in notification_rows {
            let notification_id = notification_row
                .try_get::<Uuid, _>("id")
                .unwrap_or_else(|_| Uuid::nil());
            let user_id = notification_row
                .try_get::<Uuid, _>("user_id")
                .unwrap_or_else(|_| Uuid::nil());
            if notification_id != Uuid::nil() && user_id != Uuid::nil() {
                gmed_server_core::realtime::publish_notification_event(
                    &state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "appointment_request",
                        "entity_id": request_id,
                    }),
                )
                .await;
            }
        }
    }

    gmed_server_core::realtime::publish_appointment_request_event(
        &state,
        Some(auth.user_id),
        "appointment_request.created",
        request_id,
        patient_id,
        Some(auth.user_id),
        serde_json::json!({
            "appointment_type": appointment_type,
            "care_path_kind": care_path_kind,
            "status": "requested",
        }),
    )
    .await;

    match load_appointment_request_row(&state, request_id).await {
        Ok(Some(row)) => (
            StatusCode::CREATED,
            Json(build_portal_appointment_request_json(&row)),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn list_appointment_requests<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListAppointmentRequestsQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Ceo, Role::CeoAssistant, Role::PatientManager])
    {
        return resp;
    }

    if let Some(ref status) = query.status
        && !is_valid_appointment_request_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid request status");
    }
    if let Some(patient_id) = query.patient_id
        && let Err(resp) = ensure_patient_access(&state, &auth, patient_id, &deps).await
        && !matches!(auth.role, Role::Ceo | Role::CeoAssistant)
    {
        return resp;
    }

    let view_rule_scope = match deps.load_patient_view_rule_scope(&state, &auth).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let (denied_record_ids, deny_all_patients, allowed_record_ids) =
        explicit_patient_view_denials(&view_rule_scope);

    let scope_user_id = if matches!(auth.role, Role::Ceo | Role::CeoAssistant) {
        None
    } else {
        Some(auth.user_id)
    };

    match sqlx::query(
        r#"SELECT par.id, par.patient_id, par.requested_by, par.order_id, par.appointment_type,
                  par.care_path_kind,
                  par.preferred_date_from, par.preferred_date_to, par.preferred_time_of_day,
                  par.requested_provider_id, par.requested_doctor_id, par.specialty, par.location,
                  par.reason, par.notes, par.status, par.review_note, par.reviewed_by,
                  par.reviewed_at, par.requested_at, par.converted_appointment_id,
                  par.cancelled_at, par.cancellation_reason, par.cancelled_by_patient,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  o.order_number,
                  provider.name AS requested_provider_name,
                  doctor.name AS requested_doctor_name,
                  reviewer.name AS reviewed_by_name,
                  converted.title AS converted_appointment_title,
                  converted.date AS converted_appointment_date
           FROM patient_appointment_requests par
           JOIN patients p ON p.id = par.patient_id
           LEFT JOIN orders o ON o.id = par.order_id
           LEFT JOIN providers provider ON provider.id = par.requested_provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = par.requested_doctor_id
           LEFT JOIN users reviewer ON reviewer.id = par.reviewed_by
           LEFT JOIN appointments converted ON converted.id = par.converted_appointment_id
           WHERE ($1::text IS NULL OR par.status = $1)
             AND ($2::uuid IS NULL OR par.patient_id = $2)
             AND NOT (par.patient_id = ANY($4::uuid[]))
             AND (NOT $5::boolean OR par.patient_id = ANY($6::uuid[]))
             AND (
                $3::uuid IS NULL
                OR EXISTS(
                    SELECT 1
                    FROM patient_assignments pa
                    WHERE pa.patient_id = par.patient_id
                      AND pa.user_id = $3
                      AND pa.revoked_at IS NULL
                )
             )
           ORDER BY par.requested_at DESC"#,
    )
    .bind(query.status)
    .bind(query.patient_id)
    .bind(scope_user_id)
    .bind(&denied_record_ids)
    .bind(deny_all_patients)
    .bind(&allowed_record_ids)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(build_appointment_request_json)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list appointment requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment requests",
            )
        }
    }
}

pub(super) async fn review_appointment_request<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<ReviewAppointmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::AppointmentsStatus) {
        return resp;
    }
    if !is_valid_review_status(&body.status) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Review status must be approved or rejected",
        );
    }

    let row = match load_appointment_request_row(&state, id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => return resp,
    };
    let patient_id = row
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    let requested_by = row
        .try_get::<Uuid, _>("requested_by")
        .unwrap_or_else(|_| Uuid::nil());
    let current_status = row.try_get::<String, _>("status").unwrap_or_default();

    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id, &deps).await
        && auth.role != Role::Ceo
    {
        return resp;
    }
    if current_status != "requested" {
        return err(
            StatusCode::CONFLICT,
            "Only requested appointment requests can be reviewed",
        );
    }

    let next_status = body.status.clone();
    let review_note = normalize_optional_text(body.review_note);
    match sqlx::query(
        r#"UPDATE patient_appointment_requests
           SET status = $2,
               review_note = $3,
               reviewed_by = $4,
               reviewed_at = now()
           WHERE id = $1
             AND status = 'requested'"#,
    )
    .bind(id)
    .bind(&next_status)
    .bind(review_note.clone())
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::CONFLICT,
                "Only requested appointment requests can be reviewed",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "review appointment request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to review appointment request",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "review_appointment_request",
        Some(auth.user_id),
        "appointment_request",
        Some(id),
        serde_json::json!({
            "patient_id": patient_id,
            "status": next_status.clone(),
            "review_note": review_note.clone(),
        }),
    ));

    if requested_by != Uuid::nil()
        && let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params) VALUES ($1, 'appointment_request_update', $2, $3, 'appointment_request', $4, $5) RETURNING id",
        )
        .bind(requested_by)
        .bind(format!("Appointment request {next_status}"))
        .bind(
            if next_status == "approved" {
                "Your appointment request was approved and is waiting for scheduling."
            } else {
                "Your appointment request was reviewed and rejected."
            },
        )
        .bind(id)
        .bind(serde_json::json!({ "status": next_status }))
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
        "appointment_request.reviewed",
        id,
        patient_id,
        (requested_by != Uuid::nil()).then_some(requested_by),
        serde_json::json!({
            "status": next_status,
            "review_note": review_note,
        }),
    )
    .await;

    match load_appointment_request_row(&state, id).await {
        Ok(Some(row)) => Json(build_appointment_request_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn withdraw_my_appointment_request<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    body: axum::body::Bytes,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let body: CancelAppointmentRequestBody = if body.iter().all(u8::is_ascii_whitespace) {
        CancelAppointmentRequestBody::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(value) => value,
            Err(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid request body"),
        }
    };
    let reason = normalize_optional_text(body.reason);
    if reason
        .as_deref()
        .is_some_and(|value| value.chars().count() > 1000)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The reason must not exceed 1000 characters",
        );
    }
    cancel_open_appointment_request_with_deps(
        &state,
        &auth,
        id,
        Some(patient_id),
        reason,
        true,
        &deps,
    )
    .await
}

pub(super) async fn cancel_appointment_request<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<CancelAppointmentRequestBody>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::AppointmentsStatus) {
        return resp;
    }
    let reason = normalize_optional_text(body.reason);
    if !reason
        .as_deref()
        .is_some_and(|value| (3..=1000).contains(&value.chars().count()))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancellation reason of 3 to 1000 characters is required",
        );
    }
    cancel_open_appointment_request_with_deps(&state, &auth, id, None, reason, false, &deps).await
}

pub async fn cancel_open_appointment_request_with_deps<D: AppointmentsDeps>(
    state: &AppState,
    auth: &AuthUser,
    id: Uuid,
    own_patient_id: Option<Uuid>,
    reason: Option<String>,
    by_patient: bool,
    deps: &D,
) -> axum::response::Response {
    let row = match load_appointment_request_row(state, id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => return resp,
    };
    let patient_id = row
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    let requested_by = row
        .try_get::<Uuid, _>("requested_by")
        .unwrap_or_else(|_| Uuid::nil());
    let previous_status = row.try_get::<String, _>("status").unwrap_or_default();
    match own_patient_id {
        Some(own) if own != patient_id || requested_by != auth.user_id => {
            return err(StatusCode::NOT_FOUND, "Appointment request not found");
        }
        Some(_) => {}
        None => {
            if let Err(resp) = ensure_patient_change_access(state, auth, patient_id, deps).await
                && auth.role != Role::Ceo
            {
                return resp;
            }
        }
    }
    if !matches!(previous_status.as_str(), "requested" | "approved") {
        return err(
            StatusCode::CONFLICT,
            "Only a requested or approved appointment request can be cancelled",
        );
    }
    match sqlx::query(
        r#"UPDATE patient_appointment_requests
           SET status = 'cancelled',
               cancelled_at = now(),
               cancelled_by = $2,
               cancellation_reason = $3,
               cancelled_by_patient = $4
           WHERE id = $1
             AND status IN ('requested', 'approved')"#,
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(reason.as_deref())
    .bind(by_patient)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::CONFLICT,
                "Only a requested or approved appointment request can be cancelled",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "cancel appointment request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel appointment request",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        if by_patient {
            "withdraw_appointment_request"
        } else {
            "cancel_appointment_request"
        },
        Some(auth.user_id),
        "appointment_request",
        Some(id),
        serde_json::json!({
            "patient_id": patient_id,
            "from": previous_status,
            "to": "cancelled",
            "reason": reason,
            "by_patient": by_patient,
        }),
    ));

    let notifications = if by_patient {
        let recipients = gmed_mod_finance_ops::portal_requests::patient_request_recipients(
            &state.db, patient_id, None,
        )
        .await
        .unwrap_or_default();
        sqlx::query_as::<_, (Uuid, Uuid)>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
               SELECT recipient_id, 'appointment_request_withdrawn', 'Appointment request withdrawn',
                      $3, 'appointment_request', $1
               FROM unnest($2::uuid[]) AS recipient_id
               RETURNING id, user_id"#,
        )
        .bind(id)
        .bind(&recipients)
        .bind(
            serde_json::json!({
                "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
                "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default(),
                "reason": reason,
            })
            .to_string(),
        )
        .fetch_all(&state.db)
        .await
    } else if requested_by != Uuid::nil() {
        sqlx::query_as::<_, (Uuid, Uuid)>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
               VALUES ($1, 'appointment_request_update', 'Appointment request cancelled', $2,
                       'appointment_request', $3, $4, $5)
               RETURNING id, user_id"#,
        )
        .bind(requested_by)
        .bind(format!(
            "Your appointment request was cancelled.{}",
            reason
                .as_deref()
                .map(|value| format!(" Reason: {value}"))
                .unwrap_or_default()
        ))
        .bind(id)
        .bind(patient_id)
        .bind(serde_json::json!({ "status": "cancelled", "reason": reason }))
        .fetch_all(&state.db)
        .await
    } else {
        Ok(Vec::new())
    };
    match notifications {
        Ok(rows) => {
            for (notification_id, user_id) in rows {
                gmed_server_core::realtime::publish_notification_event(
                    state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "appointment_request",
                        "entity_id": id,
                    }),
                )
                .await;
            }
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "notify about cancelled appointment request");
        }
    }

    gmed_server_core::realtime::publish_appointment_request_event(
        state,
        Some(auth.user_id),
        "appointment_request.cancelled",
        id,
        patient_id,
        (requested_by != Uuid::nil()).then_some(requested_by),
        serde_json::json!({
            "status": "cancelled",
            "previous_status": previous_status,
            "by_patient": by_patient,
        }),
    )
    .await;

    match load_appointment_request_row(state, id).await {
        Ok(Some(row)) => {
            let payload = if by_patient {
                build_portal_appointment_request_json(&row)
            } else {
                build_appointment_request_json(&row)
            };
            Json(payload).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => resp,
    }
}
