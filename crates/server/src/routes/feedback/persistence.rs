use super::*;

pub(super) async fn create_feedback_record(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    body: CreateFeedbackRequest,
    source: &str,
    allow_internal_note: bool,
) -> Result<axum::response::Response, axum::response::Response> {
    validate_feedback_scores(&body)?;

    let patient_survey = source == "patient_portal";
    let context = resolve_feedback_context(
        state,
        patient_id,
        body.appointment_id,
        body.provider_id,
        body.doctor_id,
        patient_survey,
    )
    .await?;

    if source == "patient_portal"
        && let Some(appointment_id) = context.appointment_id
    {
        let duplicate_exists = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM patient_feedback_forms
                   WHERE patient_id = $1
                     AND appointment_id = $2
                     AND source = 'patient_portal'
               )"#,
        )
        .bind(patient_id)
        .bind(appointment_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if duplicate_exists {
            return Err(err(
                StatusCode::CONFLICT,
                "Feedback for this appointment was already submitted",
            ));
        }
    }

    let comments = normalize_optional(body.comments.as_deref());
    let improvement_notes = normalize_optional(body.improvement_notes.as_deref());
    let internal_note = if allow_internal_note {
        normalize_optional(body.internal_note.as_deref())
    } else {
        None
    };
    let submitted_at = Utc::now();
    let interpreter_score = stored_interpreter_score(
        patient_survey,
        context.interpreter_id,
        body.interpreter_score,
    );

    let inserted = sqlx::query(
        r#"INSERT INTO patient_feedback_forms (
                patient_id, appointment_id, provider_id, doctor_id,
                patient_manager_id, interpreter_id, concierge_id,
                submitted_by, source, status,
                overall_score, patient_manager_score, interpreter_score,
                concierge_score, treatment_score, doctor_score, organization_score,
                service_score, infrastructure_score, price_value_score,
                treatment_success, complication_reported, nps_score,
                comments, improvement_notes, internal_note, submitted_at
           ) VALUES (
                $1, $2, $3, $4,
                $5, $6, $7,
                $8, $9, 'submitted',
                $10, $11, $12,
                $13, $14, $15, $16,
                $17, $18, $19, $20, $21,
                $22, $23, $24, $25, $26
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(context.appointment_id)
    .bind(context.provider_id)
    .bind(context.doctor_id)
    .bind(context.patient_manager_id)
    .bind(context.interpreter_id)
    .bind(context.concierge_id)
    .bind(auth.user_id)
    .bind(source)
    .bind(body.overall_score)
    .bind(body.patient_manager_score)
    .bind(interpreter_score)
    .bind(body.concierge_score)
    .bind(body.treatment_score)
    .bind(body.doctor_score)
    .bind(body.organization_score)
    .bind(body.service_score)
    .bind(body.infrastructure_score)
    .bind(body.price_value_score)
    .bind(normalize_feedback_treatment_success(
        body.treatment_success.as_deref(),
    ))
    .bind(body.complication_reported.unwrap_or(false))
    .bind(body.nps_score)
    .bind(comments.clone())
    .bind(improvement_notes.clone())
    .bind(internal_note.clone())
    .bind(submitted_at)
    .fetch_one(&state.db)
    .await;

    let feedback_id = match inserted {
        Ok(row) => row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, patient_id = %patient_id, "insert feedback");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save feedback",
            ));
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "feedback_submitted",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "feedback_id": feedback_id,
            "source": source,
            "appointment_id": context.appointment_id,
            "provider_id": context.provider_id,
            "doctor_id": context.doctor_id,
            "overall_score": body.overall_score,
            "nps_score": body.nps_score,
        }),
    ));

    if source == "patient_portal" {
        let patient_label = load_patient_label(state, patient_id)
            .await
            .unwrap_or_else(|| "Patient".to_string());
        let candidate_rows = sqlx::query(
            r#"SELECT DISTINCT u.id, u.role
               FROM users u
               LEFT JOIN patient_assignments pa
                 ON pa.user_id = u.id
                AND pa.patient_id = $1
                AND pa.revoked_at IS NULL
               WHERE u.is_active = true
                 AND (
                    u.role = 'ceo'
                    OR (pa.user_id IS NOT NULL AND u.role = 'patient_manager')
                    OR (pa.user_id IS NOT NULL AND u.role = 'teamlead_interpreter' AND $2)
                    OR (pa.user_id IS NOT NULL AND u.role = 'concierge' AND $3)
                 )"#,
        )
        .bind(patient_id)
        .bind(interpreter_score.is_some())
        .bind(body.concierge_score.is_some())
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

        let mut recipient_ids = Vec::with_capacity(candidate_rows.len());
        for candidate in candidate_rows {
            let Ok(user_id) = candidate.try_get::<Uuid, _>("id") else {
                continue;
            };
            let role_name = candidate.try_get::<String, _>("role").unwrap_or_default();
            let Some(role) = Role::parse(&role_name) else {
                continue;
            };
            if role != Role::Ceo
                && crate::access::staff_user_denied_patient_view(
                    &state.db, user_id, role, patient_id,
                )
                .await
                .unwrap_or(true)
            {
                continue;
            }
            recipient_ids.push(user_id);
        }

        if !recipient_ids.is_empty()
            && let Ok(notification_rows) = sqlx::query(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
                   SELECT recipient_id, 'feedback', $2, $3, 'patient', $1, $1, $4
                   FROM unnest($5::uuid[]) AS recipient_id
                   RETURNING id, user_id"#,
            )
            .bind(patient_id)
            .bind(format!("New patient feedback: {patient_label}"))
            .bind("A patient submitted a satisfaction survey in the portal.")
            .bind(json!({ "patient_label": patient_label }))
            .bind(&recipient_ids)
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
                    crate::realtime::publish_notification_event(
                        state,
                        user_id,
                        "notification.created",
                        Some(notification_id),
                        json!({
                            "entity_type": "patient",
                            "entity_id": patient_id,
                        }),
                    )
                    .await;
                }
            }
        }
    }

    crate::realtime::publish_feedback_event(
        state,
        Some(auth.user_id),
        "feedback.submitted",
        feedback_id,
        json!({
            "patient_id": patient_id,
            "source": source,
            "appointment_id": context.appointment_id,
            "provider_id": context.provider_id,
            "doctor_id": context.doctor_id,
            "overall_score": body.overall_score,
            "nps_score": body.nps_score,
            "status": "submitted",
        }),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": feedback_id,
            "status": "submitted",
            "source": source,
            "submitted_at": submitted_at.to_rfc3339(),
        })),
    )
        .into_response())
}

pub(super) async fn resolve_feedback_context(
    state: &AppState,
    patient_id: Uuid,
    appointment_id: Option<Uuid>,
    requested_provider_id: Option<Uuid>,
    requested_doctor_id: Option<Uuid>,
    require_held_visit: bool,
) -> Result<ResolvedFeedbackContext, axum::response::Response> {
    let mut provider_id = requested_provider_id;
    let mut doctor_id = requested_doctor_id;
    let mut interpreter_id = None;

    if let Some(value) = appointment_id {
        let row = sqlx::query(
            r#"SELECT patient_id, provider_id, doctor_id, interpreter_id,
                      status, COALESCE(end_date, date) AS date, time_start, time_end
               FROM appointments
               WHERE id = $1"#,
        )
        .bind(value)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %value, "load feedback appointment");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate appointment feedback context",
            )
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Appointment not found"))?;

        let appointment_patient_id = row
            .try_get::<Uuid, _>("patient_id")
            .unwrap_or_else(|_| Uuid::nil());
        if appointment_patient_id != patient_id {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Appointment does not belong to the selected patient",
            ));
        }

        if require_held_visit
            && !appointment_took_place(
                &row.try_get::<String, _>("status").unwrap_or_default(),
                row.try_get::<chrono::NaiveDate, _>("date").ok(),
                row.try_get::<Option<chrono::NaiveTime>, _>("time_start")
                    .unwrap_or_default(),
                row.try_get::<Option<chrono::NaiveTime>, _>("time_end")
                    .unwrap_or_default(),
                crate::app_time::local(Utc::now()).naive_local(),
            )
        {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "feedback_visit_not_held",
                "Only a visit that took place can be rated",
            ));
        }

        let appointment_provider_id = row
            .try_get::<Option<Uuid>, _>("provider_id")
            .unwrap_or_default();
        let appointment_doctor_id = row
            .try_get::<Option<Uuid>, _>("doctor_id")
            .unwrap_or_default();
        if let Some(requested) = requested_provider_id
            && appointment_provider_id.is_some()
            && appointment_provider_id != Some(requested)
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Provider does not match appointment context",
            ));
        }
        if let Some(requested) = requested_doctor_id
            && appointment_doctor_id.is_some()
            && appointment_doctor_id != Some(requested)
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Doctor does not match appointment context",
            ));
        }

        provider_id = appointment_provider_id.or(provider_id);
        doctor_id = appointment_doctor_id.or(doctor_id);
        interpreter_id = row
            .try_get::<Option<Uuid>, _>("interpreter_id")
            .unwrap_or_default();
    }

    if let Some(value) = doctor_id {
        let doctor_row = sqlx::query(
            r#"SELECT COALESCE((
                   SELECT l.provider_id
                   FROM provider_doctor_links l
                   WHERE l.doctor_id = d.id
                   ORDER BY l.created_at
                   LIMIT 1
               ), d.provider_id) AS provider_id
               FROM provider_doctors d
               WHERE d.id = $1"#,
        )
        .bind(value)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, doctor_id = %value, "validate feedback doctor");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate doctor feedback context",
            )
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Doctor not found"))?;

        let doctor_provider_id = doctor_row
            .try_get::<Uuid, _>("provider_id")
            .map(Some)
            .unwrap_or_default();
        if let Some(existing_provider_id) = provider_id {
            let linked = sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                    SELECT 1
                    FROM provider_doctor_links
                    WHERE provider_id = $1
                      AND doctor_id = $2
                )"#,
            )
            .bind(existing_provider_id)
            .bind(value)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, provider_id = %existing_provider_id, doctor_id = %value, "validate feedback doctor link");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate doctor feedback context",
                )
            })?;
            if !linked {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Doctor does not belong to the selected provider",
                ));
            }
        } else {
            provider_id = doctor_provider_id;
        }
    }

    if let Some(value) = provider_id {
        let provider_exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
                .bind(value)
                .fetch_one(&state.db)
                .await
                .unwrap_or(false);
        if !provider_exists {
            return Err(err(StatusCode::NOT_FOUND, "Provider not found"));
        }
    }

    let assignment_rows = sqlx::query(
        r#"SELECT pa.user_id, u.role
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role IN ('patient_manager', 'concierge')
           ORDER BY pa.assigned_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load feedback assignment context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve feedback context",
        )
    })?;

    let mut patient_manager_id = None;
    let mut concierge_id = None;
    for row in assignment_rows {
        let role = row.try_get::<String, _>("role").unwrap_or_default();
        let user_id = row.try_get::<Uuid, _>("user_id").ok();
        if role == "patient_manager" && patient_manager_id.is_none() {
            patient_manager_id = user_id;
        }
        if role == "concierge" && concierge_id.is_none() {
            concierge_id = user_id;
        }
    }

    Ok(ResolvedFeedbackContext {
        appointment_id,
        provider_id,
        doctor_id,
        patient_manager_id,
        interpreter_id,
        concierge_id,
    })
}

pub(super) async fn load_feedback_rows(
    state: &AppState,
    auth: &AuthUser,
    query: &FeedbackListQuery,
    limit: Option<i64>,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    let role_name = match auth.role {
        Role::Ceo => "ceo",
        Role::CeoAssistant => "ceo_assistant",
        Role::PatientManager => "patient_manager",
        Role::TeamleadInterpreter => "teamlead_interpreter",
        Role::Concierge => "concierge",
        Role::ItAdmin => "it_admin",
        _ => {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    };
    let search_pattern = format!("%{}%", query.search.clone().unwrap_or_default().trim());
    let status_filter = query.status.clone().unwrap_or_default();
    let source_filter = query.source.clone().unwrap_or_default();
    let scope_by_assignment = matches!(
        auth.role,
        Role::PatientManager | Role::TeamleadInterpreter | Role::Concierge
    );
    let redact_clinical = feedback_role_redacts_clinical(auth.role);

    sqlx::query(
        r#"SELECT f.id, f.patient_id, f.appointment_id, f.provider_id, f.doctor_id,
                  f.patient_manager_id, f.interpreter_id, f.concierge_id,
                  f.submitted_by, f.reviewed_by, f.source, f.status,
                  f.overall_score, f.patient_manager_score, f.interpreter_score,
                  f.concierge_score, f.treatment_score, f.doctor_score,
                  f.organization_score, f.service_score, f.infrastructure_score,
                  f.price_value_score, f.treatment_success, f.complication_reported,
                  f.nps_score,
                  f.comments, f.improvement_notes, f.internal_note, f.review_note,
                  f.submitted_at, f.reviewed_at, f.created_at, f.updated_at,
                  p.patient_id AS patient_pid,
                  concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                  a.title AS appointment_title,
                  a.appointment_type AS appointment_type,
                  a.date AS appointment_date,
                  provider.name AS provider_name,
                  provider.provider_type AS provider_type,
                  doctor.name AS doctor_name,
                  pm.name AS patient_manager_name,
                  interpreter_user.name AS interpreter_name,
                  concierge_user.name AS concierge_name,
                  submitted_by_user.name AS submitted_by_name,
                  reviewed_by_user.name AS reviewed_by_name
           FROM patient_feedback_forms f
           JOIN patients p ON p.id = f.patient_id
           LEFT JOIN appointments a ON a.id = f.appointment_id
           LEFT JOIN providers provider ON provider.id = f.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = f.doctor_id
           LEFT JOIN users pm ON pm.id = f.patient_manager_id
           LEFT JOIN users interpreter_user ON interpreter_user.id = f.interpreter_id
           LEFT JOIN users concierge_user ON concierge_user.id = f.concierge_id
           LEFT JOIN users submitted_by_user ON submitted_by_user.id = f.submitted_by
           LEFT JOIN users reviewed_by_user ON reviewed_by_user.id = f.reviewed_by
           WHERE ($1::uuid IS NULL OR f.patient_id = $1)
             AND (
                    $2::uuid IS NULL
                    OR (
                        f.provider_id = $2
                        AND (NOT $10 OR provider.provider_type = 'non_medical')
                    )
                 )
             AND ($3::uuid IS NULL OR f.interpreter_id = $3)
             AND ($4 = '' OR f.status = $4)
             AND ($5 = '' OR f.source = $5)
             AND (
                    $6 = '%%'
                    OR concat_ws(
                        ' ',
                        p.patient_id,
                        p.first_name,
                        p.last_name,
                        CASE
                            WHEN $10 AND a.appointment_type = 'medical' THEN ''
                            ELSE COALESCE(a.title, '')
                        END,
                        CASE
                            WHEN $10 AND COALESCE(provider.provider_type, 'medical') <> 'non_medical' THEN ''
                            ELSE COALESCE(provider.name, '')
                        END,
                        CASE
                            WHEN $10 THEN ''
                            ELSE COALESCE(doctor.name, '')
                        END,
                        COALESCE(interpreter_user.name, ''),
                        COALESCE(concierge_user.name, ''),
                        COALESCE(f.comments, ''),
                        COALESCE(f.improvement_notes, '')
                    ) ILIKE $6
                 )
             AND (
                    $7 = false
                    OR EXISTS(
                        SELECT 1
                        FROM patient_assignments pa
                        WHERE pa.patient_id = f.patient_id
                          AND pa.user_id = $8
                          AND pa.revoked_at IS NULL
                    )
                 )
           ORDER BY f.submitted_at DESC, f.created_at DESC
           LIMIT COALESCE($9, 1000000)"#,
    )
    .bind(query.patient_id)
    .bind(query.provider_id)
    .bind(query.interpreter_id)
    .bind(status_filter)
    .bind(source_filter)
    .bind(search_pattern)
    .bind(scope_by_assignment)
    .bind(auth.user_id)
    .bind(limit)
    .bind(redact_clinical)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %auth.user_id, role = role_name, "load feedback rows");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load feedback workspace",
        )
    })
}
