use super::*;

pub(super) async fn create_patient_privacy_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<CreatePrivacyRequestRequest>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::PatientsMedicalEdit])
    {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    let request_type = match normalize_privacy_request_type(&body.request_type) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let source = match normalize_privacy_request_source(body.source.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reason = normalize_optional(body.reason.as_deref());
    let due_days = load_numeric_setting(&state, "patient_erasure_due_days", 30).await;
    let due_at = Utc::now() + Duration::days(due_days.max(1));
    let record_summary = match load_patient_record_summary(&state, patient_id).await {
        Ok(summary) => summary,
        Err(response) => return response,
    };
    let open_request_exists =
        match has_open_privacy_request(&state, patient_id, &request_type).await {
            Ok(value) => value,
            Err(response) => return response,
        };

    if open_request_exists {
        return open_privacy_request_exists();
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "begin create privacy request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create privacy request",
            );
        }
    };
    let request_id = match sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO patient_privacy_requests (
                patient_id, requested_by, request_type, source, status, reason, due_at, context,
                retention_until
           ) VALUES (
                $1, $2, $3, $4, 'requested', $5, $6, $7, {PATIENT_RETENTION_SNAPSHOT_SQL}
           )
           RETURNING id"#
    )))
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(&request_type)
    .bind(&source)
    .bind(reason.clone())
    .bind(due_at)
    .bind(json!({
        "record_summary": record_summary,
        "created_via": "admin_compliance_workspace",
    }))
    .fetch_one(&mut *tx)
    .await
    {
        Ok(request_id) => request_id,
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
            return open_privacy_request_exists();
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "create privacy request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create privacy request",
            );
        }
    };

    let created_audit_event = audit::domain_event(
        "privacy_request_created",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "request_id": request_id,
            "request_type": request_type,
            "source": source,
            "reason": reason,
            "due_at": due_at.to_rfc3339(),
        }),
    );
    if let Err(e) = audit::write_in_transaction(&mut tx, &created_audit_event).await {
        tracing::error!(error = %e, patient_id = %patient_id, "write privacy request created audit");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create privacy request",
        );
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, "commit create privacy request");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create privacy request",
        );
    }

    crate::realtime::publish_privacy_request_event(
        &state,
        Some(auth.user_id),
        "privacy_request.created",
        request_id,
        json!({
            "patient_id": patient_id,
            "request_type": request_type,
            "source": source,
            "status": "requested",
            "due_at": due_at.to_rfc3339(),
        }),
    )
    .await;

    match fetch_privacy_request_payload(&state, request_id).await {
        Ok(payload) => (StatusCode::CREATED, Json(payload)).into_response(),
        Err(response) => response,
    }
}

pub(super) async fn list_patient_privacy_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_capability(PRIVACY_REGISTER_READERS) {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {PRIVACY_REQUEST_COLUMNS}
           FROM patient_privacy_requests pr
           JOIN patients p ON p.id = pr.patient_id
           JOIN users rq ON rq.id = pr.requested_by
           LEFT JOIN users rv ON rv.id = pr.reviewed_by
           LEFT JOIN users ex ON ex.id = pr.executed_by
           WHERE pr.patient_id = $1
           ORDER BY pr.created_at DESC"#
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| map_privacy_request_row(&row))
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient privacy requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy requests",
            )
        }
    }
}

pub(super) async fn list_privacy_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_capability(PRIVACY_REGISTER_READERS) {
        return e;
    }

    let requires_assignment = access::requires_patient_assignment(auth.role);
    let not_denied =
        match crate::routes::patients::patient_not_denied_sql(&state, &auth, "pr.patient_id").await
        {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    let rows = if requires_assignment {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT {PRIVACY_REQUEST_COLUMNS}
               FROM patient_privacy_requests pr
               JOIN patients p ON p.id = pr.patient_id
               JOIN users rq ON rq.id = pr.requested_by
               LEFT JOIN users rv ON rv.id = pr.reviewed_by
               LEFT JOIN users ex ON ex.id = pr.executed_by
               WHERE EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = pr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )
               AND {not_denied}
               ORDER BY pr.created_at DESC
               LIMIT 100"#
        )))
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
    } else {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT {PRIVACY_REQUEST_COLUMNS}
               FROM patient_privacy_requests pr
               JOIN patients p ON p.id = pr.patient_id
               JOIN users rq ON rq.id = pr.requested_by
               LEFT JOIN users rv ON rv.id = pr.reviewed_by
               LEFT JOIN users ex ON ex.id = pr.executed_by
               WHERE {not_denied}
               ORDER BY pr.created_at DESC
               LIMIT 100"#
        )))
        .fetch_all(&state.db)
        .await
    };

    match rows {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| map_privacy_request_row(&row))
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list privacy requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy requests",
            )
        }
    }
}

pub(super) async fn review_privacy_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(request_id): Path<Uuid>,
    Json(body): Json<ReviewPrivacyRequestRequest>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::PatientsMedicalEdit])
    {
        return e;
    }

    let request = match fetch_privacy_request_meta(&state, request_id).await {
        Ok(request) => request,
        Err(response) => return response,
    };

    if let Err(e) = ensure_patient_visible(&state, &auth, request.patient_id).await {
        return e;
    }

    if matches!(request.status.as_str(), "completed" | "rejected") {
        return err(
            StatusCode::CONFLICT,
            "Privacy request can no longer be reviewed",
        );
    }

    let action = match normalize_privacy_review_action(&body.action) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reason = match decision_reason(body.reason.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };

    let revises_approval = request.status == "approved";
    if revises_approval {
        if action == "approve" {
            return err(StatusCode::CONFLICT, "Privacy request is already approved");
        }
        if !auth.can(Capability::AdminCompliance) {
            return err(
                StatusCode::FORBIDDEN,
                "Only CEO or IT admin can revise an approved privacy request",
            );
        }
        if reason.is_none() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Revising an approved request needs a reason of at least 10 characters",
            );
        }
    }
    if action == "reject" && reason.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Rejecting a request needs a reason of at least 10 characters for the data subject",
        );
    }

    let reviewed_at = Utc::now();
    let review_note = normalize_optional(body.note.as_deref());
    if review_note
        .as_deref()
        .is_some_and(|value| value.chars().count() > MAX_DECISION_REASON_CHARS)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "note too long");
    }

    let patient_retention = match running_clinical_retention(&state.db, request.patient_id).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "load patient retention for review");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to review privacy request",
            );
        }
    };
    let is_erasure = request.request_type == "erasure";
    if action == "approve"
        && is_erasure
        && let Some(retention_until) = patient_retention
    {
        return erasure_blocked_by_retention(retention_until);
    }

    let open_business = if action == "hold"
        && is_erasure
        && patient_retention.is_none()
        && body.retention_days.is_none()
    {
        match load_open_business(&state, request.patient_id).await {
            Ok(open) => Some(open).filter(|open| !open.is_empty()),
            Err(e) => {
                tracing::error!(error = %e, request_id = %request_id, "load open business for hold");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to review privacy request",
                );
            }
        }
    } else {
        None
    };
    let hold_reason = (action == "hold").then(|| {
        if open_business.is_some() {
            HOLD_REASON_OPEN_BUSINESS
        } else if patient_retention.is_some() && body.retention_days.is_none() {
            HOLD_REASON_RETENTION
        } else {
            HOLD_REASON_DATE
        }
    });

    let (next_status, retention_until) = match action.as_str() {
        "approve" => ("approved", patient_retention),
        "reject" => ("rejected", patient_retention),
        "hold" if open_business.is_some() => ("retention_hold", None),
        "hold" => {
            let until = match (body.retention_days, patient_retention) {
                (Some(days), _) => reviewed_at + Duration::days(days.max(1)),
                (None, Some(retention_until)) => retention_until,
                (None, None) => {
                    let days =
                        load_numeric_setting(&state, "patient_retention_hold_days", 3650).await;
                    reviewed_at + Duration::days(days.max(1))
                }
            };
            ("retention_hold", Some(until))
        }
        _ => unreachable!(),
    };
    let restrict_processing = is_erasure
        && next_status == "retention_hold"
        && (open_business.is_none() || body.restrict_processing == Some(true));
    let clear_retention_until = open_business.is_some();
    let next_decision_reason = if action == "approve" {
        None
    } else {
        reason.clone()
    };

    let open_business_json = open_business.as_ref().map(|open| {
        json!({
            "orders": open.orders,
            "invoices": open.invoices,
            "invoice_drafts": open.invoice_drafts,
        })
    });
    let decision_entry = json!({
        "action": action,
        "from_status": request.status,
        "to_status": next_status,
        "reason": next_decision_reason,
        "hold_reason": hold_reason,
        "open_business": open_business_json,
        "processing_restricted": restrict_processing,
        "by": auth.user_id,
        "at": reviewed_at.to_rfc3339(),
    });
    let review_context = json!({
        "review_action": action,
        "reviewed_at": reviewed_at.to_rfc3339(),
        "retention_until": retention_until.map(|value| value.to_rfc3339()),
        "hold_reason": hold_reason,
        "hold_open_business": open_business_json,
    });

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, request_id = %request_id, "review privacy request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to review privacy request",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };
    let updated = sqlx::query(
        r#"UPDATE patient_privacy_requests
           SET status = $2,
               retention_until = CASE WHEN $11 THEN NULL
                                      ELSE COALESCE($3, retention_until) END,
               review_note = COALESCE($4, review_note),
               reviewed_by = $5,
               reviewed_at = $6,
               decision_reason = $8,
               updated_at = now(),
               context = (COALESCE(context, '{}'::jsonb) || $7)
                         || jsonb_build_object(
                                'decision_history',
                                COALESCE(context->'decision_history', '[]'::jsonb)
                                    || jsonb_build_array($9::jsonb)
                            )
           WHERE id = $1 AND status = $10"#,
    )
    .bind(request_id)
    .bind(next_status)
    .bind(retention_until)
    .bind(review_note.clone())
    .bind(auth.user_id)
    .bind(reviewed_at)
    .bind(review_context)
    .bind(next_decision_reason.clone())
    .bind(&decision_entry)
    .bind(&request.status)
    .bind(clear_retention_until)
    .execute(&mut *tx)
    .await;

    match updated {
        Ok(result) if result.rows_affected() == 0 => {
            return err(
                StatusCode::CONFLICT,
                "Privacy request can no longer be reviewed",
            );
        }
        Ok(_) => {}
        Err(e) => return failed(e),
    }

    if restrict_processing
        && let Err(e) = sqlx::query(
            r#"UPDATE patients
               SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2
                       || CASE WHEN COALESCE((legal_status->>'processing_restricted')::boolean, false)
                                    AND legal_status ? 'processing_restricted_at'
                               THEN jsonb_build_object(
                                        'processing_restricted_at',
                                        legal_status->'processing_restricted_at')
                               ELSE '{}'::jsonb END,
                   updated_at = now()
               WHERE id = $1
                 AND (legal_status->>'anonymized_at') IS NULL"#,
        )
        .bind(request.patient_id)
        .bind(json!({
            "processing_restricted": true,
            "processing_restricted_at": reviewed_at.to_rfc3339(),
            "processing_restriction_request_id": request.id.to_string(),
            "processing_restriction_by": auth.user_id.to_string(),
            "processing_restriction_basis": if open_business.is_some() {
                "erasure_open_business_hold"
            } else {
                "erasure_retention_hold"
            },
            "processing_restricted_until": retention_until.map(|value| value.to_rfc3339()),
        }))
        .execute(&mut *tx)
        .await
    {
        return failed(e);
    }
    let review_audit_event = audit::domain_event(
        if revises_approval {
            "privacy_request_decision_revised"
        } else {
            "privacy_request_reviewed"
        },
        Some(auth.user_id),
        "patient",
        Some(request.patient_id),
        json!({
            "request_id": request.id,
            "request_type": request.request_type,
            "source": request.source,
            "reason": request.reason,
            "review_action": action,
            "previous_status": request.status,
            "status": next_status,
            "retention_until": retention_until.map(|value| value.to_rfc3339()),
            "review_note": review_note,
            "decision_reason": next_decision_reason,
            "processing_restricted": restrict_processing,
            "hold_reason": hold_reason,
        }),
    );
    if let Err(e) = audit::write_in_transaction(&mut tx, &review_audit_event).await {
        return failed(e);
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }

    crate::realtime::publish_privacy_request_event(
        &state,
        Some(auth.user_id),
        "privacy_request.reviewed",
        request.id,
        json!({
            "patient_id": request.patient_id,
            "request_type": request.request_type,
            "source": request.source,
            "review_action": action,
            "previous_status": request.status,
            "status": next_status,
            "retention_until": retention_until.map(|value| value.to_rfc3339()),
        }),
    )
    .await;

    if next_status == "rejected" {
        notify_patient_of_privacy_outcome(
            &state,
            request.id,
            &request.request_type,
            "privacy_request_rejected",
            "Privacy request rejected",
            "Your privacy request was rejected. The reason is shown with the request.",
        )
        .await;
    }

    match fetch_privacy_request_payload(&state, request_id).await {
        Ok(payload) => Json(payload).into_response(),
        Err(response) => response,
    }
}

pub(super) async fn record_privacy_request_step(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(request_id): Path<Uuid>,
    Json(body): Json<PrivacyRequestStepRequest>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::PatientsMedicalEdit])
    {
        return e;
    }
    let request = match fetch_privacy_request_meta(&state, request_id).await {
        Ok(request) => request,
        Err(response) => return response,
    };
    if let Err(e) = ensure_patient_visible(&state, &auth, request.patient_id).await {
        return e;
    }

    let note = normalize_optional(body.note.as_deref());
    if note.as_deref().is_some_and(|value| value.len() > 2000) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "note too long");
    }
    let is_open = !matches!(request.status.as_str(), "completed" | "rejected");
    let now = Utc::now();
    let step = body.step.trim().to_lowercase();

    let (context_key, payload, extend_days) = match step.as_str() {
        "verify_identity" => {
            let method = body.method.as_deref().map(str::trim).unwrap_or_default();
            if !matches!(
                method,
                "portal_login" | "id_document" | "callback" | "signed_letter" | "in_person"
            ) {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown identity verification method",
                );
            }
            (
                "identity_verification",
                json!({ "method": method, "at": now.to_rfc3339(), "by": auth.user_id, "note": note }),
                None,
            )
        }
        "extend_deadline" => {
            if !is_open {
                return err(StatusCode::CONFLICT, "Privacy request is already closed");
            }
            let Some(reason) = note.clone().filter(|value| value.len() >= 10) else {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "An extension needs a reason of at least 10 characters",
                );
            };
            (
                "deadline_extension",
                json!({ "reason": reason, "at": now.to_rfc3339(), "by": auth.user_id, "days": 60 }),
                Some(60_i32),
            )
        }
        "notify_recipients" => {
            let channel = body.method.as_deref().map(str::trim).unwrap_or_default();
            if !matches!(
                channel,
                "email" | "portal" | "postal_mail" | "phone" | "in_person"
            ) {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown notification channel",
                );
            }
            (
                "recipients_notification",
                json!({ "channel": channel, "at": now.to_rfc3339(), "by": auth.user_id, "note": note }),
                None,
            )
        }
        "notify_subject" => {
            let channel = body.method.as_deref().map(str::trim).unwrap_or_default();
            if !matches!(
                channel,
                "email" | "portal" | "postal_mail" | "phone" | "in_person"
            ) {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown notification channel",
                );
            }
            (
                "subject_notification",
                json!({ "channel": channel, "at": now.to_rfc3339(), "by": auth.user_id, "note": note }),
                None,
            )
        }
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown step"),
    };

    let updated = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE patient_privacy_requests
           SET context = COALESCE(context, '{}'::jsonb) || jsonb_build_object($2::text, $3::jsonb),
               due_at = CASE WHEN $4::int IS NULL THEN due_at
                             ELSE COALESCE(due_at, now()) + make_interval(days => $4::int) END,
               updated_at = now()
           WHERE id = $1
             AND ($4::int IS NULL OR NOT COALESCE(context, '{}'::jsonb) ? 'deadline_extension')
           RETURNING id"#,
    )
    .bind(request_id)
    .bind(context_key)
    .bind(&payload)
    .bind(extend_days)
    .fetch_optional(&state.db)
    .await;

    match updated {
        Ok(Some(_)) => {}
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "The deadline of this request was already extended once",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "record privacy request step");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record privacy request step",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "privacy_request_step_recorded",
        Some(auth.user_id),
        "patient",
        Some(request.patient_id),
        json!({
            "request_id": request_id,
            "request_type": request.request_type,
            "step": context_key,
            "details": payload,
        }),
    ));

    Json(json!({ "ok": true, "request_id": request_id, "step": context_key, "details": payload }))
        .into_response()
}

pub(super) async fn execute_privacy_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(request_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::PatientsMedicalEdit])
    {
        return e;
    }

    let request = match fetch_privacy_request_meta(&state, request_id).await {
        Ok(request) => request,
        Err(response) => return response,
    };

    if let Err(e) = ensure_patient_visible(&state, &auth, request.patient_id).await {
        return e;
    }

    if request.status != "approved" {
        return err(
            StatusCode::CONFLICT,
            "Privacy request must be approved before execution",
        );
    }

    if auth.role == Role::PatientManager
        && matches!(request.request_type.as_str(), "erasure" | "restriction")
    {
        return err(
            StatusCode::FORBIDDEN,
            "Only CEO or IT admin can execute this privacy request type",
        );
    }

    if privacy_request_requires_identity_verification(&request.source, &request.request_type)
        && !request.identity_verified
    {
        return err(
            StatusCode::CONFLICT,
            "Verify and record the requester's identity before executing this request",
        );
    }

    match complete_privacy_request_execution(
        &state,
        request.patient_id,
        request.id,
        &request.request_type,
        auth.user_id,
    )
    .await
    {
        Ok(payload) => Json(payload).into_response(),
        Err(response) => response,
    }
}

pub(super) async fn fetch_privacy_request_meta(
    state: &AppState,
    request_id: Uuid,
) -> Result<PrivacyRequestMeta, axum::response::Response> {
    match sqlx::query(
        r#"SELECT id, patient_id, request_type, source, status, reason,
                  COALESCE(context, '{}'::jsonb) ? 'identity_verification' AS identity_verified
           FROM patient_privacy_requests
           WHERE id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Ok(PrivacyRequestMeta {
            id: row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            patient_id: row
                .try_get::<Uuid, _>("patient_id")
                .unwrap_or_else(|_| Uuid::nil()),
            request_type: row.try_get::<String, _>("request_type").unwrap_or_default(),
            source: row.try_get::<String, _>("source").unwrap_or_default(),
            status: row.try_get::<String, _>("status").unwrap_or_default(),
            reason: row
                .try_get::<Option<String>, _>("reason")
                .unwrap_or_default(),
            identity_verified: row.try_get::<bool, _>("identity_verified").unwrap_or(false),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Privacy request not found")),
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "load privacy request");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy request",
            ))
        }
    }
}

pub(super) async fn fetch_privacy_request_payload(
    state: &AppState,
    request_id: Uuid,
) -> Result<Value, axum::response::Response> {
    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {PRIVACY_REQUEST_COLUMNS}
           FROM patient_privacy_requests pr
           JOIN patients p ON p.id = pr.patient_id
           JOIN users rq ON rq.id = pr.requested_by
           LEFT JOIN users rv ON rv.id = pr.reviewed_by
           LEFT JOIN users ex ON ex.id = pr.executed_by
           WHERE pr.id = $1"#
    )))
    .bind(request_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Ok(map_privacy_request_row(&row)),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Privacy request not found")),
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "load privacy request payload");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy request",
            ))
        }
    }
}

pub(super) async fn load_patient_record_summary(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Value, axum::response::Response> {
    match sqlx::query(
        r#"SELECT
               (SELECT count(*) FROM appointments WHERE patient_id = $1) AS appointments_count,
               (SELECT count(*) FROM cases WHERE patient_id = $1) AS cases_count,
               (SELECT count(*) FROM orders WHERE patient_id = $1) AS orders_count,
               (SELECT count(*) FROM documents WHERE patient_id = $1) AS documents_count,
               (SELECT count(*) FROM invoices WHERE patient_id = $1) AS invoices_count,
               (SELECT count(*) FROM patient_assignments WHERE patient_id = $1 AND revoked_at IS NULL) AS active_assignments_count"#,
    )
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => Ok(json!({
            "appointments": row.try_get::<i64, _>("appointments_count").unwrap_or_default(),
            "cases": row.try_get::<i64, _>("cases_count").unwrap_or_default(),
            "orders": row.try_get::<i64, _>("orders_count").unwrap_or_default(),
            "documents": row.try_get::<i64, _>("documents_count").unwrap_or_default(),
            "invoices": row.try_get::<i64, _>("invoices_count").unwrap_or_default(),
            "active_assignments": row.try_get::<i64, _>("active_assignments_count").unwrap_or_default(),
        })),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "load patient record summary");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to inspect patient retention context",
            ))
        }
    }
}

pub(super) async fn load_numeric_setting(state: &AppState, key: &str, default: i64) -> i64 {
    match sqlx::query(r#"SELECT value::TEXT AS value_text FROM system_settings WHERE key = $1"#)
        .bind(key)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row
            .try_get::<String, _>("value_text")
            .ok()
            .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
            .unwrap_or(default),
        _ => default,
    }
}

pub(super) async fn has_open_privacy_request(
    state: &AppState,
    patient_id: Uuid,
    request_type: &str,
) -> Result<bool, axum::response::Response> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM patient_privacy_requests
               WHERE patient_id = $1
                 AND request_type = $2
                 AND status IN ('requested', 'retention_hold', 'approved')
           )"#,
    )
    .bind(patient_id)
    .bind(request_type)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, request_type, "check open privacy request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate privacy request state",
        )
    })
}

pub(super) fn privacy_outcome_notice_texts(
    kind: &str,
    title: &str,
    body: &str,
) -> (
    crate::patient_notice_language::Texts,
    crate::patient_notice_language::Texts,
) {
    use crate::patient_notice_language::Texts;
    match kind {
        "privacy_request_completed" => (
            Texts::new(
                "Datenschutzanfrage erledigt",
                "Запрос по приватности выполнен",
                "Запит щодо приватності виконано",
                title,
            ),
            Texts::new(
                "Ihre Datenschutzanfrage wurde erledigt.",
                "Ваш запрос по приватности выполнен.",
                "Ваш запит щодо приватності виконано.",
                body,
            ),
        ),
        "privacy_request_rejected" => (
            Texts::new(
                "Datenschutzanfrage abgelehnt",
                "Запрос по приватности отклонён",
                "Запит щодо приватності відхилено",
                title,
            ),
            Texts::new(
                "Ihre Datenschutzanfrage wurde abgelehnt. Der Grund steht bei der Anfrage.",
                "Ваш запрос по приватности отклонён. Причина указана в запросе.",
                "Ваш запит щодо приватності відхилено. Причину вказано в запиті.",
                body,
            ),
        ),
        _ => (Texts::same(title), Texts::same(body)),
    }
}

pub(super) async fn notify_patient_of_privacy_outcome(
    state: &AppState,
    request_id: Uuid,
    request_type: &str,
    kind: &str,
    title: &str,
    body: &str,
) {
    let (title_texts, body_texts) = privacy_outcome_notice_texts(kind, title, body);
    let insert_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           SELECT u.id, $2,
                  {title_sql},
                  {body_sql},
                  'privacy_request', pr.id, $5
           FROM patient_privacy_requests pr
           JOIN users u
             ON u.is_active = true
            AND u.role = 'patient'
            AND (
                u.id = pr.requested_by
                OR EXISTS (
                    SELECT 1 FROM patient_assignments pa
                    WHERE pa.user_id = u.id
                      AND pa.patient_id = pr.patient_id
                      AND pa.revoked_at IS NULL
                )
            )
           WHERE pr.id = $1
             AND pr.source = 'patient_request'
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$3", "u", "pr.patient_id"),
        body_sql = crate::patient_notice_language::text_sql("$4", "u", "pr.patient_id"),
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(request_id)
        .bind(kind)
        .bind(title_texts.to_json())
        .bind(body_texts.to_json())
        .bind(json!({ "request_type": request_type }))
        .fetch_all(&state.db)
        .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, kind, "notify patient of privacy outcome");
            return;
        }
    };
    for row in rows {
        let notification_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        let user_id = row
            .try_get::<Uuid, _>("user_id")
            .unwrap_or_else(|_| Uuid::nil());
        if notification_id != Uuid::nil() && user_id != Uuid::nil() {
            crate::realtime::publish_notification_event(
                state,
                user_id,
                "notification.created",
                Some(notification_id),
                json!({
                    "entity_type": "privacy_request",
                    "entity_id": request_id,
                }),
            )
            .await;
        }
    }
}

pub(super) struct PrivacyExecutionOutcome {
    pub(super) execution: Value,
    pub(super) post_commit_cleanup_files: Vec<String>,
    pub(super) post_commit_chat_attachments: Vec<String>,
    pub(super) post_commit_video_rooms: Vec<String>,
    pub(super) post_commit_video_recordings: Vec<String>,
    pub(super) post_commit_imaging_files: Vec<String>,
    pub(super) post_commit_audit_events: Vec<audit::AuditEvent>,
    pub(super) post_commit_patient_events: Vec<(String, Value)>,
}

pub(super) async fn complete_privacy_request_execution(
    state: &AppState,
    patient_id: Uuid,
    request_id: Uuid,
    request_type: &str,
    actor_id: Uuid,
) -> Result<Value, axum::response::Response> {
    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "begin privacy request execution transaction");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to execute privacy request",
        )
    })?;

    let current_row = sqlx::query(
        r#"SELECT status, request_type, patient_id
           FROM patient_privacy_requests
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "lock privacy request for execution");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to execute privacy request",
        )
    })?;
    let Some(current_row) = current_row else {
        return Err(err(StatusCode::NOT_FOUND, "Privacy request not found"));
    };
    let locked_status: String = current_row.try_get("status").unwrap_or_default();
    if locked_status != "approved" {
        return Err(err(
            StatusCode::CONFLICT,
            if locked_status == "completed" {
                "Privacy request was already executed"
            } else {
                "Privacy request must be approved before execution"
            },
        ));
    }
    let locked_type: String = current_row
        .try_get("request_type")
        .unwrap_or_else(|_| request_type.to_string());
    let locked_patient_id: Uuid = current_row.try_get("patient_id").unwrap_or(patient_id);

    let outcome = match locked_type.as_str() {
        "restriction" => {
            apply_processing_restriction_in_tx(&mut tx, locked_patient_id, request_id, actor_id)
                .await?
        }
        "third_party_revoke" => {
            revoke_third_party_consents_in_tx(&mut tx, locked_patient_id, request_id, actor_id)
                .await?
        }
        "erasure" => {
            anonymize_patient_record_in_tx(
                &mut tx,
                &state.message_keys,
                locked_patient_id,
                request_id,
                actor_id,
            )
            .await?
        }
        "access" | "rectification" | "portability" | "objection" => PrivacyExecutionOutcome {
            execution: json!({
                "mode": "manual_fulfilment",
                "request_type": locked_type,
            }),
            post_commit_cleanup_files: Vec::new(),
            post_commit_chat_attachments: Vec::new(),
            post_commit_video_rooms: Vec::new(),
            post_commit_video_recordings: Vec::new(),
            post_commit_imaging_files: Vec::new(),
            post_commit_audit_events: Vec::new(),
            post_commit_patient_events: Vec::new(),
        },
        _ => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Unknown privacy request type",
            ));
        }
    };

    let executed_at = Utc::now();
    let completed = sqlx::query(
        r#"UPDATE patient_privacy_requests
           SET status = 'completed',
               executed_by = $2,
               executed_at = $3,
               updated_at = now(),
               context = COALESCE(context, '{}'::jsonb) || $4
           WHERE id = $1 AND status = 'approved'"#,
    )
    .bind(request_id)
    .bind(actor_id)
    .bind(executed_at)
    .bind(json!({ "execution": outcome.execution }))
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "complete privacy request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to finalize privacy request",
        )
    })?;
    if completed.rows_affected() == 0 {
        return Err(err(
            StatusCode::CONFLICT,
            "Privacy request was already executed",
        ));
    }

    for event in &outcome.post_commit_audit_events {
        audit::write_in_transaction(&mut tx, event)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, request_id = %request_id, "write privacy execution audit");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to finalize privacy request",
                )
            })?;
    }

    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "commit privacy request execution");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to finalize privacy request",
        )
    })?;

    if !outcome.post_commit_chat_attachments.is_empty() {
        let _ = remove_redacted_chat_attachments(
            locked_patient_id,
            outcome.post_commit_chat_attachments,
        )
        .await;
    }
    for storage_key in &outcome.post_commit_cleanup_files {
        crate::routes::documents::remove_document_blob(storage_key).await;
    }
    for storage_key in &outcome.post_commit_video_recordings {
        crate::video::privacy::remove_recording_blob(storage_key).await;
    }
    crate::routes::imaging::remove_imaging_blobs(&outcome.post_commit_imaging_files).await;
    if !outcome.post_commit_video_rooms.is_empty()
        && let Some(video) = state.video.clone()
    {
        let rooms = outcome.post_commit_video_rooms;
        tokio::spawn(async move {
            video.delete_rooms(&rooms).await;
        });
    }
    for (event_type, payload) in outcome.post_commit_patient_events {
        crate::realtime::publish_patient_event(
            state,
            Some(actor_id),
            &event_type,
            locked_patient_id,
            payload,
        )
        .await;
    }

    let execution = outcome.execution;
    let request_type = locked_type.as_str();
    let patient_id = locked_patient_id;

    if request_type == "erasure"
        && let Err(e) = sqlx::query(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, params)
               SELECT u.id, 'privacy_erasure_completed', 'Erasure completed',
                      'The deletion you requested has been carried out.', '{}'::jsonb
               FROM patient_privacy_requests pr
               JOIN users u ON u.id = pr.requested_by
               WHERE pr.id = $1 AND u.role = 'patient' AND u.is_active"#,
        )
        .bind(request_id)
        .execute(&state.db)
        .await
    {
        tracing::error!(error = %e, request_id = %request_id, "notify erasure requester");
    }
    if request_type != "erasure" {
        notify_patient_of_privacy_outcome(
            state,
            request_id,
            request_type,
            "privacy_request_completed",
            "Privacy request completed",
            "Your privacy request has been completed.",
        )
        .await;
    }

    state.audit_sender.try_send(audit::domain_event(
        "privacy_request_executed",
        Some(actor_id),
        "patient",
        Some(patient_id),
        json!({
            "request_id": request_id,
            "request_type": request_type,
            "executed_at": executed_at.to_rfc3339(),
            "execution": execution,
        }),
    ));

    crate::realtime::publish_privacy_request_event(
        state,
        Some(actor_id),
        "privacy_request.executed",
        request_id,
        json!({
            "patient_id": patient_id,
            "request_type": request_type,
            "status": "completed",
            "executed_at": executed_at.to_rfc3339(),
            "execution": execution.clone(),
        }),
    )
    .await;

    Ok(json!({
        "ok": true,
        "request_id": request_id,
        "patient_id": patient_id,
        "request_type": request_type,
        "execution": execution,
    }))
}

pub(super) async fn apply_processing_restriction_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    request_id: Uuid,
    actor_id: Uuid,
) -> Result<PrivacyExecutionOutcome, axum::response::Response> {
    let restricted_at = Utc::now();
    let restriction_payload = json!({
        "processing_restricted": true,
        "processing_restricted_at": restricted_at.to_rfc3339(),
        "processing_restriction_request_id": request_id.to_string(),
        "processing_restriction_by": actor_id.to_string(),
    });

    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(restriction_payload)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "apply processing restriction");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply processing restriction",
        )
    })?;

    Ok(PrivacyExecutionOutcome {
        execution: json!({
            "mode": "restriction",
            "restricted": true,
            "restricted_at": restricted_at.to_rfc3339(),
        }),
        post_commit_cleanup_files: Vec::new(),
        post_commit_chat_attachments: Vec::new(),
        post_commit_video_rooms: Vec::new(),
        post_commit_video_recordings: Vec::new(),
        post_commit_imaging_files: Vec::new(),
        post_commit_audit_events: Vec::new(),
        post_commit_patient_events: Vec::new(),
    })
}

pub(super) fn map_privacy_request_row(row: &PgRow) -> Value {
    let context = row
        .try_get::<Option<Value>, _>("context")
        .unwrap_or_default()
        .unwrap_or_else(|| json!({}));
    let due_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_at")
        .unwrap_or_default();
    let source = row.try_get::<String, _>("source").unwrap_or_default();
    let request_type = row.try_get::<String, _>("request_type").unwrap_or_default();
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    let identity_verification_required =
        privacy_request_requires_identity_verification(&source, &request_type);
    let patient_retention_until = row
        .try_get::<Option<DateTime<Utc>>, _>("patient_retention_until")
        .unwrap_or_default();
    let is_open = matches!(status.as_str(), "requested" | "retention_hold" | "approved");
    let is_overdue = matches!(status.as_str(), "requested" | "approved")
        && due_at.is_some_and(|value| value < Utc::now());

    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
        "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
        "requested_by_name": row.try_get::<String, _>("requested_by_name").unwrap_or_default(),
        "reviewed_by_name": row.try_get::<Option<String>, _>("reviewed_by_name").unwrap_or_default(),
        "executed_by_name": row.try_get::<Option<String>, _>("executed_by_name").unwrap_or_default(),
        "erasure_blocked_by_retention": is_open
            && request_type == "erasure"
            && patient_retention_until.is_some(),
        "request_type": request_type,
        "source": source,
        "created_via": context
            .get("created_via")
            .and_then(Value::as_str)
            .or_else(|| context.get("origin").and_then(Value::as_str)),
        "status": status,
        "reason": row.try_get::<Option<String>, _>("reason").unwrap_or_default(),
        "due_at": due_at.map(|value| value.to_rfc3339()),
        "retention_until": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("retention_until").unwrap_or_default().map(|value| value.to_rfc3339()),
        "patient_retention_until": patient_retention_until.map(|value| value.to_rfc3339()),
        "review_note": row.try_get::<Option<String>, _>("review_note").unwrap_or_default(),
        "decision_reason": row.try_get::<Option<String>, _>("decision_reason").unwrap_or_default(),
        "decision_history": context.get("decision_history").cloned().unwrap_or_else(|| json!([])),
        "identity_verification_required": identity_verification_required,
        "requested_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "reviewed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("reviewed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "executed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("executed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "record_summary": context.get("record_summary").cloned(),
        "manual_override": context.get("manual_override").and_then(Value::as_bool).unwrap_or(false),
        "is_overdue": is_overdue,
        "identity_verification": context.get("identity_verification").cloned(),
        "deadline_extension": context.get("deadline_extension").cloned(),
        "subject_notification": context.get("subject_notification").cloned(),
        "recipients_notification": context.get("recipients_notification").cloned(),
        "hold_reason": (status == "retention_hold")
            .then(|| context.get("hold_reason").and_then(Value::as_str))
            .flatten(),
        "hold_open_business": (status == "retention_hold")
            .then(|| context.get("hold_open_business").cloned())
            .flatten(),
        "patient_open_business": row
            .try_get::<Option<bool>, _>("patient_open_business")
            .unwrap_or_default()
            .unwrap_or(false),
        "patient_languages": row
            .try_get::<Option<Vec<String>>, _>("patient_languages")
            .unwrap_or_default()
            .unwrap_or_default(),
    })
}
