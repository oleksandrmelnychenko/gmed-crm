use super::*;

pub(super) async fn update_status<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<StatusUpdate>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsStatus) {
        return e;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if !is_valid_appointment_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let needs_series_lock = match body
        .recurrence_scope
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None | Some("single") => false,
        Some("following" | "series") => true,
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recurrence_scope must be single, following or series",
            );
        }
    };
    let prelocked_series_id = if needs_series_lock {
        let series_id = match sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT recurrence_series_id FROM appointments WHERE id = $1",
        )
        .bind(apt_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(Some(value))) => value,
            Ok(Some(None)) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Appointment is not recurring",
                );
            }
            Ok(None) => return err(StatusCode::NOT_FOUND, "Not found"),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "load appointment series before status update");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Err(resp) = acquire_appointment_series_lock(&mut tx, series_id).await {
            return resp;
        }
        Some(series_id)
    } else {
        None
    };
    let appointment_ctx = match sqlx::query(
        r#"SELECT recurrence_series_id, recurrence_index, status,
                  COALESCE(end_date, date) AS date
           FROM appointments
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for status update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let recurrence_series_id: Option<Uuid> = appointment_ctx
        .try_get("recurrence_series_id")
        .unwrap_or_default();
    if prelocked_series_id.is_some() && prelocked_series_id != recurrence_series_id {
        return err(
            StatusCode::CONFLICT,
            "Appointment series changed while it was being updated; reload and retry",
        );
    }
    let current_recurrence_index: i32 = appointment_ctx.try_get("recurrence_index").unwrap_or(0);
    let current_status: String = appointment_ctx.try_get("status").unwrap_or_default();
    let current_date: chrono::NaiveDate = match appointment_ctx.try_get("date") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let recurrence_scope = match parse_appointment_recurrence_scope(
        body.recurrence_scope.as_deref(),
        recurrence_series_id,
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut effective_series_id = recurrence_series_id;
    let split_performed = if recurrence_scope == AppointmentRecurrenceScope::Following {
        match recurrence_series_id {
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

    let target_rows = if recurrence_scope == AppointmentRecurrenceScope::Single {
        vec![(apt_id, current_status, current_date)]
    } else {
        let series_id = match effective_series_id {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Appointment is not recurring",
                );
            }
        };
        let rows = match sqlx::query(
            r#"SELECT id, status, COALESCE(end_date, date) AS date
               FROM appointments
               WHERE recurrence_series_id = $1
                 AND status NOT IN ('completed', 'cancelled')
               ORDER BY appointments.date, recurrence_index, created_at
               FOR UPDATE"#,
        )
        .bind(series_id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, series_id = %series_id, "load recurring appointment status targets");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if rows.is_empty() {
            return err(
                StatusCode::CONFLICT,
                "No active appointments remain in this series",
            );
        }
        let mut targets = Vec::with_capacity(rows.len());
        for row in rows {
            let target_id: Uuid = match row.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let status: String = row.try_get("status").unwrap_or_default();
            let date: chrono::NaiveDate = match row.try_get("date") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            targets.push((target_id, status, date));
        }
        targets
    };
    for (target_id, current_status, _) in &target_rows {
        if !is_allowed_appointment_status_transition(current_status, &body.status) {
            return err_with_details(
                StatusCode::CONFLICT,
                "Appointment status cannot move backwards or reopen a terminal appointment",
                serde_json::json!({
                    "appointment_id": target_id,
                    "current_status": current_status,
                    "requested_status": body.status,
                }),
            );
        }
    }
    let target_ids: Vec<Uuid> = target_rows.iter().map(|(id, _, _)| *id).collect();

    let mut billing_reversal_reason = None;
    if body.status == "cancelled" {
        if body.reverse_billing.unwrap_or(false) {
            let reason = body
                .billing_reversal_reason
                .as_deref()
                .map(str::trim)
                .unwrap_or_default();
            if !deps.is_valid_reversal_reason(reason) {
                return err_with_details(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "A billing reversal reason of 3 to 1000 characters is required",
                    serde_json::json!({ "code": "appointment_billing_reversal_reason" }),
                );
            }
            billing_reversal_reason = Some(reason.to_string());
        } else if let Err(resp) =
            ensure_no_billed_reports_before_cancel_in_tx(&mut tx, &target_ids, &deps).await
        {
            return resp;
        }
    }

    let requires_completion_gate = body.status == "completed"
        && target_rows
            .iter()
            .any(|(_, current_status, _)| current_status != "completed");
    if requires_completion_gate {
        let today = berlin_today();
        if let Some((target_id, _, target_date)) =
            target_rows.iter().find(|(_, current_status, date)| {
                current_status != "completed" && completion_precedes_appointment_date(*date, today)
            })
        {
            return err_with_details(
                StatusCode::UNPROCESSABLE_ENTITY,
                if target_rows.len() == 1 {
                    "Appointment cannot be completed before its date"
                } else {
                    "At least one targeted appointment is dated after today and cannot be completed before its date"
                },
                serde_json::json!({
                    "code": APPOINTMENT_COMPLETION_BEFORE_DATE_CODE,
                    "appointment_id": target_id,
                    "appointment_date": target_date,
                    "today": today,
                }),
            );
        }

        let open_items = match sqlx::query_as::<_, (Uuid, String)>(
            r#"SELECT appointment_id, item_text
               FROM appointment_checklists
               WHERE appointment_id = ANY($1)
                 AND NOT is_completed
               ORDER BY appointment_id, sort_order, created_at, id
               LIMIT 20"#,
        )
        .bind(&target_ids)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "check open appointment checklist items");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };

        if !open_items.is_empty() {
            let items = open_items
                .iter()
                .map(|(appointment_id, item_text)| {
                    serde_json::json!({
                        "appointment_id": appointment_id,
                        "item_text": item_text,
                    })
                })
                .collect::<Vec<_>>();
            return err_with_details(
                StatusCode::UNPROCESSABLE_ENTITY,
                "At least one targeted appointment has open checklist items and cannot be completed",
                serde_json::json!({
                    "code": APPOINTMENT_COMPLETION_OPEN_CHECKLIST_CODE,
                    "open_checklist_items": items,
                }),
            );
        }
    }

    let changed_target_ids: Vec<Uuid> = target_rows
        .iter()
        .filter(|(_, previous_status, _)| previous_status != &body.status)
        .map(|(id, _, _)| *id)
        .collect();

    if changed_target_ids.is_empty() {
        let _ = tx.rollback().await;
        return Json(serde_json::json!({
            "ok": true,
            "status": body.status,
            "recurrence_scope": match recurrence_scope {
                AppointmentRecurrenceScope::Single => "single",
                AppointmentRecurrenceScope::Following => "following",
                AppointmentRecurrenceScope::Series => "series",
            },
            "split_performed": false,
            "affected_count": 0,
            "billing_reversals": Vec::<serde_json::Value>::new(),
            "auto_preparation_documents": {
                "templates_matched": 0,
                "documents_created": 0,
                "documents_reused": 0,
                "portal_shares_created": 0,
                "orders_marked_sent": 0,
                "error_count": 0,
            },
        }))
        .into_response();
    }

    let rows_affected = match sqlx::query(
        "UPDATE appointments SET status = $2, updated_at = now() WHERE id = ANY($1)",
    )
    .bind(&changed_target_ids)
    .bind(&body.status)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return resp;
            }
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if rows_affected == 0 {
        return err(StatusCode::NOT_FOUND, "Not found");
    }
    let mut notifications = Vec::new();
    if body.status == "cancelled" {
        match reject_pending_reports_for_cancelled_appointments_in_tx(
            &mut tx,
            &changed_target_ids,
            auth.user_id,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
        match notify_interpreters_of_cancellation_in_tx(&mut tx, &changed_target_ids, auth.user_id)
            .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
    }
    let patient_notice = match body.status.as_str() {
        "confirmed" => Some(PatientAppointmentNotice::Confirmed),
        "cancelled" => Some(PatientAppointmentNotice::Cancelled),
        _ => None,
    };
    if let Some(patient_notice) = patient_notice {
        let patient_changes: Vec<PatientAppointmentChange> = changed_target_ids
            .iter()
            .map(|target_id| PatientAppointmentChange::new(*target_id))
            .collect();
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
                tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status: notify patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let mut closed_artifacts = ClosedAppointmentArtifacts::default();
    let mut closed_video_calls = None;
    if body.status == "cancelled" {
        match close_terminal_appointment_artifacts_in_tx(&mut tx, &changed_target_ids, auth.user_id)
            .await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
        match close_auto_concierge_artifacts_in_tx(&mut tx, &changed_target_ids, auth.user_id).await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
        if let Err(resp) =
            end_interpreter_links_of_cancelled_in_tx(&mut tx, &changed_target_ids, auth.user_id)
                .await
        {
            return resp;
        }
        if let Err(resp) = cancel_planned_medical_lines_for_cancelled_appointments_in_tx(
            &mut tx,
            &changed_target_ids,
            auth.user_id,
            &deps,
        )
        .await
        {
            return resp;
        }
        match deps
            .close_appointment_video_calls_in_tx(&mut tx, &changed_target_ids, Some(auth.user_id))
            .await
        {
            Ok(closed) => closed_video_calls = Some(closed),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status: close open video calls");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    let mut billing_reversals = Vec::new();
    if let Some(reason) = billing_reversal_reason.as_deref() {
        match reverse_billed_reports_in_tx(&mut tx, &changed_target_ids, &auth, reason, &deps).await
        {
            Ok(value) => billing_reversals = value,
            Err(resp) => return resp,
        }
        let mut synced_orders = std::collections::BTreeSet::new();
        for reversal in &billing_reversals {
            let reversal_order_id = deps.reversal_order_id(reversal);
            if synced_orders.insert(reversal_order_id)
                && let Err(error) = deps
                    .sync_order_total_estimated(&mut tx, reversal_order_id)
                    .await
            {
                tracing::error!(error = %error, order_id = %reversal_order_id, "sync order total after report billing reversal");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status: commit");
        for reversal in &mut billing_reversals {
            deps.discard_reversal_documents(reversal).await;
        }
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    for reversal in &billing_reversals {
        deps.publish_reversal(&state, auth.user_id, reversal).await;
    }
    if let Some(closed) = closed_video_calls {
        deps.publish_closed_video_calls(&state, closed).await;
    }
    closed_artifacts
        .publish(&state, auth.user_id, "appointment_cancelled")
        .await;
    publish_appointment_notifications(&state, &notifications).await;

    if body.status == "completed" {
        for appointment_id in &changed_target_ids {
            if let Err(error) = sync_completed_medical_appointment_to_billing(
                &state,
                auth.user_id,
                *appointment_id,
                &deps,
            )
            .await
            {
                tracing::error!(
                    error = %error,
                    appointment_id = %appointment_id,
                    "sync completed medical appointment to billing"
                );
            }
            let _ = gmed_mod_concierge::concierge_services::mark_services_ready_for_billing(
                &state,
                auth.user_id,
                *appointment_id,
            )
            .await;
            let _ = bootstrap_billing_handoff(&state, auth.user_id, *appointment_id).await;
        }
    }

    let mut auto_preparation_templates_matched = 0usize;
    let mut auto_preparation_documents_created = 0usize;
    let mut auto_preparation_documents_reused = 0usize;
    let mut auto_preparation_portal_shares_created = 0usize;
    let mut auto_preparation_marked_sent_count = 0usize;
    let mut auto_preparation_error_count = 0usize;
    if body.status == "confirmed" {
        for appointment_id in &changed_target_ids {
            match deps
                .auto_send_provider_preparation_documents(&state, auth.user_id, *appointment_id)
                .await
            {
                Ok(result) => {
                    auto_preparation_templates_matched += result.template_count;
                    auto_preparation_documents_created += result.generated_document_count;
                    auto_preparation_documents_reused += result.reused_document_count;
                    auto_preparation_portal_shares_created += result.portal_release_count;
                    if result.marked_sent {
                        auto_preparation_marked_sent_count += 1;
                    }
                }
                Err(error_response) => {
                    auto_preparation_error_count += 1;
                    tracing::error!(
                        appointment_id = %appointment_id,
                        body = ?body.status,
                        status = ?error_response.status(),
                        "auto-send preparation documents after appointment confirmation failed"
                    );
                }
            }
        }
    }

    let recurrence_scope_key = match recurrence_scope {
        AppointmentRecurrenceScope::Single => "single",
        AppointmentRecurrenceScope::Following => "following",
        AppointmentRecurrenceScope::Series => "series",
    };
    for (target_id, previous_status, _) in &target_rows {
        if previous_status == &body.status {
            continue;
        }
        state.audit_sender.try_send(audit::domain_event(
            "update_appointment_status",
            Some(auth.user_id),
            "appointment",
            Some(*target_id),
            serde_json::json!({
                "from": previous_status,
                "to": body.status,
                "recurrence_scope": recurrence_scope_key,
            }),
        ));
    }
    if recurrence_scope != AppointmentRecurrenceScope::Single {
        state.audit_sender.try_send(audit::domain_event(
            "update_appointment_series_status",
            Some(auth.user_id),
            "appointment",
            Some(apt_id),
            serde_json::json!({
                "status": body.status,
                "recurrence_scope": match recurrence_scope {
                    AppointmentRecurrenceScope::Single => "single",
                    AppointmentRecurrenceScope::Following => "following",
                    AppointmentRecurrenceScope::Series => "series",
                },
                "split_performed": split_performed,
                "previous_series_id": recurrence_series_id,
                "effective_series_id": effective_series_id,
                "starting_recurrence_index": if recurrence_scope == AppointmentRecurrenceScope::Following { Some(current_recurrence_index) } else { None::<i32> },
                "affected_count": rows_affected,
            }),
        ));
    }

    for appointment_id in &changed_target_ids {
        gmed_server_core::realtime::publish_appointment_event(
            &state,
            Some(auth.user_id),
            "appointment.status_changed",
            *appointment_id,
            serde_json::json!({
                "status": body.status,
                "recurrence_scope": match recurrence_scope {
                    AppointmentRecurrenceScope::Single => "single",
                    AppointmentRecurrenceScope::Following => "following",
                    AppointmentRecurrenceScope::Series => "series",
                },
                "affected_count": rows_affected,
            }),
        )
        .await;
    }

    Json(serde_json::json!({
        "ok": true,
        "status": body.status,
        "recurrence_scope": match recurrence_scope {
            AppointmentRecurrenceScope::Single => "single",
            AppointmentRecurrenceScope::Following => "following",
            AppointmentRecurrenceScope::Series => "series",
        },
        "split_performed": split_performed,
        "affected_count": rows_affected,
        "billing_reversals": billing_reversals
            .iter()
            .map(|reversal| deps.reversal_to_json(reversal))
            .collect::<Vec<_>>(),
        "auto_preparation_documents": {
            "templates_matched": auto_preparation_templates_matched,
            "documents_created": auto_preparation_documents_created,
            "documents_reused": auto_preparation_documents_reused,
            "portal_shares_created": auto_preparation_portal_shares_created,
            "orders_marked_sent": auto_preparation_marked_sent_count,
            "error_count": auto_preparation_error_count,
        },
    }))
    .into_response()
}
