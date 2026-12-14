use super::*;

#[derive(Deserialize)]
pub(super) struct CancelWithBillingReversalRequest {
    pub(super) reason: String,
    pub(super) order_leistung_id: Option<Uuid>,
    pub(super) issue_credit_note: Option<bool>,
}

pub(super) const SERVICE_NOT_BILLED_CODE: &str = "concierge_service_not_billed";

pub(super) const BILLING_REVERSAL_CANDIDATES_SQL: &str = r#"SELECT line.id, line.order_id, orders.order_number
    FROM order_leistungen line
    JOIN orders ON orders.id = line.order_id
    LEFT JOIN providers provider ON provider.id = line.provider_id
    WHERE orders.patient_id = $1
      AND line.status <> 'cancelled'
      AND line.source_medical_appointment_id IS NULL
      AND line.source_interpreter_report_id IS NULL
      AND line.doctor_id IS NULL
      AND (line.provider_id IS NULL OR provider.provider_type = 'non_medical')"#;

pub(super) async fn concierge_service_billing_reversal_options<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::InvoicesCreate) {
        return response;
    }
    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_operational_service_access(&state, &auth, &service, &deps).await {
        return response;
    }
    let patient_id: Uuid = service.try_get("patient_id").unwrap_or_default();
    let direct_order_id = service
        .try_get::<Option<Uuid>, _>("direct_order_id")
        .ok()
        .flatten();
    let appointment_order_id = direct_order_id.or(
        match service
            .try_get::<Option<Uuid>, _>("appointment_id")
            .unwrap_or_default()
        {
            Some(appointment_id) => sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT order_id FROM appointments WHERE id = $1",
            )
            .bind(appointment_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .flatten(),
            None => None,
        },
    );
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(error = %error, %service_id, "acquire billing reversal options");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let candidates = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{BILLING_REVERSAL_CANDIDATES_SQL}
         ORDER BY (line.order_id = $2) DESC NULLS LAST, line.created_at DESC, line.id
         LIMIT 30"
    )))
    .bind(patient_id)
    .bind(appointment_order_id)
    .fetch_all(&mut *conn)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, %service_id, "load billing reversal candidates");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let mut lines = Vec::with_capacity(candidates.len());
    for row in candidates {
        let line_id: Uuid = row.try_get("id").unwrap_or_default();
        match deps
            .preview_order_service_reversal(&mut conn, line_id)
            .await
        {
            Ok(Some(mut value)) => {
                if let Some(map) = value.as_object_mut() {
                    map.insert(
                        "order_number".to_string(),
                        serde_json::json!(
                            row.try_get::<Option<String>, _>("order_number")
                                .unwrap_or_default()
                        ),
                    );
                    map.insert(
                        "same_order".to_string(),
                        serde_json::json!(
                            appointment_order_id
                                == row
                                    .try_get::<Option<Uuid>, _>("order_id")
                                    .unwrap_or_default()
                        ),
                    );
                }
                lines.push(value);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, %service_id, %line_id, "preview billing reversal line");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    Json(serde_json::json!({
        "service_id": service_id,
        "billing_status": service.try_get::<String, _>("billing_status").unwrap_or_default(),
        "can_issue_credit_note": deps.can_issue_credit_notes(&auth),
        "order_lines": lines,
    }))
    .into_response()
}

pub(super) async fn cancel_concierge_service_with_billing_reversal<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<CancelWithBillingReversalRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::InvoicesCreate) {
        return response;
    }
    let reason = body.reason.trim();
    if !deps.is_valid_reversal_reason(reason) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancellation reason of 3 to 1000 characters is required",
        );
    }
    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_operational_service_access(&state, &auth, &service, &deps).await {
        return response;
    }
    let task_state = service_tasks::ServiceTaskState::from_row(&service);
    if !service_tasks::is_financially_locked(&task_state.billing_status)
        || task_state.service_status == "cancelled"
    {
        return conflict_with_code(
            SERVICE_NOT_BILLED_CODE,
            "Only a billed or settled service is cancelled with billing reversal; cancel it as usual",
        );
    }
    let patient_id: Uuid = service.try_get("patient_id").unwrap_or_default();
    if let Some(line_id) = body.order_leistung_id {
        let candidate = sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(format!(
            "{BILLING_REVERSAL_CANDIDATES_SQL} AND line.id = $2"
        )))
        .bind(patient_id)
        .bind(line_id)
        .fetch_optional(&state.db)
        .await;
        match candidate {
            Ok(Some(_)) => {}
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "The order line is not an open service line of this patient's orders",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, %service_id, "check billing reversal line");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let standalone = task_state.linked_task_id.is_none()
        && !service.try_get::<bool, _>("task_eligible").unwrap_or(false);
    let task_id = if standalone {
        None
    } else {
        match ensure_task_for_service(&state, service_id).await {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    };

    let failed = |error: sqlx::Error| {
        if let Some(response) = service_tasks::service_state_error_response(&error) {
            return response;
        }
        tracing::error!(error = %error, service_id = %service_id, "cancel concierge service with billing reversal");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => return failed(error),
    };
    if let Err(error) = service_tasks::set_audit_actor(&mut tx, auth.user_id).await {
        return failed(error);
    }
    let task_row = match task_id {
        Some(task_id) => match sqlx::query(
            r#"SELECT task.status, task.assigned_to, task.assigned_by,
                      task.archived_at IS NOT NULL AS archived, author.role AS author_role
               FROM tasks task
               JOIN users author ON author.id = task.assigned_by
               WHERE task.id = $1
               FOR UPDATE OF task"#,
        )
        .bind(task_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(row)) => Some((task_id, row)),
            Ok(None) => return err(StatusCode::NOT_FOUND, "Service task not found"),
            Err(error) => return failed(error),
        },
        None => None,
    };
    let locked = match sqlx::query_as::<_, (String, String)>(
        "SELECT status, billing_status FROM concierge_services WHERE id = $1 FOR UPDATE",
    )
    .bind(service_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(error) => return failed(error),
    };
    if !service_tasks::is_financially_locked(&locked.1) || locked.0 == "cancelled" {
        return conflict_with_code(
            SERVICE_NOT_BILLED_CODE,
            "Only a billed or settled service is cancelled with billing reversal; cancel it as usual",
        );
    }
    let steps = match &task_row {
        Some((_, task)) => {
            let task_status = task.try_get::<String, _>("status").unwrap_or_default();
            let author_role = task.try_get::<String, _>("author_role").unwrap_or_default();
            let facts = service_tasks::ServiceTaskFacts {
                service_status: &locked.0,
                billing_status: &locked.1,
                task_status: &task_status,
                task_archived: task.try_get::<bool, _>("archived").unwrap_or(false),
                task_assignee: task.try_get::<Uuid, _>("assigned_to").unwrap_or_default(),
                task_author: task.try_get::<Uuid, _>("assigned_by").unwrap_or_default(),
                task_author_role: &author_role,
            };
            match service_tasks::plan_billed_service_cancellation(&auth, &facts) {
                Ok(value) => value,
                Err(refusal) => return refusal.response(),
            }
        }
        None => Vec::new(),
    };

    let live_fc8_invoice: Option<String> = match sqlx::query_scalar(
        r#"SELECT COALESCE(invoice.invoice_number, invoice.id::text)
           FROM invoice_concierge_service_lines link
           JOIN invoices invoice ON invoice.id = link.invoice_id
           WHERE link.concierge_service_id = $1
             AND invoice.status <> 'cancelled'
             AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
           ORDER BY link.created_at DESC
           LIMIT 1"#,
    )
    .bind(service_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return failed(error),
    };
    if let Some(invoice_label) = live_fc8_invoice {
        return conflict_with_code(
            "concierge_service_invoiced_directly",
            &format!(
                "This service is billed directly on invoice {invoice_label}; cancel or credit that invoice before reversing the service"
            ),
        );
    }

    let mut reversal = None;
    if let Some(line_id) = body.order_leistung_id {
        match deps
            .reverse_order_service_in_tx(
                &mut tx,
                ReverseServiceInput {
                    leistung_id: line_id,
                    reason,
                    allow_credit_note: body.issue_credit_note.unwrap_or(false),
                    actor: &auth,
                    origin: "concierge_service_cancellation",
                    origin_id: Some(service_id),
                },
            )
            .await
        {
            Ok(value) => reversal = Some(value),
            Err(response) => return response,
        }
    }
    let discard = |reversal: Option<D::ServiceReversal>| {
        let deps = deps.clone();
        async move {
            if let Some(mut reversal) = reversal {
                deps.discard_service_reversal_documents(&mut reversal).await;
            }
        }
    };

    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_services
           SET billing_status = 'reversed',
               billing_reversed_at = now(),
               billing_reversed_by = $2,
               billing_reversal_reason = $3,
               billing_reversal_order_leistung_id = $4
           WHERE id = $1"#,
    )
    .bind(service_id)
    .bind(auth.user_id)
    .bind(reason)
    .bind(body.order_leistung_id)
    .execute(&mut *tx)
    .await
    {
        discard(reversal).await;
        return failed(error);
    }
    if let Some((task_id, _)) = &task_row
        && let Err(error) = sqlx::query(
            "UPDATE tasks SET billing_status = 'reversed', updated_at = now() WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(task_id)
        .execute(&mut *tx)
        .await
    {
        discard(reversal).await;
        return failed(error);
    }

    let mut checklist_changes = Vec::new();
    if let Some((task_id, task)) = &task_row {
        let assigned_to = task.try_get::<Uuid, _>("assigned_to").unwrap_or_default();
        let mut from = task.try_get::<String, _>("status").unwrap_or_default();
        for step in &steps {
            match service_tasks::move_service_task_in_tx(
                &mut tx,
                *task_id,
                assigned_to,
                &from,
                step,
                auth.user_id,
                "billing_reversed",
                Some(service_id),
            )
            .await
            {
                Ok(changes) => checklist_changes.extend(changes),
                Err(error) => {
                    discard(reversal).await;
                    return failed(error);
                }
            }
            from = (*step).to_string();
        }
    } else if let Err(error) = sqlx::query(
        r#"UPDATE concierge_services
           SET status = 'cancelled',
               completed_at = NULL,
               booking_decision_required_at = NULL
           WHERE id = $1"#,
    )
    .bind(service_id)
    .execute(&mut *tx)
    .await
    {
        discard(reversal).await;
        return failed(error);
    }

    let cancelled_slot = match deps
        .cancel_slot_of_cancelled_service_in_tx(&mut tx, service_id, auth.user_id)
        .await
    {
        Ok(value) => value,
        Err(response) => {
            discard(reversal).await;
            return response;
        }
    };

    let credit_notes = reversal
        .as_ref()
        .map(|value| deps.service_reversal_credit_notes_json(value))
        .unwrap_or_default();
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_diff_event(
            "reverse_concierge_service_billing",
            Some(auth.user_id),
            "concierge_service",
            Some(service_id),
            serde_json::json!({ "status": locked.0, "billing_status": locked.1 }),
            serde_json::json!({
                "status": "cancelled",
                "billing_status": "reversed",
                "reason": reason,
                "order_leistung_id": body.order_leistung_id,
                "credit_notes": credit_notes,
            }),
        ),
    )
    .await
    {
        discard(reversal).await;
        return failed(error);
    }
    if let Err(error) = tx.commit().await {
        discard(reversal).await;
        return failed(error);
    }
    if let Some(reversal) = &reversal {
        deps.publish_service_reversal(&state, auth.user_id, reversal)
            .await;
    }
    crate::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;
    deps.publish_cancelled_service_slot(&state, auth.user_id, cancelled_slot)
        .await;
    realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        "concierge_service.updated",
        service_id,
        serde_json::json!({ "status": "cancelled", "billing_status": "reversed" }),
    )
    .await;
    match load_service_row(&state, service_id).await {
        Ok(Some(row)) => {
            let mut value = build_service_json_for_actor(&row, &auth);
            if let Some(map) = value.as_object_mut() {
                map.insert(
                    "billing_reversal".to_string(),
                    serde_json::json!({
                        "order_leistung": reversal.as_ref().map(|value| deps.service_reversal_to_json(value)),
                        "credit_notes": credit_notes,
                    }),
                );
            }
            Json(value).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => response,
    }
}

pub(super) async fn keep_concierge_service_booking<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::ServicesEdit) {
        return response;
    }
    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_operational_service_access(&state, &auth, &service, &deps).await {
        return response;
    }
    let cleared = match sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
        r#"UPDATE concierge_services service
           SET booking_decision_required_at = NULL
           FROM (
               SELECT booking_decision_required_at FROM concierge_services
               WHERE id = $1 FOR UPDATE
           ) previous
           WHERE service.id = $1
             AND previous.booking_decision_required_at IS NOT NULL
           RETURNING previous.booking_decision_required_at"#,
    )
    .bind(service_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "keep concierge booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let Some(flagged_at) = cleared else {
        return err(
            StatusCode::CONFLICT,
            "This service does not wait for a booking decision",
        );
    };
    state.audit_sender.try_send(audit::domain_event(
        "keep_concierge_service_booking",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({ "flagged_at": flagged_at.to_rfc3339() }),
    ));
    realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        "concierge_service.updated",
        service_id,
        serde_json::json!({ "booking_decision": "kept" }),
    )
    .await;
    match load_service_row(&state, service_id).await {
        Ok(Some(row)) => Json(build_service_json_for_actor(&row, &auth)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => response,
    }
}

#[derive(Deserialize)]
pub(super) struct LinkConciergeServiceOrderRequest {
    pub(super) order_id: Option<Uuid>,
}

pub(super) async fn link_concierge_service_order<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<LinkConciergeServiceOrderRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::ServicesEdit) {
        return response;
    }
    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_operational_service_access(&state, &auth, &service, &deps).await {
        return response;
    }
    let patient_id: Uuid = match service.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let appointment_id = service
        .try_get::<Option<Uuid>, _>("appointment_id")
        .unwrap_or_default();
    if appointment_id.is_some() {
        return err_with_code(
            StatusCode::CONFLICT,
            "This service belongs to its appointment's order",
            "concierge_service_order_from_appointment",
        );
    }
    let previous_order_id = service
        .try_get::<Option<Uuid>, _>("direct_order_id")
        .unwrap_or_default();
    let billing_status = service
        .try_get::<String, _>("billing_status")
        .unwrap_or_else(|_| "draft".to_string());
    if service_tasks::is_financially_locked(&billing_status) {
        return conflict_with_code(
            service_tasks::AMOUNTS_LOCKED_CODE,
            "Cannot change the linked order of a billed or settled concierge service",
        );
    }
    let has_live_invoice = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM invoice_concierge_service_lines link
               JOIN invoices invoice ON invoice.id = link.invoice_id
               WHERE link.concierge_service_id = $1
                 AND invoice.status <> 'cancelled'
                 AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
           )"#,
    )
    .bind(service_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "check live invoices before linking concierge service order");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if has_live_invoice {
        return conflict_with_code(
            service_tasks::AMOUNTS_LOCKED_CODE,
            "Cannot change the linked order while this concierge service is on an open invoice or draft",
        );
    }
    if let Some(order_id) = body.order_id
        && let Err(response) = validate_service_order(&state, patient_id, order_id, &deps).await
    {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "begin concierge service order link");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) =
        sqlx::query("UPDATE concierge_services SET order_id = $2, updated_at = now() WHERE id = $1")
            .bind(service_id)
            .bind(body.order_id)
            .execute(&mut *tx)
            .await
    {
        tracing::error!(error = %error, service_id = %service_id, "link concierge service to order");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = sqlx::query(
        "UPDATE tasks SET order_id = $2, updated_at = now()
         WHERE concierge_service_id = $1 AND deleted_at IS NULL",
    )
    .bind(service_id)
    .bind(body.order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, service_id = %service_id, "sync task order_id for concierge service");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, service_id = %service_id, "commit concierge service order link");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "link_concierge_service_order",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "order_id": body.order_id,
            "previous_order_id": previous_order_id,
        }),
    ));
    realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        "concierge_service.updated",
        service_id,
        serde_json::json!({ "order_id": body.order_id }),
    )
    .await;
    match load_service_row(&state, service_id).await {
        Ok(Some(row)) => Json(build_service_json_for_actor(&row, &auth)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => response,
    }
}

pub(super) async fn validate_service_order<D: ConciergeServicesDeps>(
    state: &AppState,
    patient_id: Uuid,
    order_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM orders WHERE id = $1 AND patient_id = $2",
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "validate concierge service order");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    match status.as_deref() {
        Some("active") => Ok(()),
        Some("paused") => Err(deps.order_paused_for_new_work()),
        Some(_) => Err(err_with_code(
            StatusCode::UNPROCESSABLE_ENTITY,
            "order_id must reference an open order of the patient",
            "concierge_service_order_closed",
        )),
        None => Err(err_with_code(
            StatusCode::UNPROCESSABLE_ENTITY,
            "order_id must reference an order of the same patient",
            "concierge_service_order_other_patient",
        )),
    }
}
