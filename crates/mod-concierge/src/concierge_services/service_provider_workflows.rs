use super::*;

pub(super) async fn book_concierge_service_provider<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<BookConciergeServiceProviderRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_any_role(&[Role::Ceo, Role::Concierge]) {
        return response;
    }
    if !matches!(body.booking_state.as_str(), "requested" | "confirmed") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "booking_state must be requested or confirmed",
        );
    }
    if !is_valid_partner_channel(&body.channel) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid interaction channel",
        );
    }

    let starts_at = match parse_optional_datetime(Some(&body.starts_at)) {
        Ok(Some(value)) => value,
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "starts_at is required (RFC3339)",
            );
        }
    };
    let ends_at = match parse_optional_datetime(body.ends_at.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if ends_at.as_ref().is_some_and(|value| value <= &starts_at) {
        return crate::coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_period_inverted",
            "ends_at must be later than starts_at",
        );
    }

    let contact_person = normalize_optional_text(body.contact_person.as_deref());
    if contact_person
        .as_ref()
        .is_some_and(|value| value.chars().count() > 160)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "contact_person must not exceed 160 characters",
        );
    }
    let note = normalize_optional_text(body.note.as_deref());
    if note
        .as_ref()
        .is_some_and(|value| value.chars().count() > 2000)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "note must not exceed 2000 characters",
        );
    }
    let booking_reference = normalize_optional_text(body.booking_reference.as_deref());
    if booking_reference
        .as_ref()
        .is_some_and(|value| value.chars().count() > 160)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "booking_reference must not exceed 160 characters",
        );
    }
    if body.booking_state == "confirmed"
        && booking_reference.is_none()
        && contact_person.is_none()
        && note.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Confirmed booking requires a reference, contact person, or note",
        );
    }

    let service_for_access = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    if let Err(response) =
        ensure_operational_service_access(&state, &auth, &service_for_access, &deps).await
    {
        return response;
    }

    let task_id = match ensure_task_for_service(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "begin provider booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let service = match sqlx::query(
        r#"SELECT patient_id, assigned_concierge_id, provider_id, status, billing_status
           FROM concierge_services
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(service_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "lock concierge service for booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let patient_id = match service.try_get::<Uuid, _>("patient_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let assigned_concierge_id = service
        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
        .unwrap_or_default();
    match can_access_service(&state, &auth, patient_id, assigned_concierge_id, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let expected_outcome = if body.booking_state == "confirmed" {
        "booking_confirmed"
    } else {
        "booking_requested"
    };
    let existing_request = match sqlx::query(
        r#"SELECT id, provider_id, outcome
           FROM concierge_service_partner_interactions
           WHERE task_id = $1
             AND request_id = $2"#,
    )
    .bind(task_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, request_id = %body.request_id, "load provider booking request");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(existing_request) = existing_request {
        let existing_provider_id = existing_request
            .try_get::<Uuid, _>("provider_id")
            .unwrap_or_default();
        let existing_outcome = existing_request
            .try_get::<String, _>("outcome")
            .unwrap_or_default();
        if existing_provider_id != body.provider_id || existing_outcome != expected_outcome {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another booking operation",
            );
        }
        let interaction_id = existing_request
            .try_get::<Uuid, _>("id")
            .unwrap_or_default();
        if let Err(error) = transaction.commit().await {
            tracing::error!(error = %error, service_id = %service_id, "finish idempotent provider booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return match load_service_row(&state, service_id).await {
            Ok(Some(row)) => Json(serde_json::json!({
                "service": build_service_json_for_actor(&row, &auth),
                "interaction_id": interaction_id,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
            Err(response) => response,
        };
    }
    let current_status = service.try_get::<String, _>("status").unwrap_or_default();
    if !matches!(current_status.as_str(), "planned" | "booked") {
        return err(
            StatusCode::CONFLICT,
            "Only planned or booked services can enter the booking flow",
        );
    }
    if current_status == "booked" && body.booking_state == "requested" {
        return err(
            StatusCode::CONFLICT,
            "Booking was already requested; confirm it instead",
        );
    }
    if matches!(
        service
            .try_get::<String, _>("billing_status")
            .unwrap_or_default()
            .as_str(),
        "billed" | "settled" | "waived" | "reversed"
    ) {
        return err(
            StatusCode::CONFLICT,
            "Closed billing service cannot be booked",
        );
    }
    let current_provider_id = service
        .try_get::<Option<Uuid>, _>("provider_id")
        .unwrap_or_default();
    if current_provider_id.is_some_and(|value| value != body.provider_id) {
        return err(
            StatusCode::CONFLICT,
            "Service is already linked to a different provider",
        );
    }
    let (task_status, task_archived, task_has_children) = match sqlx::query_as::<
        _,
        (String, bool, bool),
    >(
        r#"SELECT task.status,
                      task.archived_at IS NOT NULL,
                      EXISTS (
                          SELECT 1 FROM tasks child
                          WHERE child.parent_task_id = task.id AND child.deleted_at IS NULL
                      )
               FROM tasks task
               WHERE task.id = $1
               FOR UPDATE OF task"#,
    )
    .bind(task_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Service task not found"),
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, task_id = %task_id, "lock service task for booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if task_archived || matches!(task_status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "The service task is closed; reopen it before booking",
        );
    }
    if task_has_children {
        return err(
            StatusCode::CONFLICT,
            "A service task with sub-tasks cannot become a booked event",
        );
    }

    let provider = match sqlx::query(
        r#"SELECT name, phone, email, address_supplement, address_street, address_zip, address_city,
                  address_country
           FROM providers
           WHERE id = $1
             AND provider_type = 'non_medical'
             AND is_active = true
           FOR SHARE"#,
    )
    .bind(body.provider_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_id must reference an active non-medical provider",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, provider_id = %body.provider_id, "load booking provider");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let provider_name = provider.try_get::<String, _>("name").unwrap_or_default();
    let provider_contact = provider
        .try_get::<Option<String>, _>("phone")
        .unwrap_or_default()
        .or_else(|| {
            provider
                .try_get::<Option<String>, _>("email")
                .unwrap_or_default()
        });
    let vendor_contact = normalize_optional_text(body.vendor_contact.as_deref())
        .or_else(|| provider_contact.and_then(|value| normalize_optional_text(Some(&value))));
    if vendor_contact
        .as_ref()
        .is_some_and(|value| value.chars().count() > 255)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "vendor_contact must not exceed 255 characters",
        );
    }
    let provider_address = provider_postal_address(&provider);
    let service_address = normalize_optional_text(body.service_address.as_deref())
        .or_else(|| normalize_optional_text(Some(&provider_address)));
    let Some(service_address) = service_address else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "service_address is required when provider address is unavailable",
        );
    };
    if service_address.chars().count() > 500 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "service_address must not exceed 500 characters",
        );
    }

    let next_status = if body.booking_state == "confirmed" {
        "confirmed"
    } else {
        "booked"
    };
    if let Err(error) = sqlx::query(
        r#"UPDATE concierge_services
           SET provider_id = $2,
               vendor_name = COALESCE(NULLIF(btrim(vendor_name), ''), $3),
               vendor_contact = $4,
               booking_reference = $5,
               starts_at = $6,
               ends_at = $7,
               service_address = $8,
               status = $9,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(service_id)
    .bind(body.provider_id)
    .bind(&provider_name)
    .bind(vendor_contact.as_deref())
    .bind(booking_reference.as_deref())
    .bind(starts_at)
    .bind(ends_at)
    .bind(&service_address)
    .bind(next_status)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(error = %error, service_id = %service_id, "update concierge provider booking");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(error) = sqlx::query(
        r#"UPDATE tasks
           SET provider_id = $2,
               vendor_name = COALESCE(NULLIF(btrim(vendor_name), ''), $3),
               vendor_contact = $4,
               booking_reference = $5,
               task_kind = 'event',
               due_date = NULL,
               starts_at = $6,
               ends_at = $7,
               location = $8,
               service_address = $8,
               service_status = $9,
               status = CASE WHEN status = 'open' THEN 'in_progress' ELSE status END,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(task_id)
    .bind(body.provider_id)
    .bind(&provider_name)
    .bind(vendor_contact.as_deref())
    .bind(booking_reference.as_deref())
    .bind(starts_at)
    .bind(ends_at)
    .bind(&service_address)
    .bind(next_status)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(error = %error, service_id = %service_id, task_id = %task_id, "sync task provider booking");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if task_status == "open"
        && let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(task_id)
        .bind(auth.user_id)
        .bind(serde_json::json!({
            "status": "in_progress",
            "previous_status": "open",
            "reason": "provider_booked",
            "concierge_service_id": service_id,
        }))
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(error = %error, service_id = %service_id, task_id = %task_id, "record task start on provider booking");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let outcome = expected_outcome;
    let interaction_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_service_partner_interactions (
               task_id, concierge_service_id, provider_id, request_id, channel,
               direction, outcome, occurred_at, contact_person, note, recorded_by
           ) VALUES ($1, $2, $3, $4, $5, 'outbound', $6, now(), $7, $8, $9)
           RETURNING id"#,
    )
    .bind(task_id)
    .bind(service_id)
    .bind(body.provider_id)
    .bind(body.request_id)
    .bind(&body.channel)
    .bind(outcome)
    .bind(contact_person.as_deref())
    .bind(note.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "record provider booking interaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, service_id = %service_id, "commit provider booking");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "book_concierge_service_provider",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "provider_id": body.provider_id,
            "booking_state": body.booking_state,
            "status": next_status,
            "interaction_id": interaction_id,
        }),
    ));
    let event_type = if next_status == "confirmed" {
        "concierge_service.booking_confirmed"
    } else {
        "concierge_service.booking_requested"
    };
    realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        event_type,
        service_id,
        serde_json::json!({
            "provider_id": body.provider_id,
            "status": next_status,
            "interaction_id": interaction_id,
        }),
    )
    .await;

    match load_service_row(&state, service_id).await {
        Ok(Some(row)) => {
            notify_patient_of_service_change(&state, &service_for_access, &row, auth.user_id).await;
            Json(serde_json::json!({
                "service": build_service_json_for_actor(&row, &auth),
                "interaction_id": interaction_id,
            }))
            .into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => response,
    }
}

pub(super) async fn list_concierge_service_key_events<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ServicesEdit) {
        return e;
    }

    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_operational_service_access(&state, &auth, &service, &deps).await {
        return resp;
    }
    if !is_key_service_row(&service) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Key custody is available only for key-related services",
        );
    }

    match sqlx::query(
        r#"SELECT e.id, e.task_id, e.concierge_service_id, e.action, e.responsible_user_id,
                  responsible.name AS responsible_user_name, e.occurred_at, e.note,
                  e.recorded_by, recorder.name AS recorded_by_name, e.created_at
           FROM concierge_service_key_events e
           JOIN users responsible ON responsible.id = e.responsible_user_id
           JOIN users recorder ON recorder.id = e.recorded_by
           WHERE e.concierge_service_id = $1
           ORDER BY e.occurred_at, e.created_at, e.id"#,
    )
    .bind(service_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(build_key_event_json)
                .collect::<Vec<serde_json::Value>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, "list concierge key events");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load key custody history",
            )
        }
    }
}

pub(super) async fn record_concierge_service_key_event<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<RecordConciergeServiceKeyEventRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ServicesEdit) {
        return e;
    }
    if !is_valid_key_action(&body.action) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid key action");
    }

    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_operational_service_access(&state, &auth, &service, &deps).await {
        return resp;
    }
    if !is_key_service_row(&service) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Key custody is available only for key-related services",
        );
    }

    let task_id = match ensure_task_for_service(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let responsible_user_id = body.responsible_user_id.unwrap_or(auth.user_id);
    if auth.role == Role::Concierge && responsible_user_id != auth.user_id {
        return err(
            StatusCode::FORBIDDEN,
            "Concierge can only record their own key custody",
        );
    }
    let responsible_user_name =
        match load_active_operational_user_name(&state, responsible_user_id).await {
            Ok(Some(name)) => name,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "responsible_user_id must reference active operational staff",
                );
            }
            Err(resp) => return resp,
        };
    let recorded_by_name = if responsible_user_id == auth.user_id {
        responsible_user_name.clone()
    } else {
        match load_active_operational_user_name(&state, auth.user_id).await {
            Ok(Some(name)) => name,
            Ok(None) => {
                return err(
                    StatusCode::FORBIDDEN,
                    "Recorder is not active operational staff",
                );
            }
            Err(resp) => return resp,
        }
    };

    let occurred_at = match body.occurred_at.as_deref() {
        Some(value) => match parse_optional_datetime(Some(value)) {
            Ok(Some(value)) => value,
            Ok(None) => chrono::Utc::now(),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        },
        None => chrono::Utc::now(),
    };
    if occurred_at > chrono::Utc::now() + chrono::Duration::minutes(5) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "occurred_at cannot be in the future",
        );
    }

    let note = normalize_optional_text(body.note.as_deref());
    if note
        .as_ref()
        .is_some_and(|value| value.chars().count() > 1000)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "note must not exceed 1000 characters",
        );
    }

    let current_status = service
        .try_get::<Option<String>, _>("key_status")
        .unwrap_or_default();
    let current_status_at = service
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("key_status_at")
        .unwrap_or_default();
    if !is_valid_key_transition(current_status.as_deref(), &body.action) {
        return err(
            StatusCode::CONFLICT,
            "Key custody transition is not allowed",
        );
    }
    if current_status_at
        .as_ref()
        .is_some_and(|value| &occurred_at < value)
    {
        return err(
            StatusCode::CONFLICT,
            "occurred_at must not precede the current key status",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, "begin concierge key event transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record key custody",
            );
        }
    };
    let update = sqlx::query(
        r#"UPDATE concierge_services
           SET key_status = $2,
               key_responsible_user_id = $3,
               key_status_at = $4
           WHERE id = $1
             AND key_status IS NOT DISTINCT FROM $5
             AND key_status_at IS NOT DISTINCT FROM $6"#,
    )
    .bind(service_id)
    .bind(&body.action)
    .bind(responsible_user_id)
    .bind(occurred_at)
    .bind(current_status.as_deref())
    .bind(current_status_at)
    .execute(&mut *tx)
    .await;

    match update {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::CONFLICT,
                "Key custody changed; refresh before recording another action",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, "update concierge key state");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record key custody",
            );
        }
    }

    if let Err(e) = sqlx::query(
        r#"UPDATE tasks
           SET key_status = $2,
               key_responsible_user_id = $3,
               key_status_at = $4,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(task_id)
    .bind(&body.action)
    .bind(responsible_user_id)
    .bind(occurred_at)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, service_id = %service_id, task_id = %task_id, "sync task key state");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record key custody",
        );
    }

    let event = match sqlx::query(
        r#"INSERT INTO concierge_service_key_events (
               task_id, concierge_service_id, action, responsible_user_id,
               occurred_at, note, recorded_by
           )
           VALUES ($1, $2, $3, $4, $5, $6, $7)
           RETURNING id, created_at"#,
    )
    .bind(task_id)
    .bind(service_id)
    .bind(&body.action)
    .bind(responsible_user_id)
    .bind(occurred_at)
    .bind(note.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, "insert concierge key event");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record key custody",
            );
        }
    };

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, service_id = %service_id, "commit concierge key event");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record key custody",
        );
    }

    let event_id: Uuid = event.try_get("id").unwrap_or_default();
    let created_at = event
        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    state.audit_sender.try_send(audit::domain_event(
        "record_concierge_service_key_event",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "event_id": event_id,
            "action": &body.action,
            "responsible_user_id": responsible_user_id,
            "occurred_at": occurred_at.to_rfc3339(),
        }),
    ));
    realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        "concierge_service.key_updated",
        service_id,
        serde_json::json!({
            "key_status": &body.action,
            "key_responsible_user_id": responsible_user_id,
            "key_status_at": occurred_at.to_rfc3339(),
        }),
    )
    .await;

    Json(serde_json::json!({
        "event": {
            "id": event_id,
            "concierge_service_id": service_id,
            "action": &body.action,
            "responsible_user_id": responsible_user_id,
            "responsible_user_name": responsible_user_name,
            "occurred_at": occurred_at.to_rfc3339(),
            "note": note,
            "recorded_by": auth.user_id,
            "recorded_by_name": recorded_by_name,
            "created_at": created_at.to_rfc3339(),
        },
        "key_status": &body.action,
        "key_responsible_user_id": responsible_user_id,
        "key_responsible_user_name": responsible_user_name,
        "key_status_at": occurred_at.to_rfc3339(),
    }))
    .into_response()
}

pub(super) async fn list_concierge_service_partner_interactions<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Concierge,
    ]) {
        return e;
    }

    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };
    if auth.role != Role::CeoAssistant
        && let Err(resp) = ensure_operational_service_access(&state, &auth, &service, &deps).await
    {
        return resp;
    }
    if let Err(resp) = load_service_non_medical_partner_id(&state, &service).await {
        return resp;
    }

    match sqlx::query(
        r#"SELECT i.id, i.task_id, i.concierge_service_id, i.provider_id, p.name AS provider_name,
                  i.channel, i.direction, i.outcome, i.occurred_at, i.contact_person,
                  i.note, i.quoted_cost, i.quoted_currency,
                  decision.applied_at AS applied_as_cost_estimate_at,
                  decision.applied_by, applier.name AS applied_by_name, i.recorded_by,
                  recorder.name AS recorded_by_name, i.created_at
           FROM concierge_service_partner_interactions i
           JOIN providers p
             ON p.id = i.provider_id
            AND p.provider_type = 'non_medical'
           JOIN users recorder ON recorder.id = i.recorded_by
           LEFT JOIN concierge_service_cost_estimate_decisions decision
             ON decision.partner_interaction_id = i.id
           LEFT JOIN users applier ON applier.id = decision.applied_by
           WHERE i.concierge_service_id = $1
           ORDER BY i.occurred_at, i.created_at, i.id"#,
    )
    .bind(service_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(build_partner_interaction_json)
                .collect::<Vec<serde_json::Value>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, "list concierge partner interactions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load partner interaction history",
            )
        }
    }
}

pub(super) async fn record_concierge_service_partner_interaction<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<RecordConciergeServicePartnerInteractionRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ServicesEdit) {
        return e;
    }
    if !is_valid_partner_channel(&body.channel) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid interaction channel",
        );
    }
    if !matches!(body.direction.as_str(), "outbound" | "inbound") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid interaction direction",
        );
    }
    if !is_valid_partner_outcome(&body.outcome) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid interaction outcome",
        );
    }
    if matches!(
        body.outcome.as_str(),
        "booking_requested" | "booking_confirmed"
    ) {
        let status = if auth.role == Role::PatientManager {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::CONFLICT
        };
        return err(
            status,
            "Use the provider booking endpoint for booking lifecycle outcomes",
        );
    }

    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_operational_service_access(&state, &auth, &service, &deps).await {
        return resp;
    }
    let provider_id = match load_service_non_medical_partner_id(&state, &service).await {
        Ok(provider_id) => provider_id,
        Err(resp) => return resp,
    };
    let task_id = match ensure_task_for_service(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let occurred_at = match body.occurred_at.as_deref() {
        Some(value) => match parse_optional_datetime(Some(value)) {
            Ok(Some(value)) => value,
            Ok(None) => chrono::Utc::now(),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        },
        None => chrono::Utc::now(),
    };
    if occurred_at > chrono::Utc::now() + chrono::Duration::minutes(5) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "occurred_at cannot be in the future",
        );
    }

    let contact_person = normalize_optional_text(body.contact_person.as_deref());
    if contact_person
        .as_ref()
        .is_some_and(|value| value.chars().count() > 160)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "contact_person must not exceed 160 characters",
        );
    }
    let note = normalize_optional_text(body.note.as_deref());
    if note
        .as_ref()
        .is_some_and(|value| value.chars().count() > 2000)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "note must not exceed 2000 characters",
        );
    }

    let quoted_cost = match normalize_optional_non_negative(body.quoted_cost, "quoted_cost") {
        Ok(value) => value.map(round_money),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if quoted_cost.is_none() && body.quoted_currency.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "quoted_currency requires quoted_cost",
        );
    }
    let quoted_currency = if quoted_cost.is_some() {
        let value = body.quoted_currency.unwrap_or_else(|| {
            service
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string())
        });
        let normalized = value.trim().to_uppercase();
        if normalized.len() != 3
            || !normalized
                .chars()
                .all(|character| character.is_ascii_alphabetic())
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "quoted_currency must be 3 letters",
            );
        }
        Some(normalized)
    } else {
        None
    };

    let recorder_name = match load_active_operational_user_name(&state, auth.user_id).await {
        Ok(Some(name)) => name,
        Ok(None) => {
            return err(
                StatusCode::FORBIDDEN,
                "Recorder is not active operational staff",
            );
        }
        Err(resp) => return resp,
    };

    let request_id = body.request_id.unwrap_or_else(Uuid::new_v4);
    let interaction = match sqlx::query(
        r#"INSERT INTO concierge_service_partner_interactions (
               task_id, concierge_service_id, provider_id, request_id, channel,
               direction, outcome, occurred_at, contact_person, note,
               quoted_cost, quoted_currency, recorded_by
           )
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
           ON CONFLICT (task_id, request_id)
           DO UPDATE SET request_id = EXCLUDED.request_id
           RETURNING id, created_at"#,
    )
    .bind(task_id)
    .bind(service_id)
    .bind(provider_id)
    .bind(request_id)
    .bind(&body.channel)
    .bind(&body.direction)
    .bind(&body.outcome)
    .bind(occurred_at)
    .bind(contact_person.as_deref())
    .bind(note.as_deref())
    .bind(quoted_cost)
    .bind(quoted_currency.as_deref())
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, provider_id = %provider_id, "record concierge partner interaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record partner interaction",
            );
        }
    };

    let interaction_id: Uuid = interaction.try_get("id").unwrap_or_default();
    let created_at = interaction
        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let provider_name = service
        .try_get::<Option<String>, _>("provider_name")
        .unwrap_or_default()
        .unwrap_or_default();

    state.audit_sender.try_send(audit::domain_event(
        "record_concierge_service_partner_interaction",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "interaction_id": interaction_id,
            "provider_id": provider_id,
            "channel": &body.channel,
            "direction": &body.direction,
            "outcome": &body.outcome,
            "occurred_at": occurred_at.to_rfc3339(),
            "quoted_cost": quoted_cost,
            "quoted_currency": quoted_currency,
        }),
    ));
    realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        "concierge_service.partner_interaction_recorded",
        service_id,
        serde_json::json!({
            "interaction_id": interaction_id,
            "provider_id": provider_id,
            "outcome": &body.outcome,
        }),
    )
    .await;
    Json(serde_json::json!({
        "id": interaction_id,
        "task_id": task_id,
        "concierge_service_id": service_id,
        "provider_id": provider_id,
        "provider_name": provider_name,
        "channel": &body.channel,
        "direction": &body.direction,
        "outcome": &body.outcome,
        "occurred_at": occurred_at.to_rfc3339(),
        "contact_person": contact_person,
        "note": note,
        "quoted_cost": quoted_cost.map(|value| format!("{value:.2}")),
        "quoted_currency": quoted_currency,
        "applied_as_cost_estimate_at": serde_json::Value::Null,
        "applied_by": serde_json::Value::Null,
        "applied_by_name": serde_json::Value::Null,
        "recorded_by": auth.user_id,
        "recorded_by_name": recorder_name,
        "created_at": created_at.to_rfc3339(),
    }))
    .into_response()
}

pub(super) async fn apply_partner_quote_as_cost_estimate<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, interaction_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ServicesEdit) {
        return e;
    }

    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_operational_service_access(&state, &auth, &service, &deps).await {
        return resp;
    }
    let provider_id = match load_service_non_medical_partner_id(&state, &service).await {
        Ok(provider_id) => provider_id,
        Err(resp) => return resp,
    };
    let task_id = match ensure_task_for_service(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let applied_by_name = match load_active_operational_user_name(&state, auth.user_id).await {
        Ok(Some(name)) => name,
        Ok(None) => {
            return err(
                StatusCode::FORBIDDEN,
                "User is not active operational staff",
            );
        }
        Err(resp) => return resp,
    };

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, interaction_id = %interaction_id, "begin partner quote application");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply partner quote",
            );
        }
    };
    let quote = match sqlx::query(
        r#"SELECT interaction.provider_id, interaction.quoted_cost,
                  interaction.quoted_currency, decision.id AS decision_id,
                  service.currency, service.billing_status, service.status
           FROM concierge_service_partner_interactions interaction
           JOIN concierge_services service
             ON service.id = interaction.concierge_service_id
           LEFT JOIN concierge_service_cost_estimate_decisions decision
             ON decision.partner_interaction_id = interaction.id
           WHERE interaction.id = $1
             AND interaction.concierge_service_id = $2
           FOR UPDATE OF interaction, service"#,
    )
    .bind(interaction_id)
    .bind(service_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Partner quote not found"),
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, interaction_id = %interaction_id, "lock partner quote");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply partner quote",
            );
        }
    };

    if quote.try_get::<Uuid, _>("provider_id").ok() != Some(provider_id) {
        return err(
            StatusCode::CONFLICT,
            "Partner quote does not match the service provider",
        );
    }
    let Some(quoted_cost) = quote
        .try_get::<Option<rust_decimal::Decimal>, _>("quoted_cost")
        .unwrap_or_default()
    else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Interaction has no quoted cost",
        );
    };
    let quoted_currency = quote
        .try_get::<Option<String>, _>("quoted_currency")
        .unwrap_or_default()
        .unwrap_or_default();
    let service_currency = quote
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    if quoted_currency != service_currency {
        return err(
            StatusCode::CONFLICT,
            "Partner quote currency must match the service currency",
        );
    }
    if quote
        .try_get::<Option<Uuid>, _>("decision_id")
        .unwrap_or_default()
        .is_some()
    {
        return err(StatusCode::CONFLICT, "Partner quote was already applied");
    }
    if quote.try_get::<String, _>("status").unwrap_or_default() == "cancelled"
        || matches!(
            quote
                .try_get::<String, _>("billing_status")
                .unwrap_or_default()
                .as_str(),
            "billed" | "settled" | "waived" | "reversed"
        )
    {
        return err(
            StatusCode::CONFLICT,
            "Closed or billed service costs cannot be changed",
        );
    }
    if service_tasks::posted_receipt_locks(auth.role) {
        match service_tasks::has_posted_receipt(&mut transaction, Some(service_id), Some(task_id))
            .await
        {
            Ok(true) => return service_tasks::receipt_posted_response(),
            Ok(false) => {}
            Err(e) => {
                tracing::error!(error = %e, service_id = %service_id, interaction_id = %interaction_id, "check posted receipts before a partner quote");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to apply partner quote",
                );
            }
        }
    }

    let applied_at = chrono::Utc::now();
    match sqlx::query(
        r#"INSERT INTO concierge_service_cost_estimate_decisions (
               task_id, concierge_service_id, partner_interaction_id,
               amount_gross, currency, applied_by, applied_at
           ) VALUES ($1, $2, $3, $4, $5, $6, $7)"#,
    )
    .bind(task_id)
    .bind(service_id)
    .bind(interaction_id)
    .bind(quoted_cost)
    .bind(&service_currency)
    .bind(auth.user_id)
    .bind(applied_at)
    .execute(&mut *transaction)
    .await
    {
        Ok(_) => {}
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(StatusCode::CONFLICT, "Partner quote was already applied");
        }
        Err(e) => {
            tracing::error!(error = %e, service_id = %service_id, interaction_id = %interaction_id, "mark partner quote applied");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply partner quote",
            );
        }
    }
    if let Err(e) = sqlx::query(
        r#"UPDATE concierge_services
           SET cost_estimate = $2,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(service_id)
    .bind(quoted_cost)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(error = %e, service_id = %service_id, interaction_id = %interaction_id, "apply partner quote to service");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply partner quote",
        );
    }
    if let Err(e) =
        sqlx::query("UPDATE tasks SET cost_estimate = $2, updated_at = now() WHERE id = $1")
            .bind(task_id)
            .bind(quoted_cost)
            .execute(&mut *transaction)
            .await
    {
        tracing::error!(error = %e, service_id = %service_id, task_id = %task_id, interaction_id = %interaction_id, "apply partner quote to task");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply partner quote",
        );
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, service_id = %service_id, interaction_id = %interaction_id, "commit partner quote application");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply partner quote",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "apply_partner_quote_as_cost_estimate",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "interaction_id": interaction_id,
            "provider_id": provider_id,
            "cost_estimate": quoted_cost,
            "currency": service_currency,
        }),
    ));
    realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        "concierge_service.cost_estimate_applied",
        service_id,
        serde_json::json!({
            "interaction_id": interaction_id,
            "cost_estimate": quoted_cost,
            "currency": service_currency,
        }),
    )
    .await;

    Json(serde_json::json!({
        "interaction_id": interaction_id,
        "cost_estimate": quoted_cost.round_cents().to_string(),
        "currency": service_currency,
        "applied_as_cost_estimate_at": applied_at.to_rfc3339(),
        "applied_by": auth.user_id,
        "applied_by_name": applied_by_name,
    }))
    .into_response()
}
