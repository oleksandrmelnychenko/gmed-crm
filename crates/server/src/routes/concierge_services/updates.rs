use super::*;

pub(super) async fn update_concierge_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<UpdateConciergeServiceRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::Concierge,
        Role::Billing,
    ]) {
        return e;
    }

    let existing = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };

    let patient_id: Uuid = match existing.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let existing_assignee = existing
        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
        .unwrap_or_default();
    match can_access_service(&state, &auth, patient_id, existing_assignee).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    if let Err(resp) = validate_update_fields_for_role(&auth, &body) {
        return resp;
    }

    if let Some(ref value) = body.service_kind
        && !is_valid_service_kind(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid service_kind");
    }
    if let Some(ref value) = body.status
        && !is_valid_service_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    let current_status = existing
        .try_get::<String, _>("status")
        .unwrap_or_else(|_| "planned".to_string());
    if matches!(body.status.as_deref(), Some("booked" | "confirmed"))
        && body.status.as_deref() != Some(current_status.as_str())
    {
        return err(
            StatusCode::CONFLICT,
            "Use the provider booking endpoint for booked or confirmed status",
        );
    }
    let requested_status = body.status.clone().filter(|value| *value != current_status);
    let task_state = service_tasks::ServiceTaskState::from_row(&existing);
    let standalone = task_state.linked_task_id.is_none()
        && !existing
            .try_get::<bool, _>("task_eligible")
            .unwrap_or(false);
    if let Some(next_status) = requested_status.as_deref() {
        if next_status == "completed"
            && let Some(starts_at) = completion_blocking_start(&existing)
        {
            return service_tasks::completion_before_start_response(starts_at);
        }
        if standalone {
            if !is_allowed_service_status_transition(
                &current_status,
                next_status,
                matches!(auth.role, Role::Ceo | Role::PatientManager),
            ) {
                return err(
                    StatusCode::CONFLICT,
                    "Concierge service status transition is not allowed",
                );
            }
            if next_status == "cancelled"
                && service_tasks::is_financially_locked(&task_state.billing_status)
            {
                return service_tasks::ServiceStatusRefusal::Billed.response();
            }
        } else if let Err(refusal) =
            service_tasks::plan_service_status_change(&auth, &task_state.facts(), next_status)
        {
            return refusal.response();
        }
    }
    let expected_updated_at = match body.expected_updated_at.as_deref() {
        Some(value) => match chrono::DateTime::parse_from_rfc3339(value) {
            Ok(value) => Some(value.with_timezone(&chrono::Utc)),
            Err(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "expected_updated_at must be an RFC3339 timestamp",
                );
            }
        },
        None => None,
    };
    if let Some(ref value) = body.billing_status
        && !is_valid_billing_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid billing_status");
    }
    if let Some(ref value) = body.title
        && (value.trim().is_empty() || value.len() > 255)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service title is required (max 255)",
        );
    }
    let redaction = service_redaction_for_role(&existing, auth.role);
    let unchanged = NullablePatchValue::Missing;

    let current_provider_id = existing
        .try_get::<Option<Uuid>, _>("provider_id")
        .unwrap_or_default();
    let existing_provider_service = existing
        .try_get::<Option<Uuid>, _>("provider_service_id")
        .unwrap_or_default();
    let existing_taxonomy_node_id = existing
        .try_get::<Option<Uuid>, _>("taxonomy_node_id")
        .unwrap_or_default();

    let provider_id_patch =
        visible_patch(&body.provider_id, redaction.medical_provider, &unchanged);
    let provider_service_id_patch = visible_patch(
        &body.provider_service_id,
        redaction.medical_provider,
        &unchanged,
    );
    let requested_provider_id =
        match parse_optional_uuid_patch(provider_id_patch, current_provider_id, "provider_id") {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
    let mut resolved_provider_service_id = match parse_optional_uuid_patch(
        provider_service_id_patch,
        existing_provider_service,
        "provider_service_id",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let provider_changed = requested_provider_id != current_provider_id;
    if provider_changed && !provider_service_id_patch.is_present() {
        resolved_provider_service_id = None;
    }
    let provider_service_changed = resolved_provider_service_id != existing_provider_service;
    let provider_service_pricing = match resolved_provider_service_id {
        Some(provider_service_id) if provider_service_changed || provider_changed => {
            match load_provider_service_pricing(&state, provider_service_id).await {
                Ok(Some(value)) => Some(value),
                Ok(None) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "provider_service_id must reference an active non-medical provider service",
                    );
                }
                Err(resp) => return resp,
            }
        }
        _ => None,
    };
    let resolved_provider_id = match (
        requested_provider_id,
        provider_service_pricing
            .as_ref()
            .map(|service| service.provider_id),
    ) {
        (Some(provider_id), Some(service_provider_id)) if provider_id != service_provider_id => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_service_id must belong to provider_id",
            );
        }
        (None, Some(_)) if matches!(provider_id_patch, NullablePatchValue::Null) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_service_id must belong to provider_id",
            );
        }
        (Some(provider_id), _) => Some(provider_id),
        (None, Some(service_provider_id)) => Some(service_provider_id),
        (None, None) => None,
    };

    if let Some(provider_id) = resolved_provider_id
        && resolved_provider_id != current_provider_id
    {
        if let Err(resp) = validate_non_medical_provider(&state, provider_id).await {
            return resp;
        }
        if let Err(resp) = ensure_provider_accepts_new_work(&state, provider_id).await {
            return resp;
        }
    }
    let resolved_taxonomy_node_id = match parse_optional_uuid_patch(
        &body.taxonomy_node_id,
        existing_taxonomy_node_id,
        "taxonomy_node_id",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Some(taxonomy_node_id) = resolved_taxonomy_node_id
        && resolved_taxonomy_node_id != existing_taxonomy_node_id
        && let Err(resp) = validate_non_medical_taxonomy_node(&state, taxonomy_node_id).await
    {
        return resp;
    }
    let resolved_assigned_concierge_id = match parse_optional_uuid_patch(
        &body.assigned_concierge_id,
        existing_assignee,
        "assigned_concierge_id",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Some(assignee_id) = resolved_assigned_concierge_id
        && resolved_assigned_concierge_id != existing_assignee
    {
        match load_active_concierge_role(&state, assignee_id).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "assigned_concierge_id must reference an active concierge",
                );
            }
            Err(resp) => return resp,
        }
    }
    let booking_reference = match parse_optional_text_patch(
        visible_patch(
            &body.booking_reference,
            redaction.medical_provider,
            &unchanged,
        ),
        existing
            .try_get::<Option<String>, _>("booking_reference")
            .unwrap_or_default(),
        "booking_reference",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let vendor_name = match parse_optional_text_patch(
        visible_patch(&body.vendor_name, redaction.medical_provider, &unchanged),
        existing
            .try_get::<Option<String>, _>("vendor_name")
            .unwrap_or_default(),
        "vendor_name",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let vendor_contact = match parse_optional_text_patch(
        visible_patch(&body.vendor_contact, redaction.medical_provider, &unchanged),
        existing
            .try_get::<Option<String>, _>("vendor_contact")
            .unwrap_or_default(),
        "vendor_contact",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let service_address = match parse_optional_text_patch(
        visible_patch(
            &body.service_address,
            redaction.medical_provider,
            &unchanged,
        ),
        existing
            .try_get::<Option<String>, _>("service_address")
            .unwrap_or_default(),
        "service_address",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if service_address
        .as_ref()
        .is_some_and(|value| value.chars().count() > 500)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "service_address must not exceed 500 characters",
        );
    }
    let starts_at = match parse_optional_datetime_patch(
        &body.starts_at,
        existing
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
            .unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let ends_at = match parse_optional_datetime_patch(
        &body.ends_at,
        existing
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at")
            .unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let service_notes = match parse_optional_text_patch(
        visible_patch(&body.service_notes, redaction.hides_notes(), &unchanged),
        existing
            .try_get::<Option<String>, _>("service_notes")
            .unwrap_or_default(),
        "service_notes",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let existing_patient_visible_note = existing
        .try_get::<Option<String>, _>("patient_visible_note")
        .unwrap_or_default();
    let patient_visible_note = match parse_optional_text_patch(
        visible_patch(
            &body.patient_visible_note,
            redaction.hides_notes(),
            &unchanged,
        ),
        existing_patient_visible_note.clone(),
        "patient_visible_note",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let patient_visible_note_changed = patient_visible_note != existing_patient_visible_note;
    let details_update = match body.details.as_ref() {
        Some(value) if !redaction.hides_notes() => {
            let service_kind_after = body.service_kind.clone().unwrap_or_else(|| {
                existing
                    .try_get::<String, _>("service_kind")
                    .unwrap_or_default()
            });
            let taxonomy_code_after = if resolved_taxonomy_node_id != existing_taxonomy_node_id {
                load_taxonomy_code(&state, resolved_taxonomy_node_id).await
            } else {
                existing
                    .try_get::<Option<String>, _>("taxonomy_node_code")
                    .unwrap_or_default()
            };
            let details_kind =
                details::details_kind(&service_kind_after, taxonomy_code_after.as_deref());
            match checked_details(details_kind, value) {
                Ok(value) => Some(value),
                Err(resp) => return resp,
            }
        }
        _ => None,
    };
    let details_changed = details_update.as_ref().is_some_and(|next| {
        existing
            .try_get::<Option<serde_json::Value>, _>("details")
            .unwrap_or_default()
            .as_ref()
            != Some(next)
    });
    let billing_notes = match parse_optional_text_patch(
        &body.billing_notes,
        existing
            .try_get::<Option<String>, _>("billing_notes")
            .unwrap_or_default(),
        "billing_notes",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let stored_text = |column: &str| {
        existing
            .try_get::<Option<String>, _>(column)
            .unwrap_or_default()
    };
    let stored_booking_reference = stored_text("booking_reference");
    let stored_vendor_name = stored_text("vendor_name");
    let stored_vendor_contact = stored_text("vendor_contact");
    let stored_service_notes = stored_text("service_notes");
    let stored_billing_notes = stored_text("billing_notes");
    if let Some(resp) = overlong_service_text(&[
        (
            "booking_reference",
            booking_reference.as_deref(),
            stored_booking_reference.as_deref(),
            BOOKING_REFERENCE_MAX_CHARS,
        ),
        (
            "vendor_name",
            vendor_name.as_deref(),
            stored_vendor_name.as_deref(),
            VENDOR_TEXT_MAX_CHARS,
        ),
        (
            "vendor_contact",
            vendor_contact.as_deref(),
            stored_vendor_contact.as_deref(),
            VENDOR_TEXT_MAX_CHARS,
        ),
        (
            "service_notes",
            service_notes.as_deref(),
            stored_service_notes.as_deref(),
            SERVICE_NOTE_MAX_CHARS,
        ),
        (
            "patient_visible_note",
            patient_visible_note.as_deref(),
            existing_patient_visible_note.as_deref(),
            NOTE_FOR_PATIENT_MAX_CHARS,
        ),
        (
            "billing_notes",
            billing_notes.as_deref(),
            stored_billing_notes.as_deref(),
            BILLING_NOTE_MAX_CHARS,
        ),
    ]) {
        return resp;
    }

    if let (Some(starts_at), Some(ends_at)) = (starts_at, ends_at)
        && ends_at <= starts_at
    {
        return crate::routes::contracts::coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_period_inverted",
            "ends_at must be later than starts_at",
        );
    }

    if let Some(ref currency) = body.currency
        && currency.trim().len() != 3
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "currency must be 3 letters",
        );
    }

    let quantity = match body.quantity {
        Some(value) => match normalize_positive_number(Some(value), 1.0, "quantity") {
            Ok(value) => Some(value),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        },
        None => None,
    };
    let existing_quantity = existing
        .try_get::<rust_decimal::Decimal, _>("quantity")
        .ok()
        .and_then(|value| value.to_string().parse::<f64>().ok())
        .unwrap_or(1.0);
    let existing_unit_price = existing
        .try_get::<Option<rust_decimal::Decimal>, _>("unit_price")
        .ok()
        .flatten()
        .and_then(|value| value.to_string().parse::<f64>().ok());
    let existing_cost_estimate = existing
        .try_get::<Option<rust_decimal::Decimal>, _>("cost_estimate")
        .ok()
        .flatten()
        .and_then(|value| value.to_string().parse::<f64>().ok());
    let existing_actual_cost = existing
        .try_get::<Option<rust_decimal::Decimal>, _>("actual_cost")
        .ok()
        .flatten()
        .and_then(|value| value.to_string().parse::<f64>().ok());
    let requested_unit_price = match parse_optional_non_negative_patch(
        &body.unit_price,
        existing_unit_price,
        "unit_price",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let resolved_unit_price = if provider_service_changed {
        match provider_service_pricing.as_ref() {
            Some(service) => service.unit_price.or_else(|| {
                if body.unit_price.is_present() {
                    requested_unit_price
                } else {
                    None
                }
            }),
            None => {
                if body.unit_price.is_present() {
                    requested_unit_price
                } else {
                    None
                }
            }
        }
    } else {
        requested_unit_price
    };
    let requested_cost_estimate = match parse_optional_non_negative_patch(
        &body.cost_estimate,
        existing_cost_estimate,
        "cost_estimate",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let actual_cost = match parse_optional_non_negative_patch(
        &body.actual_cost,
        existing_actual_cost,
        "actual_cost",
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let money_changed = |next: Option<f64>, current: Option<f64>| match (next, current) {
        (Some(next), Some(current)) => (next - current).abs() >= 0.005,
        (None, None) => false,
        _ => true,
    };
    let quantity_changed = quantity.is_some_and(|value| (value - existing_quantity).abs() >= 0.005);
    let unit_price_changed = money_changed(resolved_unit_price, existing_unit_price);
    let cost_estimate_explicitly_changed = body.cost_estimate.is_present()
        && money_changed(requested_cost_estimate, existing_cost_estimate);
    let cost_estimate = match resolved_unit_price {
        Some(value)
            if (provider_service_changed || quantity_changed || unit_price_changed)
                && !cost_estimate_explicitly_changed
                && !matches!(body.cost_estimate, NullablePatchValue::Null) =>
        {
            Some(round_money(quantity.unwrap_or(existing_quantity) * value))
        }
        _ => requested_cost_estimate,
    };
    let currency = body.currency.or_else(|| {
        if provider_service_changed {
            provider_service_pricing
                .as_ref()
                .map(|service| service.currency.clone())
        } else {
            None
        }
    });

    let existing_billing = existing
        .try_get::<String, _>("billing_status")
        .unwrap_or_else(|_| "draft".to_string());
    if service_tasks::is_financially_locked(&existing_billing) {
        let existing_currency = existing
            .try_get::<String, _>("currency")
            .unwrap_or_default();
        if money_changed(cost_estimate, existing_cost_estimate)
            || money_changed(actual_cost, existing_actual_cost)
            || quantity_changed
            || unit_price_changed
            || currency
                .as_ref()
                .is_some_and(|value| !value.trim().eq_ignore_ascii_case(&existing_currency))
            || provider_service_changed
        {
            return conflict_with_code(
                service_tasks::AMOUNTS_LOCKED_CODE,
                service_tasks::AMOUNTS_LOCKED_MESSAGE,
            );
        }
    }

    let status_after = requested_status
        .clone()
        .unwrap_or_else(|| current_status.clone());
    let billing_after_status = match requested_status.as_deref() {
        Some(target) => {
            service_tasks::billing_after_service_status(&current_status, target, &existing_billing)
        }
        None => existing_billing.clone(),
    };
    let billing_status_update = body
        .billing_status
        .clone()
        .filter(|value| *value != existing_billing && *value != billing_after_status);
    if let Some(next) = billing_status_update.as_deref()
        && !service_tasks::manual_billing_move_allowed(&billing_after_status, next, &status_after)
    {
        return conflict_with_code(
            "concierge_service_billing_transition",
            &service_tasks::manual_billing_refusal_message(&billing_after_status, next),
        );
    }
    let billed_at = match billing_status_update.as_deref() {
        Some("billed") | Some("settled") => Some(chrono::Utc::now()),
        _ => None,
    };
    let cost_estimate_changed = money_changed(cost_estimate, existing_cost_estimate);
    let actual_cost_changed = money_changed(actual_cost, existing_actual_cost);
    let audit_status = requested_status.clone();
    let audit_billing_status = billing_status_update.clone();
    let audit_assigned_concierge_id = resolved_assigned_concierge_id;
    let assignee_changed = resolved_assigned_concierge_id != existing_assignee;

    let require_service_task = (requested_status.is_some()
        || (assignee_changed && resolved_assigned_concierge_id.is_some()))
        && !standalone;
    let (task_id, newly_created_task) = if require_service_task {
        match ensure_task_for_service_inner(&state, service_id).await {
            Ok((value, created)) => (Some(value), created),
            Err(response) => return response,
        }
    } else if assignee_changed || billing_status_update.is_some() {
        (task_state.linked_task_id, false)
    } else {
        (None, false)
    };

    let failed = |error: sqlx::Error| {
        if let Some(response) = service_tasks::service_state_error_response(&error) {
            return response;
        }
        tracing::error!(error = %error, service_id = %service_id, "update concierge service");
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
            r#"SELECT task.status, task.assigned_to, task.assigned_by, task.title,
                      task.archived_at IS NOT NULL AS archived, author.role AS author_role
               FROM tasks task
               JOIN users author ON author.id = task.assigned_by
               WHERE task.id = $1 AND task.deleted_at IS NULL
               FOR UPDATE OF task"#,
        )
        .bind(task_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(row)) => Some((task_id, row)),
            Ok(None) if require_service_task => {
                return err(StatusCode::NOT_FOUND, "Service task not found");
            }
            Ok(None) => None,
            Err(error) => return failed(error),
        },
        None => None,
    };
    let locked = match sqlx::query_as::<_, (String, String, chrono::DateTime<chrono::Utc>)>(
        "SELECT status, billing_status, updated_at FROM concierge_services WHERE id = $1 FOR UPDATE",
    )
    .bind(service_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(error) => return failed(error),
    };
    if expected_updated_at.is_some_and(|expected| expected != locked.2)
        || locked.0 != current_status
        || locked.1 != existing_billing
    {
        return err(
            StatusCode::CONFLICT,
            "Concierge service changed; refresh before saving",
        );
    }
    if service_tasks::posted_receipt_locks(auth.role)
        && (requested_status.as_deref() == Some("cancelled")
            || cost_estimate_changed
            || actual_cost_changed)
    {
        match service_tasks::has_posted_receipt(
            &mut tx,
            Some(service_id),
            task_state.linked_task_id,
        )
        .await
        {
            Ok(true) => return service_tasks::receipt_posted_response(),
            Ok(false) => {}
            Err(error) => return failed(error),
        }
    }

    let mut checklist_changes = Vec::new();
    let mut task_change: Option<(Uuid, Uuid, String, String)> = None;
    let mut author_notification: Option<(Uuid, Uuid, Uuid)> = None;
    let mut reassigned_task_event: Option<(Uuid, Uuid, Uuid)> = None;
    let mut reassignment_notification: Option<(Uuid, Uuid, Uuid)> = None;
    if let (Some((task_id, task)), Some(target)) = (task_row.as_ref(), requested_status.as_deref())
    {
        let task_status = task.try_get::<String, _>("status").unwrap_or_default();
        let assigned_to = task.try_get::<Uuid, _>("assigned_to").unwrap_or_default();
        let assigned_by = task.try_get::<Uuid, _>("assigned_by").unwrap_or_default();
        let author_role = task.try_get::<String, _>("author_role").unwrap_or_default();
        let facts = service_tasks::ServiceTaskFacts {
            service_status: &locked.0,
            billing_status: &locked.1,
            task_status: &task_status,
            task_archived: task.try_get::<bool, _>("archived").unwrap_or(false),
            task_assignee: assigned_to,
            task_author: assigned_by,
            task_author_role: &author_role,
        };
        let steps = match service_tasks::plan_service_status_change(&auth, &facts, target) {
            Ok(value) => value,
            Err(refusal) => return refusal.response(),
        };
        let mut from = task_status.clone();
        for step in &steps {
            match service_tasks::move_service_task_in_tx(
                &mut tx,
                *task_id,
                assigned_to,
                &from,
                step,
                auth.user_id,
                "service_status_changed",
                Some(service_id),
            )
            .await
            {
                Ok(changes) => checklist_changes.extend(changes),
                Err(error) => return failed(error),
            }
            from = (*step).to_string();
        }
        if target == "in_service" {
            if let Err(error) = sqlx::query(
                "UPDATE concierge_services SET status = 'in_service' WHERE id = $1 AND status <> 'in_service'",
            )
            .bind(service_id)
            .execute(&mut *tx)
            .await
            {
                return failed(error);
            }
            if let Err(error) =
                sqlx::query("UPDATE tasks SET service_status = 'in_service' WHERE id = $1")
                    .bind(task_id)
                    .execute(&mut *tx)
                    .await
            {
                return failed(error);
            }
        }
        if !steps.is_empty() {
            task_change = Some((*task_id, assigned_to, task_status.clone(), from.clone()));
            if auth.user_id != assigned_by {
                let title = task.try_get::<String, _>("title").unwrap_or_default();
                match sqlx::query_scalar::<_, Uuid>(
                    r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                       VALUES ($1, 'operational_task_updated', 'Task status changed', $2, 'concierge_task', $3)
                       RETURNING id"#,
                )
                .bind(assigned_by)
                .bind(&title)
                .bind(task_id)
                .fetch_one(&mut *tx)
                .await
                {
                    Ok(notification_id) => {
                        author_notification = Some((notification_id, assigned_by, *task_id));
                    }
                    Err(error) => return failed(error),
                }
            }
        }
    } else if let Some(target) = requested_status.as_deref()
        && let Err(error) = sqlx::query(
            r#"UPDATE concierge_services
               SET status = $2,
                   billing_status = CASE
                       WHEN $2 = 'completed' AND billing_status = 'draft' THEN 'ready'
                       WHEN $2 = 'cancelled' AND billing_status IN ('draft', 'ready') THEN 'waived'
                       WHEN status = 'completed' AND billing_status = 'ready' THEN 'draft'
                       WHEN status = 'cancelled' AND billing_status = 'waived' THEN 'draft'
                       ELSE billing_status
                   END,
                   completed_at = CASE WHEN $2 = 'completed' THEN COALESCE(completed_at, now()) ELSE NULL END
               WHERE id = $1"#,
        )
        .bind(service_id)
        .bind(target)
        .execute(&mut *tx)
        .await
    {
        return failed(error);
    }

    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_services
           SET provider_id = $2,
               assigned_concierge_id = $3,
               service_kind = COALESCE($4, service_kind),
               title = COALESCE($5, title),
               billing_status = COALESCE($6, billing_status),
               booking_reference = $7,
               vendor_name = $8,
               vendor_contact = $9,
               service_address = $10,
               starts_at = $11,
               ends_at = $12,
               cost_estimate = $13,
               actual_cost = $14,
               currency = COALESCE($15, currency),
               service_notes = $16,
               billing_notes = $17,
               billed_at = CASE
                   WHEN $18::timestamptz IS NOT NULL THEN COALESCE(billed_at, $18)
                   ELSE billed_at
               END,
               taxonomy_node_id = $19,
               provider_service_id = $20,
               quantity = COALESCE($21, quantity),
               unit_price = $22,
               patient_visible_note = $23,
               details = COALESCE($24, details)
           WHERE id = $1"#,
    )
    .bind(service_id)
    .bind(resolved_provider_id)
    .bind(resolved_assigned_concierge_id)
    .bind(body.service_kind)
    .bind(body.title.map(|value| value.trim().to_string()))
    .bind(billing_status_update.as_deref())
    .bind(booking_reference)
    .bind(vendor_name)
    .bind(vendor_contact)
    .bind(service_address)
    .bind(starts_at)
    .bind(ends_at)
    .bind(cost_estimate)
    .bind(actual_cost)
    .bind(currency.map(|value| value.to_uppercase()))
    .bind(service_notes)
    .bind(billing_notes)
    .bind(billed_at)
    .bind(resolved_taxonomy_node_id)
    .bind(resolved_provider_service_id)
    .bind(quantity)
    .bind(resolved_unit_price)
    .bind(patient_visible_note)
    .bind(details_update)
    .execute(&mut *tx)
    .await
    {
        return failed(error);
    }

    if let Some((linked_task_id, task)) = task_row.as_ref() {
        if assignee_changed && let Some(next_assignee) = resolved_assigned_concierge_id {
            let prev_assignee = task.try_get::<Uuid, _>("assigned_to").unwrap_or_default();
            if prev_assignee != next_assignee {
                if let Err(error) = sqlx::query(
                    "UPDATE tasks SET assigned_to = $2, updated_at = now() WHERE id = $1 AND deleted_at IS NULL",
                )
                .bind(linked_task_id)
                .bind(next_assignee)
                .execute(&mut *tx)
                .await
                {
                    return failed(error);
                }
                if let Err(error) = sqlx::query(
                    r#"INSERT INTO concierge_operational_task_events (
                           task_id, event_type, actor_id, payload
                       ) VALUES ($1, 'reassigned', $2, $3)"#,
                )
                .bind(linked_task_id)
                .bind(auth.user_id)
                .bind(serde_json::json!({
                    "assigned_to": next_assignee,
                    "previous_assigned_to": prev_assignee,
                    "concierge_service_id": service_id,
                    "reason": "service_reassigned",
                }))
                .execute(&mut *tx)
                .await
                {
                    return failed(error);
                }
                reassigned_task_event = Some((*linked_task_id, next_assignee, prev_assignee));
                if let Some(change) = task_change.as_mut() {
                    change.1 = next_assignee;
                }
                if next_assignee != auth.user_id {
                    let task_title = task.try_get::<String, _>("title").unwrap_or_default();
                    match sqlx::query_scalar::<_, Uuid>(
                        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                           VALUES ($1, 'operational_task_assigned', 'New task', $2, 'concierge_task', $3)
                           RETURNING id"#,
                    )
                    .bind(next_assignee)
                    .bind(&task_title)
                    .bind(linked_task_id)
                    .fetch_one(&mut *tx)
                    .await
                    {
                        Ok(notification_id) => {
                            reassignment_notification =
                                Some((notification_id, next_assignee, *linked_task_id));
                        }
                        Err(error) => return failed(error),
                    }
                }
            } else if newly_created_task {
                reassigned_task_event = Some((*linked_task_id, next_assignee, prev_assignee));
                if next_assignee != auth.user_id {
                    let task_title = task.try_get::<String, _>("title").unwrap_or_default();
                    match sqlx::query_scalar::<_, Uuid>(
                        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                           VALUES ($1, 'operational_task_assigned', 'New task', $2, 'concierge_task', $3)
                           RETURNING id"#,
                    )
                    .bind(next_assignee)
                    .bind(&task_title)
                    .bind(linked_task_id)
                    .fetch_one(&mut *tx)
                    .await
                    {
                        Ok(notification_id) => {
                            reassignment_notification =
                                Some((notification_id, next_assignee, *linked_task_id));
                        }
                        Err(error) => return failed(error),
                    }
                }
            }
        }
        if let Some(next_billing) = billing_status_update.as_deref()
            && let Err(error) = sqlx::query(
                "UPDATE tasks SET billing_status = $2, updated_at = now() WHERE id = $1 AND deleted_at IS NULL",
            )
            .bind(linked_task_id)
            .bind(next_billing)
            .execute(&mut *tx)
            .await
        {
            return failed(error);
        }
    }

    let previous_starts_at = existing
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
        .unwrap_or_default();
    let previous_ends_at = existing
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at")
        .unwrap_or_default();
    if let (Some(linked_task_id), Some(next_starts_at)) = (task_state.linked_task_id, starts_at)
        && (previous_starts_at != starts_at || previous_ends_at != ends_at)
        && let Err(error) = sqlx::query(
            r#"UPDATE tasks
               SET starts_at = $2,
                   ends_at = CASE
                       WHEN $3::timestamptz IS NOT NULL THEN $3
                       WHEN starts_at IS NOT NULL AND ends_at IS NOT NULL
                           THEN $2 + (ends_at - starts_at)
                       ELSE ends_at
                   END,
                   updated_at = now()
               WHERE id = $1 AND task_kind = 'event'"#,
        )
        .bind(linked_task_id)
        .bind(next_starts_at)
        .bind(ends_at)
        .execute(&mut *tx)
        .await
    {
        return failed(error);
    }
    let cancelled_slot = if requested_status.as_deref() == Some("cancelled") {
        match crate::routes::appointments::cancel_slot_of_cancelled_service_in_tx(
            &mut tx,
            service_id,
            auth.user_id,
        )
        .await
        {
            Ok(value) => value,
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        return failed(error);
    }

    crate::routes::workflow_checklists::publish_checklist_item_changes(
        &state,
        auth.user_id,
        &checklist_changes,
    )
    .await;
    crate::routes::appointments::publish_cancelled_service_slot(
        &state,
        auth.user_id,
        cancelled_slot,
    )
    .await;
    let service = match load_service_row(&state, service_id).await {
        Ok(Some(service)) => service,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };
    let final_billing = service
        .try_get::<String, _>("billing_status")
        .unwrap_or_default();
    notify_patient_of_service_change(&state, &existing, &service, auth.user_id).await;
    state.audit_sender.try_send(audit::domain_event(
        "update_concierge_service",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "status": audit_status.clone(),
            "billing_status": audit_billing_status.clone().or_else(|| {
                (final_billing != existing_billing).then(|| final_billing.clone())
            }),
            "assigned_concierge_id": audit_assigned_concierge_id,
            "task_id": task_change.as_ref().map(|change| change.0),
            "patient_visible_note_changed": patient_visible_note_changed,
            "cost_estimate_changed": cost_estimate_changed,
            "details_changed": details_changed,
        }),
    ));
    if let Some((task_id, assigned_to, previous_status, next_status)) = task_change.as_ref() {
        state.audit_sender.try_send(audit::domain_event(
            "update_concierge_operational_item_status",
            Some(auth.user_id),
            "task",
            Some(*task_id),
            serde_json::json!({
                "assigned_to": assigned_to,
                "status": next_status,
                "previous_status": previous_status,
                "reason": "service_status_changed",
                "concierge_service_id": service_id,
            }),
        ));
        let mut payload = serde_json::json!({
            "assigned_to": assigned_to,
            "status": next_status,
            "previous_status": previous_status,
        });
        if let Some((_, _, previous_assigned_to)) = reassigned_task_event {
            payload["previous_assigned_to"] = serde_json::json!(previous_assigned_to);
        }
        crate::realtime::publish_concierge_operational_task_event(
            &state,
            Some(auth.user_id),
            "concierge_operational_item.updated",
            *task_id,
            *assigned_to,
            payload,
        )
        .await;
    } else if let Some((task_id, next_assignee, previous_assigned_to)) = reassigned_task_event {
        crate::realtime::publish_concierge_operational_task_event(
            &state,
            Some(auth.user_id),
            "concierge_operational_item.updated",
            task_id,
            next_assignee,
            serde_json::json!({
                "assigned_to": next_assignee,
                "previous_assigned_to": previous_assigned_to,
                "concierge_service_id": service_id,
            }),
        )
        .await;
    }
    if let Some((notification_id, user_id, task_id)) = reassignment_notification {
        crate::realtime::publish_notification_event(
            &state,
            user_id,
            "notification.created",
            Some(notification_id),
            serde_json::json!({ "entity_type": "concierge_task", "entity_id": task_id }),
        )
        .await;
    }
    if let Some((notification_id, user_id, task_id)) = author_notification {
        crate::realtime::publish_notification_event(
            &state,
            user_id,
            "notification.created",
            Some(notification_id),
            serde_json::json!({ "entity_type": "concierge_task", "entity_id": task_id }),
        )
        .await;
    }
    let realtime_event_type = if audit_status.as_deref() == Some("cancelled") {
        "concierge_service.cancelled"
    } else {
        "concierge_service.updated"
    };
    crate::realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        realtime_event_type,
        service_id,
        serde_json::json!({
            "status": audit_status,
            "billing_status": final_billing,
            "assigned_concierge_id": audit_assigned_concierge_id,
        }),
    )
    .await;
    if existing_billing == "draft" && final_billing == "ready" {
        crate::realtime::publish_concierge_service_event(
            &state,
            Some(auth.user_id),
            "concierge_service.billing_ready",
            service_id,
            serde_json::json!({
                "status": service.try_get::<String, _>("status").unwrap_or_default(),
                "billing_status": "ready",
            }),
        )
        .await;
    }
    Json(build_service_json_for_actor(&service, &auth)).into_response()
}
