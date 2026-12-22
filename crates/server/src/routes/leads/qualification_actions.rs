use super::*;

pub(super) async fn load_lead_lifecycle(
    state: &AppState,
    lead_id: Uuid,
    qualification_status: &str,
    failed_outcome_status: &str,
    converted_patient_id: Option<Uuid>,
    created_at: chrono::DateTime<chrono::Utc>,
    failed_processed_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Value, axum::response::Response> {
    let mut history =
        crate::routes::workflow_lifecycle::load_history(state, "lead", lead_id).await?;
    let current_stage = current_lead_stage(qualification_status, failed_outcome_status);

    if history.is_empty() {
        let fallback_created_at = failed_processed_at.unwrap_or(created_at);
        history.push(json!({
            "from_stage": Value::Null,
            "to_stage": current_stage,
            "transition_kind": "created",
            "note": Value::Null,
            "metadata": {},
            "changed_by": Value::Null,
            "created_at": fallback_created_at.to_rfc3339(),
        }));
    }

    Ok(json!({
        "current_stage": current_lead_stage(qualification_status, failed_outcome_status),
        "stage_entered_at": crate::routes::workflow_lifecycle::stage_entered_at(&history, &current_lead_stage(qualification_status, failed_outcome_status))
            .or_else(|| failed_processed_at.map(|value| value.to_rfc3339()))
            .or_else(|| Some(created_at.to_rfc3339())),
        "can_convert": failed_outcome_status == "none"
            && converted_patient_id.is_none()
            && qualification_status == "qualified",
        "can_resolve_failed": failed_outcome_status == "none"
            && converted_patient_id.is_none(),
        "history": history,
    }))
}

pub(super) fn lead_gate_err(
    message: &str,
    blocking_reasons: &[String],
    readiness: &Value,
) -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": StatusCode::UNPROCESSABLE_ENTITY
                .canonical_reason()
                .unwrap_or("error"),
            "message": message,
            "blocking_reasons": blocking_reasons,
            "readiness": readiness,
        })),
    )
        .into_response()
}

pub(super) fn lead_gate_err_coded(
    code: &str,
    message: &str,
    blocking_reasons: &[String],
    readiness: &Value,
) -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": StatusCode::UNPROCESSABLE_ENTITY
                .canonical_reason()
                .unwrap_or("error"),
            "code": code,
            "message": message,
            "blocking_reasons": blocking_reasons,
            "readiness": readiness,
        })),
    )
        .into_response()
}

pub(super) async fn promote_lead_to_console(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsEdit) {
        return e;
    }

    let current = match sqlx::query(
        r#"SELECT intake_source, source, flow, qualification_status,
                  failed_outcome_status, converted_patient_id, console_promoted_at
           FROM leads
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "load lead before console promotion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let failed_outcome_status = current
        .try_get::<String, _>("failed_outcome_status")
        .unwrap_or_else(|_| "none".to_string());
    if failed_outcome_status == "delete_anonymized" {
        return err(
            StatusCode::CONFLICT,
            "Deleted leads cannot be promoted to console",
        );
    }

    if let Some(patient_id) = current
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .unwrap_or_default()
    {
        return lead_converted_response(patient_id);
    }

    let previous_type = lead_type_from_origin(
        current
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("console_promoted_at")
            .unwrap_or_default()
            .is_some(),
        current
            .try_get::<Option<String>, _>("intake_source")
            .unwrap_or_default()
            .as_deref(),
        current
            .try_get::<Option<String>, _>("source")
            .unwrap_or_default()
            .as_deref(),
        current
            .try_get::<Option<String>, _>("flow")
            .unwrap_or_default()
            .as_deref(),
    );

    let promoted = async {
        let mut tx = state.db.begin().await?;
        let result = sqlx::query(
            r#"UPDATE leads
               SET console_promoted_at = COALESCE(console_promoted_at, now()),
                   console_promoted_by = COALESCE(console_promoted_by, $2),
                   created_by = COALESCE(created_by, $2),
                   updated_at = now()
               WHERE id = $1
                 AND converted_patient_id IS NULL
                 AND failed_outcome_status <> 'delete_anonymized'"#,
        )
        .bind(lead_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(false);
        }
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "promote_lead_to_console",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({
                    "previous_lead_type": previous_type,
                    "lead_type": "console",
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok::<bool, sqlx::Error>(true)
    }
    .await;
    match promoted {
        Ok(true) => {
            let qualification_status = current
                .try_get::<String, _>("qualification_status")
                .unwrap_or_else(|_| "new".to_string());
            if let Err(resp) = crate::routes::workflow_lifecycle::record_event(
                &state,
                crate::routes::workflow_lifecycle::RecordEvent {
                    entity_type: "lead",
                    entity_id: lead_id,
                    from_stage: Some(&qualification_status),
                    to_stage: &qualification_status,
                    transition_kind: "promoted_to_console",
                    changed_by: Some(auth.user_id),
                    note: Some("Lead promoted into console workflow"),
                    metadata: json!({
                        "previous_lead_type": previous_type,
                        "lead_type": "console",
                    }),
                },
            )
            .await
            {
                return resp;
            }

            crate::realtime::publish_lead_event(
                &state,
                Some(auth.user_id),
                "lead.promoted_to_console",
                lead_id,
                json!({
                    "previous_lead_type": previous_type,
                    "lead_type": "console",
                }),
            )
            .await;

            Json(json!({
                "ok": true,
                "lead_type": "console",
            }))
            .into_response()
        }
        Ok(false) => err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "promote lead to console");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn qualify_lead(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<QualifyRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsEdit) {
        return e;
    }

    match body.status.as_str() {
        "new" | "in_progress" | "qualified" | "not_qualified" => {}
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status"),
    }
    let not_qualified_reason = if body.status == "not_qualified" {
        body.reason
            .as_deref()
            .map(|reason| reason.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|reason| !reason.is_empty())
    } else {
        None
    };
    if not_qualified_reason
        .as_ref()
        .is_some_and(|reason| reason.chars().count() > NOT_QUALIFIED_REASON_MAX_CHARS)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Reason is too long");
    }

    let current = match sqlx::query(
        r#"SELECT qualification_status, converted_patient_id, failed_outcome_status
           FROM leads
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "load lead before qualify");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let current_status: String = current.try_get("qualification_status").unwrap_or_default();
    let converted_patient_id: Option<Uuid> =
        current.try_get("converted_patient_id").unwrap_or_default();
    let failed_outcome_status: String = current
        .try_get("failed_outcome_status")
        .unwrap_or_else(|_| "none".to_string());

    if let Some(patient_id) = converted_patient_id {
        return lead_converted_response(patient_id);
    }
    if failed_outcome_status == "delete_anonymized" {
        return err(
            StatusCode::CONFLICT,
            "Lead payload is already deleted via failed-lead workflow",
        );
    }
    if !lead_status_transition_allowed(&current_status, &body.status) {
        return err(StatusCode::CONFLICT, "Status transition is not allowed");
    }

    if body.status == "qualified" {
        let readiness = match load_lead_conversion_readiness(&state, lead_id).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
            Err(resp) => return resp,
        };
        if !readiness.qualification_ready {
            return lead_gate_err(
                "Lead is not qualification-ready",
                &readiness.qualification_reasons,
                &readiness.payload,
            );
        }
    }

    let restores_archived_lead = failed_outcome_status == "archived"
        && matches!(body.status.as_str(), "new" | "in_progress" | "qualified");
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "begin lead qualification");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    match sqlx::query(
        "UPDATE leads
         SET qualification_status = $2,
             status_changed_at = CASE WHEN qualification_status <> $2 THEN now() ELSE status_changed_at END,
             failed_outcome_status = CASE WHEN $2 IN ('new', 'in_progress', 'qualified') THEN 'none' ELSE failed_outcome_status END,
             -- The reason of not_qualified starts the failed-lead workflow;
             -- an archived or deleted lead keeps the reason it was processed with.
             -- Back in work it has no outcome and no reason: the history keeps
             -- it (QA 2026-10-31: «Дубликат» stayed on the reopened lead).
             failed_reason = CASE
                 WHEN $2 IN ('new', 'in_progress', 'qualified') THEN NULL
                 WHEN $2 = 'not_qualified' AND $4::text IS NOT NULL
                      AND failed_outcome_status = 'none' THEN $4
                 ELSE failed_reason
             END
         WHERE id = $1 AND qualification_status = $3",
    )
    .bind(lead_id)
    .bind(&body.status)
    .bind(&current_status)
    .bind(&not_qualified_reason)
    .execute(&mut *tx)
    .await
    {
        Ok(r) if r.rows_affected() > 0 => {
            if restores_archived_lead
                && let Err(e) = crate::routes::lead_portal_account::reopen_after_archive_in_tx(
                    &mut tx,
                    lead_id,
                    auth.user_id,
                )
                .await
            {
                tracing::error!(error = %e, lead_id = %lead_id, "reopen logins of a restored lead");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            let reopened_order_ids = if restores_archived_lead {
                match crate::routes::orders::reopen_withdrawn_lead_orders_in_tx(
                    &mut tx,
                    lead_id,
                    auth.user_id,
                )
                .await
                {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            } else {
                Vec::new()
            };
            if let Err(e) = audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "qualify_lead",
                    Some(auth.user_id),
                    "lead",
                    Some(lead_id),
                    json!({
                        "status": body.status.clone(),
                        "previous_status": current_status.clone(),
                        "reason": not_qualified_reason.as_deref().map(anonymised_failure_reason),
                        "reason_free_text": not_qualified_reason
                            .as_deref()
                            .is_some_and(failure_reason_is_free_text),
                    }),
                ),
            )
            .await
            {
                tracing::error!(error = %e, lead_id = %lead_id, "audit lead qualification");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            if current_status != body.status
                && let Err(resp) = crate::routes::workflow_lifecycle::record_event_tx(
                    &mut tx,
                    crate::routes::workflow_lifecycle::RecordEvent {
                        entity_type: "lead",
                        entity_id: lead_id,
                        from_stage: Some(current_status.as_str()),
                        to_stage: &body.status,
                        transition_kind: "status_change",
                        changed_by: Some(auth.user_id),
                        note: not_qualified_reason.as_deref(),
                        metadata: json!({
                            "status": body.status.clone(),
                        }),
                    },
                )
                .await
            {
                return resp;
            }
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, lead_id = %lead_id, "commit lead qualification");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            for order_id in &reopened_order_ids {
                crate::realtime::publish_order_event(
                    &state,
                    Some(auth.user_id),
                    "order.status_changed",
                    *order_id,
                    json!({
                        "from_status": "cancelled",
                        "status": "active",
                        "note": "lead_restored",
                    }),
                )
                .await;
            }
            crate::realtime::publish_lead_event(
                &state,
                Some(auth.user_id),
                "lead.status_changed",
                lead_id,
                json!({
                    "from_status": current_status,
                    "status": body.status,
                }),
            )
            .await;
            Json(json!({ "ok": true })).into_response()
        }
        Ok(_) => err(
            StatusCode::CONFLICT,
            "The lead status changed meanwhile; reload the lead and try again",
        ),
        Err(e) => {
            tracing::error!(error = %e, "qualify lead");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn resolve_failed_lead(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<FailedLeadResolutionRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsEdit) {
        return e;
    }

    let resolution = body.resolution.trim().to_lowercase();
    if !is_valid_failed_lead_resolution(&resolution) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid failed lead resolution",
        );
    }

    let reason = body.reason.trim();
    if reason.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Failure reason is required",
        );
    }

    if resolution == "delete" && !matches!(auth.role, Role::PatientManager | Role::Ceo) {
        return err(
            StatusCode::FORBIDDEN,
            "Only patient managers or CEO may delete failed leads",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "begin failed-lead resolution");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to resolve failed lead",
            );
        }
    };
    let current = match sqlx::query(
        r#"SELECT qualification_status,
                  converted_patient_id,
                  failed_outcome_status
           FROM leads
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, "load failed-lead context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to resolve failed lead",
            );
        }
    };

    let current_status: String = current.try_get("qualification_status").unwrap_or_default();
    let converted_patient_id: Option<Uuid> =
        current.try_get("converted_patient_id").unwrap_or_default();
    let failed_outcome_status: String = current
        .try_get("failed_outcome_status")
        .unwrap_or_else(|_| "none".to_string());

    if let Some(patient_id) = converted_patient_id {
        return lead_converted_response(patient_id);
    }
    if failed_outcome_status != "none" {
        return err(
            StatusCode::CONFLICT,
            "Failed-lead workflow was already processed for this lead",
        );
    }

    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let (typed_reason, typed_note) = (failure_reason_is_free_text(reason), note.is_some());
    let (reason, note) = if resolution == "archive" {
        (reason, note)
    } else {
        (anonymised_failure_reason(reason), None)
    };
    let outcome_status = if resolution == "archive" {
        "archived"
    } else {
        "delete_anonymized"
    };
    let lifecycle_stage = if resolution == "archive" {
        "archived"
    } else {
        "deleted"
    };

    let withdrawn_orders = match crate::routes::orders::withdraw_lead_orders_in_tx(
        &mut tx,
        lead_id,
        auth.user_id,
        if resolution == "archive" {
            crate::routes::orders::LEAD_ARCHIVED_CANCELLATION_REASON
        } else {
            crate::routes::orders::LEAD_DELETED_CANCELLATION_REASON
        },
        anonymised_failure_reason(reason),
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let lead_audit = audit::domain_event(
        "resolve_failed_lead",
        Some(auth.user_id),
        "lead",
        Some(lead_id),
        json!({
            "resolution": resolution.clone(),
            "reason": anonymised_failure_reason(reason),
            "reason_free_text": typed_reason,
            "note_present": typed_note,
            "failed_from_status": current_status.clone(),
        }),
    );
    let lifecycle = crate::routes::workflow_lifecycle::RecordEvent {
        entity_type: "lead",
        entity_id: lead_id,
        from_stage: Some(current_status.as_str()),
        to_stage: lifecycle_stage,
        transition_kind: lifecycle_stage,
        changed_by: Some(auth.user_id),
        note: Some(reason),
        metadata: json!({
            "resolution": outcome_status,
            "note": note,
        }),
    };
    let update_result = if resolution == "archive" {
        async {
            let result = sqlx::query(
                r#"UPDATE leads
                   SET qualification_status = 'archived',
                       status_changed_at = now(),
                       failed_outcome_status = 'archived',
                       failed_from_status = $2,
                       failed_reason = $3,
                       failed_note = $4,
                       failed_processed_at = now(),
                       failed_processed_by = $5
                   WHERE id = $1 AND converted_patient_id IS NULL AND failed_outcome_status='none'"#,
            )
            .bind(lead_id)
            .bind(current_status.clone())
            .bind(reason)
            .bind(note)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await?;
            if result.rows_affected() > 0 {
                crate::routes::lead_payer_link::revoke_for_archive(&mut tx, lead_id, auth.user_id).await?;
                crate::routes::lead_portal_account::close_for_archive_in_tx(&mut tx, lead_id, auth.user_id).await?;
                audit::write_in_transaction(&mut tx, &lead_audit).await?;
                crate::routes::workflow_lifecycle::insert_event(&mut tx, lifecycle).await?;
            }
            Ok::<_, sqlx::Error>(LeadPurgeOutcome {
                result,
                purged_prospect: None,
                removed_blobs: Vec::new(),
                open_video_rooms: Vec::new(),
                removed_video_recordings: Vec::new(),
                removed_imaging_files: Vec::new(),
            })
        }
        .await
    } else {
        purge_lead_and_prospect_in_tx(
            &mut tx,
            LeadPurge {
                lead_id,
                failed_from_status: Some(current_status.clone()),
                reason,
                system_note: None,
                processed_by: Some(auth.user_id),
                lead_audit,
                lifecycle,
            },
        )
        .await
    };
    let update_result = match update_result {
        Ok(purged) if purged.result.rows_affected() > 0 => {
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, lead_id = %lead_id, "commit failed-lead resolution");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to resolve failed lead",
                );
            }
            for storage_key in &purged.removed_blobs {
                crate::routes::documents::remove_document_blob(storage_key).await;
            }
            cleanup_purged_lead_video_artifacts(&state, &purged).await;
            crate::routes::orders::publish_withdrawn_lead_orders(
                &state,
                auth.user_id,
                &withdrawn_orders,
            )
            .await;
            Ok(purged.result)
        }
        Ok(purged) => Ok(purged.result),
        Err(error) => Err(error),
    };

    match update_result {
        Ok(result) if result.rows_affected() > 0 => {
            crate::realtime::publish_lead_event(
                &state,
                Some(auth.user_id),
                "lead.failed_resolved",
                lead_id,
                json!({
                    "resolution": outcome_status,
                    "reason": anonymised_failure_reason(reason),
                    "note_present": note.is_some(),
                    "failed_from_status": current_status,
                }),
            )
            .await;

            let refreshed = match sqlx::query(
                r#"SELECT qualification_status,
                          converted_patient_id,
                          failed_outcome_status,
                          failed_from_status,
                          failed_reason,
                          failed_note,
                          failed_processed_at,
                          failed_processed_by,
                          created_at
                   FROM leads
                   WHERE id = $1"#,
            )
            .bind(lead_id)
            .fetch_one(&state.db)
            .await
            {
                Ok(row) => row,
                Err(e) => {
                    tracing::error!(error = %e, lead_id = %lead_id, "reload failed lead");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to resolve failed lead",
                    );
                }
            };

            let lifecycle = match load_lead_lifecycle(
                &state,
                lead_id,
                &refreshed
                    .try_get::<String, _>("qualification_status")
                    .unwrap_or_default(),
                &refreshed
                    .try_get::<String, _>("failed_outcome_status")
                    .unwrap_or_else(|_| "none".to_string()),
                refreshed
                    .try_get::<Option<Uuid>, _>("converted_patient_id")
                    .unwrap_or_default(),
                refreshed
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .unwrap_or_else(|_| chrono::Utc::now()),
                refreshed
                    .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("failed_processed_at")
                    .unwrap_or_default(),
            )
            .await
            {
                Ok(value) => value,
                Err(resp) => return resp,
            };

            Json(json!({
                "ok": true,
                "failed_outcome": failed_outcome_payload(&refreshed),
                "lifecycle": lifecycle,
            }))
            .into_response()
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(e) => {
            tracing::error!(error = %e, lead_id = %lead_id, resolution, "resolve failed lead");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to resolve failed lead",
            )
        }
    }
}
