use super::*;

pub(super) async fn update_phase<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<PhaseRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    match body.phase.as_str() {
        "discovery" => {}
        "intake" => {}
        "execution" => {}
        "closure" => {}
        "followup" => {}
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid phase"),
    }

    let order_context = match sqlx::query(
        r#"SELECT COALESCE(o.patient_id, l.converted_patient_id) AS patient_id,
                  o.phase, o.status, o.created_at
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "load order lifecycle context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let patient_id = order_context
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let Some(patient_id) = patient_id else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order must be linked to a patient before changing its lifecycle phase",
        );
    };
    let current_phase: String = order_context.try_get("phase").unwrap_or_default();
    let current_status: String = order_context.try_get("status").unwrap_or_default();
    if current_status != "active" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!(
                "Order status must be active before changing phase (currently {current_status})"
            ),
        );
    }
    let created_at: chrono::DateTime<chrono::Utc> = order_context
        .try_get("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let phase_note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    if current_phase == body.phase {
        return Json(serde_json::json!({"ok": true})).into_response();
    }

    match next_order_phase(&current_phase) {
        Some(next_phase) if next_phase == body.phase => {}
        Some(next_phase) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!("Only the next lifecycle phase is allowed: {next_phase}"),
            );
        }
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order already reached the final lifecycle phase",
            );
        }
    }

    let readiness = match load_order_process_readiness(&state, order_id, Some(patient_id)).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let lifecycle_gate =
        match load_order_transition_gate(&state, order_id, &current_phase, &readiness).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    if lifecycle_gate.blocked {
        return lifecycle_gate_err(&body.phase, &lifecycle_gate.reasons);
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "begin order phase change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let locked = match sqlx::query(
        r#"SELECT COALESCE(o.patient_id, l.converted_patient_id) AS patient_id,
                  o.phase, o.status
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1
           FOR NO KEY UPDATE OF o"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "lock order for phase change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let locked_phase: String = locked.try_get("phase").unwrap_or_default();
    let locked_status: String = locked.try_get("status").unwrap_or_default();
    if locked_phase != current_phase || locked_status != "active" {
        return err(
            StatusCode::CONFLICT,
            "The order changed meanwhile; reload the order and try again",
        );
    }
    let Some(locked_patient_id) = locked
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order must be linked to a patient before changing its lifecycle phase",
        );
    };
    let readiness =
        match load_order_process_readiness(&state, order_id, Some(locked_patient_id)).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let lifecycle_gate =
        match load_order_transition_gate(&state, order_id, &locked_phase, &readiness).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    if lifecycle_gate.blocked {
        return lifecycle_gate_err(&body.phase, &lifecycle_gate.reasons);
    }
    let phase_update = sqlx::query(
        "UPDATE orders SET phase = $2 WHERE id = $1 AND phase = $3 AND status = 'active'",
    )
    .bind(order_id)
    .bind(&body.phase)
    .bind(&current_phase)
    .execute(&mut *tx)
    .await;
    if let Ok(result) = &phase_update
        && result.rows_affected() > 0
    {
        if let Err(e) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "update_phase",
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "phase": body.phase.clone(),
                    "from_phase": current_phase.clone(),
                    "note": phase_note.clone(),
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %e, order_id = %order_id, "audit order phase change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(resp) = gmed_server_core::workflow_lifecycle::record_event_tx(
            &mut tx,
            gmed_server_core::workflow_lifecycle::RecordEvent {
                entity_type: "order",
                entity_id: order_id,
                from_stage: Some(current_phase.as_str()),
                to_stage: &body.phase,
                transition_kind: "phase_change",
                changed_by: Some(auth.user_id),
                note: phase_note.as_deref(),
                metadata: serde_json::json!({
                    "from_phase": current_phase.clone(),
                    "to_phase": body.phase.clone(),
                    "created_at": created_at.to_rfc3339(),
                }),
            },
        )
        .await
        {
            return resp;
        }
        if let Err(e) = tx.commit().await {
            tracing::error!(error = %e, order_id = %order_id, "commit order phase change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    match phase_update {
        Ok(r) if r.rows_affected() > 0 => {
            if let Err(resp) =
                gmed_mod_concierge::workflow_checklists::ensure_default_order_workflow(
                    &state,
                    order_id,
                    Some(auth.user_id),
                )
                .await
            {
                return resp;
            }
            if let Err(resp) = gmed_mod_concierge::workflow_checklists::resolve_passed_phase_items(
                &state,
                order_id,
                &body.phase,
                auth.user_id,
            )
            .await
            {
                return resp;
            }
            gmed_server_core::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.phase_changed",
                order_id,
                serde_json::json!({
                    "from_phase": current_phase,
                    "phase": body.phase,
                    "note": phase_note,
                }),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => err(
            StatusCode::CONFLICT,
            "The order changed meanwhile; reload the order and try again",
        ),
        Err(e) => {
            tracing::error!(error = %e, "update phase");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn update_process_gates<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderProcessGatesRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let package_coverage_status = body
        .package_coverage_status
        .map(|value| value.to_lowercase());

    if package_coverage_status.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No process gate changes supplied",
        );
    }
    if package_coverage_status.is_some() && !matches!(auth.role, Role::PatientManager | Role::Ceo) {
        return err(
            StatusCode::FORBIDDEN,
            "Only patient managers or CEO may decide package coverage",
        );
    }

    if let Some(ref value) = package_coverage_status
        && !is_valid_package_coverage_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid package_coverage_status",
        );
    }

    let patient_id =
        match ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
            Err(resp) => return resp,
        };
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE orders
           SET package_coverage_status = COALESCE($2, package_coverage_status),
               package_coverage_note = CASE WHEN $2 IS NOT NULL THEN $3 ELSE package_coverage_note END,
               package_coverage_decided_by = CASE WHEN $2 IS NOT NULL THEN $4 ELSE package_coverage_decided_by END,
               package_coverage_decided_at = CASE WHEN $2 IS NOT NULL THEN now() ELSE package_coverage_decided_at END
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(package_coverage_status.clone())
    .bind(body.package_coverage_note.clone())
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let realtime_payload = serde_json::json!({
                "package_coverage_status": package_coverage_status,
                "package_coverage_note": body.package_coverage_note,
            });
            state.audit_sender.try_send(audit::domain_event(
                "update_order_process_gates",
                Some(auth.user_id),
                "order",
                Some(order_id),
                realtime_payload.clone(),
            ));
            gmed_server_core::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.process_gates_updated",
                order_id,
                realtime_payload,
            )
            .await;

            match load_order_process_readiness(&state, order_id, Some(patient_id)).await {
                Ok(readiness) => Json(readiness.payload).into_response(),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update process gates");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order process gates",
            )
        }
    }
}

pub(super) async fn update_debt_management<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderDebtManagementRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    if body.status.is_none()
        && body.note.is_none()
        && body.owner_user_id.is_none()
        && body.next_review_at.is_none()
        && body.last_contact_at.is_none()
        && body.resolution_note.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No debt-management changes supplied",
        );
    }

    let status = body
        .status
        .as_ref()
        .map(|value| value.trim().to_lowercase());
    if let Some(ref value) = status
        && !gmed_mod_invoices::debt_management::is_valid_debt_management_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid debt-management status",
        );
    }

    let note_supplied = body.note.is_some();
    let owner_user_id_supplied = body.owner_user_id.is_some();
    let owner_user_id = body.owner_user_id.flatten();
    let resolution_note_supplied = body.resolution_note.is_some();
    let next_review_supplied = body.next_review_at.is_some();
    let last_contact_supplied = body.last_contact_at.is_some();
    let next_review_at = match parse_optional_datetime(
        body.next_review_at
            .as_ref()
            .and_then(|value| value.as_deref()),
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let last_contact_at = match parse_optional_datetime(
        body.last_contact_at
            .as_ref()
            .and_then(|value| value.as_deref()),
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let note = body
        .note
        .as_ref()
        .and_then(|value| value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let resolution_note = body
        .resolution_note
        .as_ref()
        .and_then(|value| value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    if let Some(owner_user_id) = owner_user_id {
        let exists = match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)",
        )
        .bind(owner_user_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, user_id = %owner_user_id, "validate debt owner");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update debt-management state",
                );
            }
        };
        if !exists {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Debt owner not found");
        }
    }

    let patient_id =
        match ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
            Err(resp) => return resp,
        };
    if let Err(resp) =
        gmed_mod_invoices::debt_management::ensure_order_debt_management_state(&state, order_id)
            .await
    {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE order_debt_management
           SET status = COALESCE($2, status),
               note = CASE WHEN $3::bool THEN $4 ELSE note END,
               owner_user_id = CASE WHEN $13::bool THEN $5 ELSE owner_user_id END,
               next_review_at = CASE WHEN $6::bool THEN $7 ELSE next_review_at END,
               last_contact_at = CASE WHEN $8::bool THEN $9 ELSE last_contact_at END,
               resolution_note = CASE WHEN $10::bool THEN $11 ELSE resolution_note END,
               resolved_at = CASE
                   WHEN $2 = 'cleared' THEN now()
                   WHEN $2 IS NOT NULL THEN NULL
                   ELSE resolved_at
               END,
               resolved_by = CASE
                   WHEN $2 = 'cleared' THEN $12
                   WHEN $2 IS NOT NULL THEN NULL
                   ELSE resolved_by
               END
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .bind(status.clone())
    .bind(note_supplied)
    .bind(note.clone())
    .bind(owner_user_id)
    .bind(next_review_supplied)
    .bind(next_review_at)
    .bind(last_contact_supplied)
    .bind(last_contact_at)
    .bind(resolution_note_supplied)
    .bind(resolution_note.clone())
    .bind(auth.user_id)
    .bind(owner_user_id_supplied)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let realtime_payload = serde_json::json!({
                "status": status,
                "note": note,
                "owner_user_id": owner_user_id,
                "next_review_at": next_review_at.map(|value| value.to_rfc3339()),
                "last_contact_at": last_contact_at.map(|value| value.to_rfc3339()),
                "resolution_note": resolution_note,
            });
            state.audit_sender.try_send(audit::domain_event(
                "update_order_debt_management",
                Some(auth.user_id),
                "order",
                Some(order_id),
                realtime_payload.clone(),
            ));
            gmed_server_core::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.debt_management_updated",
                order_id,
                realtime_payload,
            )
            .await;

            match load_order_process_readiness(&state, order_id, Some(patient_id)).await {
                Ok(readiness) => Json(readiness.payload).into_response(),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update debt-management");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update debt-management state",
            )
        }
    }
}

pub(super) async fn update_planning_preparation<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderPlanningPreparationRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    if body.treatment_plan_status.is_none()
        && body.treatment_plan_note.is_none()
        && body.medical_required.is_none()
        && body.non_medical_required.is_none()
        && body.interpreter_required.is_none()
        && body.preparation_documents_status.is_none()
        && body.interpreter_briefing_status.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No planning/preparation changes supplied",
        );
    }

    let treatment_plan_status = body.treatment_plan_status.map(|value| value.to_lowercase());
    let preparation_documents_status = body
        .preparation_documents_status
        .map(|value| value.to_lowercase());
    let interpreter_briefing_status = body
        .interpreter_briefing_status
        .map(|value| value.to_lowercase());

    if let Some(ref value) = treatment_plan_status
        && !is_valid_treatment_plan_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid treatment_plan_status",
        );
    }
    if let Some(ref value) = preparation_documents_status
        && !is_valid_preparation_documents_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid preparation_documents_status",
        );
    }
    if let Some(ref value) = interpreter_briefing_status
        && !is_valid_interpreter_briefing_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid interpreter_briefing_status",
        );
    }

    if let Err(resp) = ensure_order_planning_preparation_state(&state, order_id).await {
        return resp;
    }

    let current = match sqlx::query(
        r#"SELECT non_medical_required, interpreter_required,
                  treatment_plan_status, preparation_documents_status, interpreter_briefing_status
           FROM order_planning_preparation
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "load planning state before update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order planning/preparation",
            );
        }
    };

    let effective_interpreter_required = body
        .interpreter_required
        .unwrap_or_else(|| current.try_get("interpreter_required").unwrap_or(false));
    let current_briefing_status: String = current
        .try_get("interpreter_briefing_status")
        .unwrap_or_else(|_| "pending".to_string());
    let effective_interpreter_briefing_status = resolve_interpreter_briefing_status(
        effective_interpreter_required,
        interpreter_briefing_status.as_deref(),
        &current_briefing_status,
    );

    match sqlx::query(
        r#"UPDATE order_planning_preparation
           SET treatment_plan_status = COALESCE($2, treatment_plan_status),
               -- Only a real change of the status moves its actor and time
               -- (a repeated click keeps the first one).
               treatment_plan_status_updated_at = CASE
                    WHEN $2 IS NOT NULL AND $2 IS DISTINCT FROM treatment_plan_status THEN now()
                    ELSE treatment_plan_status_updated_at
               END,
               treatment_plan_status_updated_by = CASE
                    WHEN $2 IS NOT NULL AND $2 IS DISTINCT FROM treatment_plan_status THEN $8
                    ELSE treatment_plan_status_updated_by
               END,
               treatment_plan_note = CASE WHEN $3::text IS NOT NULL THEN $3 ELSE treatment_plan_note END,
               medical_required = COALESCE($9, medical_required),
               non_medical_required = COALESCE($4, non_medical_required),
               interpreter_required = COALESCE($5, interpreter_required),
               preparation_documents_status = COALESCE($6, preparation_documents_status),
               interpreter_briefing_status = $7,
               plan_finalized_at = CASE
                    WHEN $2 = 'finalized' THEN COALESCE(plan_finalized_at, now())
                    WHEN $2 IS NOT NULL AND $2 <> 'finalized' THEN NULL
                    ELSE plan_finalized_at
               END,
               plan_finalized_by = CASE
                    WHEN $2 = 'finalized' THEN COALESCE(plan_finalized_by, $8)
                    WHEN $2 IS NOT NULL AND $2 <> 'finalized' THEN NULL
                    ELSE plan_finalized_by
               END,
               preparation_documents_sent_at = CASE
                    WHEN $6 = 'sent' THEN COALESCE(preparation_documents_sent_at, now())
                    WHEN $6 IS NOT NULL AND $6 <> 'sent' THEN NULL
                    ELSE preparation_documents_sent_at
               END,
               preparation_documents_sent_by = CASE
                    WHEN $6 = 'sent' THEN COALESCE(preparation_documents_sent_by, $8)
                    WHEN $6 IS NOT NULL AND $6 <> 'sent' THEN NULL
                    ELSE preparation_documents_sent_by
               END,
               interpreter_briefed_at = CASE
                    WHEN $7 = 'completed' THEN COALESCE(interpreter_briefed_at, now())
                    WHEN $7 <> 'completed' THEN NULL
                    ELSE interpreter_briefed_at
               END,
               interpreter_briefed_by = CASE
                    WHEN $7 = 'completed' THEN COALESCE(interpreter_briefed_by, $8)
                    WHEN $7 <> 'completed' THEN NULL
                    ELSE interpreter_briefed_by
               END
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .bind(treatment_plan_status.clone())
    .bind(body.treatment_plan_note.clone())
    .bind(body.non_medical_required)
    .bind(body.interpreter_required)
    .bind(preparation_documents_status.clone())
    .bind(effective_interpreter_briefing_status.clone())
    .bind(auth.user_id)
    .bind(body.medical_required)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let realtime_payload = serde_json::json!({
                "treatment_plan_status": treatment_plan_status,
                "treatment_plan_note": body.treatment_plan_note,
                "medical_required": body.medical_required,
                "non_medical_required": body.non_medical_required,
                "interpreter_required": body.interpreter_required,
                "preparation_documents_status": preparation_documents_status,
                "interpreter_briefing_status": effective_interpreter_briefing_status,
            });
            state.audit_sender.try_send(audit::domain_event(
                "update_order_planning_preparation",
                Some(auth.user_id),
                "order",
                Some(order_id),
                realtime_payload.clone(),
            ));
            gmed_server_core::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.planning_preparation_updated",
                order_id,
                realtime_payload,
            )
            .await;

            match load_order_planning_readiness(&state, order_id).await {
                Ok(readiness) => Json(readiness.payload).into_response(),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update planning/preparation");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order planning/preparation",
            )
        }
    }
}

pub(super) async fn update_execution_flow<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderExecutionFlowRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    if body.arrival_status.is_none()
        && body.medical_execution_status.is_none()
        && body.non_medical_execution_status.is_none()
        && body.interpreter_service_status.is_none()
        && body.issue_status.is_none()
        && body.deviation_note.is_none()
        && body.execution_summary.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No execution-flow changes supplied",
        );
    }

    let arrival_status = body.arrival_status.map(|value| value.to_lowercase());
    let medical_execution_status = body
        .medical_execution_status
        .map(|value| value.to_lowercase());
    let non_medical_execution_status = body
        .non_medical_execution_status
        .map(|value| value.to_lowercase());
    let interpreter_service_status = body
        .interpreter_service_status
        .map(|value| value.to_lowercase());
    let issue_status = body.issue_status.map(|value| value.to_lowercase());
    let deviation_note_supplied = body.deviation_note.is_some();
    let deviation_note = normalize_optional_text(body.deviation_note.flatten());
    let execution_summary_supplied = body.execution_summary.is_some();
    let execution_summary = normalize_optional_text(body.execution_summary.flatten());

    if let Some(ref value) = arrival_status
        && !is_valid_execution_arrival_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid arrival_status");
    }
    if let Some(ref value) = medical_execution_status
        && !is_valid_execution_step_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid medical_execution_status",
        );
    }
    if let Some(ref value) = non_medical_execution_status
        && !is_valid_execution_step_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid non_medical_execution_status",
        );
    }
    if let Some(ref value) = interpreter_service_status
        && !is_valid_execution_step_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid interpreter_service_status",
        );
    }
    if let Some(ref value) = issue_status
        && !is_valid_execution_issue_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid issue_status");
    }

    if let Err(resp) = ensure_order_execution_flow_state(&state, order_id).await {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE order_execution_flows
           SET arrival_status = COALESCE($2, arrival_status),
               medical_execution_status = COALESCE($3, medical_execution_status),
               non_medical_execution_status = COALESCE($4, non_medical_execution_status),
               interpreter_service_status = COALESCE($5, interpreter_service_status),
               issue_status = COALESCE($6, issue_status),
               deviation_note = CASE WHEN $7::bool THEN $8 ELSE deviation_note END,
               execution_summary = CASE WHEN $9::bool THEN $10 ELSE execution_summary END,
               arrival_recorded_at = CASE
                   WHEN $2 = 'arrived' THEN COALESCE(arrival_recorded_at, now())
                   WHEN $2 IS NOT NULL AND $2 <> 'arrived' THEN NULL
                   ELSE arrival_recorded_at
               END,
               arrival_recorded_by = CASE
                   WHEN $2 = 'arrived' THEN COALESCE(arrival_recorded_by, $11)
                   WHEN $2 IS NOT NULL AND $2 <> 'arrived' THEN NULL
                   ELSE arrival_recorded_by
               END,
               medical_completed_at = CASE
                   WHEN $3 = 'completed' THEN COALESCE(medical_completed_at, now())
                   WHEN $3 IS NOT NULL AND $3 <> 'completed' THEN NULL
                   ELSE medical_completed_at
               END,
               medical_completed_by = CASE
                   WHEN $3 = 'completed' THEN COALESCE(medical_completed_by, $11)
                   WHEN $3 IS NOT NULL AND $3 <> 'completed' THEN NULL
                   ELSE medical_completed_by
               END,
               non_medical_completed_at = CASE
                   WHEN $4 = 'completed' THEN COALESCE(non_medical_completed_at, now())
                   WHEN $4 IS NOT NULL AND $4 <> 'completed' THEN NULL
                   ELSE non_medical_completed_at
               END,
               non_medical_completed_by = CASE
                   WHEN $4 = 'completed' THEN COALESCE(non_medical_completed_by, $11)
                   WHEN $4 IS NOT NULL AND $4 <> 'completed' THEN NULL
                   ELSE non_medical_completed_by
               END,
               interpreter_completed_at = CASE
                   WHEN $5 = 'completed' THEN COALESCE(interpreter_completed_at, now())
                   WHEN $5 IS NOT NULL AND $5 <> 'completed' THEN NULL
                   ELSE interpreter_completed_at
               END,
               interpreter_completed_by = CASE
                   WHEN $5 = 'completed' THEN COALESCE(interpreter_completed_by, $11)
                   WHEN $5 IS NOT NULL AND $5 <> 'completed' THEN NULL
                   ELSE interpreter_completed_by
               END,
               issues_resolved_at = CASE
                   WHEN $6 = 'resolved' THEN COALESCE(issues_resolved_at, now())
                   WHEN $6 IS NOT NULL AND $6 <> 'resolved' THEN NULL
                   ELSE issues_resolved_at
               END,
               issues_resolved_by = CASE
                   WHEN $6 = 'resolved' THEN COALESCE(issues_resolved_by, $11)
                   WHEN $6 IS NOT NULL AND $6 <> 'resolved' THEN NULL
                   ELSE issues_resolved_by
               END
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .bind(arrival_status.clone())
    .bind(medical_execution_status.clone())
    .bind(non_medical_execution_status.clone())
    .bind(interpreter_service_status.clone())
    .bind(issue_status.clone())
    .bind(deviation_note_supplied)
    .bind(deviation_note.clone())
    .bind(execution_summary_supplied)
    .bind(execution_summary.clone())
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let realtime_payload = serde_json::json!({
                "arrival_status": arrival_status,
                "medical_execution_status": medical_execution_status,
                "non_medical_execution_status": non_medical_execution_status,
                "interpreter_service_status": interpreter_service_status,
                "issue_status": issue_status,
                "deviation_note": deviation_note,
                "execution_summary": execution_summary,
            });
            state.audit_sender.try_send(audit::domain_event(
                "update_order_execution_flow",
                Some(auth.user_id),
                "order",
                Some(order_id),
                realtime_payload.clone(),
            ));
            gmed_server_core::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.execution_flow_updated",
                order_id,
                realtime_payload,
            )
            .await;

            match load_order_execution_readiness(&state, order_id).await {
                Ok(readiness) => Json(readiness.payload).into_response(),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update execution flow");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order execution flow",
            )
        }
    }
}

pub(super) async fn update_followup_flow<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderFollowupFlowRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    if body.doctor_followup_status.is_none()
        && body.followup_1w_status.is_none()
        && body.followup_1m_status.is_none()
        && body.followup_6m_status.is_none()
        && body.followup_1w_date.is_none()
        && body.followup_1m_date.is_none()
        && body.followup_6m_date.is_none()
        && body.package_end_date.is_none()
        && body.package_end_status.is_none()
        && body.results_handoff_status.is_none()
        && body.followup_summary.is_none()
        && body.cancel_open_visits_for.is_empty()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No follow-up changes supplied",
        );
    }

    let doctor_followup_status = body
        .doctor_followup_status
        .map(|value| value.to_lowercase());
    let followup_1w_status = body.followup_1w_status.map(|value| value.to_lowercase());
    let followup_1m_status = body.followup_1m_status.map(|value| value.to_lowercase());
    let followup_6m_status = body.followup_6m_status.map(|value| value.to_lowercase());
    let package_end_status = body.package_end_status.map(|value| value.to_lowercase());
    let results_handoff_status = body
        .results_handoff_status
        .map(|value| value.to_lowercase());
    let followup_summary_supplied = body.followup_summary.is_some();
    let followup_summary = normalize_optional_text(body.followup_summary.flatten());

    if let Some(ref value) = doctor_followup_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid doctor_followup_status",
        );
    }
    if let Some(ref value) = followup_1w_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid followup_1w_status",
        );
    }
    if let Some(ref value) = followup_1m_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid followup_1m_status",
        );
    }
    if let Some(ref value) = followup_6m_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid followup_6m_status",
        );
    }
    if let Some(ref value) = package_end_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid package_end_status",
        );
    }
    if let Some(ref value) = results_handoff_status
        && !is_valid_results_handoff_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid results_handoff_status",
        );
    }

    let package_end_date_supplied = body.package_end_date.is_some();
    let package_end_date = match body
        .package_end_date
        .as_ref()
        .and_then(|value| value.as_deref())
    {
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => match chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d") {
            Ok(value) => Some(value),
            Err(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid package_end_date (YYYY-MM-DD)",
                );
            }
        },
        None => None,
    };

    let followup_1w_date = match parse_optional_date_update(
        body.followup_1w_date.as_ref().map(|v| v.as_deref()),
        "followup_1w_date",
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let followup_1m_date = match parse_optional_date_update(
        body.followup_1m_date.as_ref().map(|v| v.as_deref()),
        "followup_1m_date",
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let followup_6m_date = match parse_optional_date_update(
        body.followup_6m_date.as_ref().map(|v| v.as_deref()),
        "followup_6m_date",
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut cancel_milestones: Vec<&'static str> = Vec::new();
    for requested in &body.cancel_open_visits_for {
        let requested = requested.trim().to_lowercase();
        let Some(spec) = FOLLOWUP_MILESTONE_SPECS
            .iter()
            .find(|spec| spec.key == requested)
        else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid cancel_open_visits_for milestone",
            );
        };
        if !cancel_milestones.contains(&spec.key) {
            cancel_milestones.push(spec.key);
        }
    }

    if let Err(resp) = ensure_order_followup_flow_state(&state, order_id).await {
        return resp;
    }

    let failed = |error: sqlx::Error, context: &'static str| {
        tracing::error!(error = %error, order_id = %order_id, "{context}");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order follow-up flow",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin follow-up flow update"),
    };
    let current = match sqlx::query(
        r#"SELECT doctor_followup_status, followup_1w_status, followup_1m_status,
                  followup_6m_status, package_end_status,
                  followup_1w_date, followup_1m_date, followup_6m_date
           FROM order_followup_flows
           WHERE order_id = $1
           FOR UPDATE"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock follow-up flow"),
    };
    let visits = match load_followup_visits(&mut *tx, order_id).await {
        Ok(value) => value,
        Err(error) => return failed(error, "load follow-up visits"),
    };

    let today = gmed_doc_engine::app_time::today();
    let mut cancel_visit_ids = Vec::new();
    for spec in &FOLLOWUP_MILESTONE_SPECS {
        let (requested_status, requested_date) = match spec.key {
            "doctor" => (doctor_followup_status.as_deref(), None),
            "post_1w" => (followup_1w_status.as_deref(), followup_1w_date),
            "post_1m" => (followup_1m_status.as_deref(), followup_1m_date),
            "post_6m" => (followup_6m_status.as_deref(), followup_6m_date),
            _ => (package_end_status.as_deref(), None),
        };
        let stored_status: String = current.try_get(spec.status_column).unwrap_or_default();
        let stored_date: Option<chrono::NaiveDate> = spec
            .date_column
            .and_then(|column| current.try_get::<Option<chrono::NaiveDate>, _>(column).ok())
            .flatten();
        let status = requested_status.unwrap_or(stored_status.as_str());
        let planned_date = requested_date.unwrap_or(stored_date);
        let due_date = requested_date.flatten().or(stored_date);

        if status == "completed"
            && (stored_status != "completed" || planned_date != stored_date)
            && let Some(block) = followup_completion_block(&visits, spec.key, due_date, today)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({
                    "error": StatusCode::UNPROCESSABLE_ENTITY
                        .canonical_reason()
                        .unwrap_or("error"),
                    "message": block.reason(spec.label),
                    "details": block.details(spec.key),
                })),
            )
                .into_response();
        }

        if cancel_milestones.contains(&spec.key) {
            if status != "not_required" {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Follow-up visits are cancelled only together with marking their milestone not required",
                );
            }
            cancel_visit_ids.extend(
                followup_milestone_visits(&visits, spec.key)
                    .filter(|visit| visit.is_open())
                    .map(|visit| visit.id),
            );
        }
    }

    match sqlx::query(
        r#"UPDATE order_followup_flows
           SET doctor_followup_status = COALESCE($2, doctor_followup_status),
               followup_1w_status = COALESCE($3, followup_1w_status),
               followup_1m_status = COALESCE($4, followup_1m_status),
               followup_6m_status = COALESCE($5, followup_6m_status),
               package_end_date = CASE WHEN $6::bool THEN $7 ELSE package_end_date END,
               package_end_status = COALESCE($8, package_end_status),
               results_handoff_status = COALESCE($9, results_handoff_status),
               followup_summary = CASE WHEN $10::bool THEN $11 ELSE followup_summary END,
               followup_1w_date = CASE WHEN $12::bool THEN $13 ELSE followup_1w_date END,
               followup_1m_date = CASE WHEN $14::bool THEN $15 ELSE followup_1m_date END,
               followup_6m_date = CASE WHEN $16::bool THEN $17 ELSE followup_6m_date END
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .bind(doctor_followup_status.clone())
    .bind(followup_1w_status.clone())
    .bind(followup_1m_status.clone())
    .bind(followup_6m_status.clone())
    .bind(package_end_date_supplied)
    .bind(package_end_date)
    .bind(package_end_status.clone())
    .bind(results_handoff_status.clone())
    .bind(followup_summary_supplied)
    .bind(followup_summary.clone())
    .bind(followup_1w_date.is_some())
    .bind(followup_1w_date.flatten())
    .bind(followup_1m_date.is_some())
    .bind(followup_1m_date.flatten())
    .bind(followup_6m_date.is_some())
    .bind(followup_6m_date.flatten())
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "update follow-up flow"),
    }

    let cancelled_appointment_ids = match deps
        .cancel_open_appointments_in_tx(&mut tx, &cancel_visit_ids, auth.user_id)
        .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(error) = tx.commit().await {
        return failed(error, "commit follow-up flow update");
    }

    let realtime_payload = serde_json::json!({
        "doctor_followup_status": doctor_followup_status,
        "followup_1w_status": followup_1w_status,
        "followup_1m_status": followup_1m_status,
        "followup_6m_status": followup_6m_status,
        "followup_1w_date": followup_1w_date.map(|value| value.map(|date| date.to_string())),
        "followup_1m_date": followup_1m_date.map(|value| value.map(|date| date.to_string())),
        "followup_6m_date": followup_6m_date.map(|value| value.map(|date| date.to_string())),
        "package_end_date": package_end_date.map(|value| value.to_string()),
        "package_end_status": package_end_status,
        "results_handoff_status": results_handoff_status,
        "followup_summary": followup_summary,
        "cancelled_appointment_ids": cancelled_appointment_ids,
    });
    state.audit_sender.try_send(audit::domain_event(
        "update_order_followup_flow",
        Some(auth.user_id),
        "order",
        Some(order_id),
        realtime_payload.clone(),
    ));
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.followup_flow_updated",
        order_id,
        realtime_payload,
    )
    .await;
    deps.publish_cancelled_order_appointments(
        &state,
        auth.user_id,
        order_id,
        &cancelled_appointment_ids,
        "followup_not_required",
    )
    .await;

    match load_order_followup_readiness(&state, order_id).await {
        Ok(readiness) => Json(readiness.payload).into_response(),
        Err(resp) => resp,
    }
}
