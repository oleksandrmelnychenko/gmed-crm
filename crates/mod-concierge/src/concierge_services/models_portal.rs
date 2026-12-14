use super::*;

#[derive(Deserialize)]
pub(super) struct ListConciergeServicesQuery {
    pub(super) search: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) appointment_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) assigned_concierge_id: Option<Uuid>,
    pub(super) service_kind: Option<String>,
    pub(super) taxonomy_node_id: Option<Uuid>,
    pub(super) status: Option<String>,
    pub(super) billing_status: Option<String>,
    pub(super) mine_only: Option<bool>,
    pub(super) order_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct CreateConciergeServiceRequest {
    pub(super) patient_id: Uuid,
    pub(super) appointment_id: Option<Uuid>,
    #[serde(default)]
    pub(super) order_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) provider_service_id: Option<Uuid>,
    pub(super) assigned_concierge_id: Option<Uuid>,
    pub(super) service_kind: Option<String>,
    pub(super) taxonomy_node_id: Option<Uuid>,
    pub(super) title: String,
    pub(super) booking_reference: Option<String>,
    pub(super) vendor_name: Option<String>,
    pub(super) vendor_contact: Option<String>,
    pub(super) starts_at: Option<String>,
    pub(super) ends_at: Option<String>,
    pub(super) cost_estimate: Option<f64>,
    pub(super) actual_cost: Option<f64>,
    pub(super) quantity: Option<f64>,
    pub(super) unit_price: Option<f64>,
    pub(super) currency: Option<String>,
    pub(super) service_notes: Option<String>,
    pub(super) patient_visible_note: Option<String>,
    pub(super) billing_notes: Option<String>,
    #[serde(default)]
    pub(super) billing_status: Option<String>,
    #[serde(default)]
    pub(super) details: Option<serde_json::Value>,
}

#[derive(Default)]
pub(super) enum NullablePatchValue {
    #[default]
    Missing,
    Null,
    Value(serde_json::Value),
}

impl NullablePatchValue {
    pub(super) fn is_present(&self) -> bool {
        !matches!(self, Self::Missing)
    }
}

impl<'de> Deserialize<'de> for NullablePatchValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        if value.is_null() {
            Ok(Self::Null)
        } else {
            Ok(Self::Value(value))
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct UpdateConciergeServiceRequest {
    pub(super) expected_updated_at: Option<String>,
    pub(super) provider_id: NullablePatchValue,
    pub(super) provider_service_id: NullablePatchValue,
    pub(super) assigned_concierge_id: NullablePatchValue,
    pub(super) service_kind: Option<String>,
    pub(super) taxonomy_node_id: NullablePatchValue,
    pub(super) title: Option<String>,
    pub(super) status: Option<String>,
    pub(super) billing_status: Option<String>,
    pub(super) booking_reference: NullablePatchValue,
    pub(super) vendor_name: NullablePatchValue,
    pub(super) vendor_contact: NullablePatchValue,
    pub(super) service_address: NullablePatchValue,
    pub(super) starts_at: NullablePatchValue,
    pub(super) ends_at: NullablePatchValue,
    pub(super) cost_estimate: NullablePatchValue,
    pub(super) actual_cost: NullablePatchValue,
    pub(super) quantity: Option<f64>,
    pub(super) unit_price: NullablePatchValue,
    pub(super) currency: Option<String>,
    pub(super) service_notes: NullablePatchValue,
    pub(super) patient_visible_note: NullablePatchValue,
    pub(super) billing_notes: NullablePatchValue,
    pub(super) details: Option<serde_json::Value>,
}

#[derive(Deserialize)]
pub(super) struct DeleteConciergeServiceRequest {
    pub(super) expected_updated_at: String,
}

#[derive(Deserialize)]
pub(super) struct RecordConciergeServiceKeyEventRequest {
    pub(super) action: String,
    pub(super) responsible_user_id: Option<Uuid>,
    pub(super) occurred_at: Option<String>,
    pub(super) note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct RecordConciergeServicePartnerInteractionRequest {
    pub(super) request_id: Option<Uuid>,
    pub(super) channel: String,
    pub(super) direction: String,
    pub(super) outcome: String,
    pub(super) occurred_at: Option<String>,
    pub(super) contact_person: Option<String>,
    pub(super) note: Option<String>,
    pub(super) quoted_cost: Option<f64>,
    pub(super) quoted_currency: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BookConciergeServiceProviderRequest {
    pub(super) request_id: Uuid,
    pub(super) provider_id: Uuid,
    pub(super) booking_state: String,
    pub(super) channel: String,
    pub(super) contact_person: Option<String>,
    pub(super) vendor_contact: Option<String>,
    pub(super) booking_reference: Option<String>,
    pub(super) starts_at: String,
    pub(super) ends_at: Option<String>,
    pub(super) service_address: Option<String>,
    pub(super) note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateMyConciergeServiceRequest {
    pub(super) service_kind: String,
    pub(super) taxonomy_node_id: Option<Uuid>,
    pub(super) title: String,
    pub(super) vendor_name: Option<String>,
    pub(super) vendor_contact: Option<String>,
    pub(super) starts_at: Option<String>,
    pub(super) ends_at: Option<String>,
    #[serde(alias = "cost_estimate")]
    pub(super) patient_budget: Option<f64>,
    pub(super) currency: Option<String>,
    #[serde(alias = "service_notes")]
    pub(super) patient_note: Option<String>,
    #[serde(default)]
    pub(super) details: Option<serde_json::Value>,
}

pub(super) struct NonMedicalAppointmentContext {
    pub(super) patient_id: Uuid,
    pub(super) order_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) title: String,
    pub(super) category: Option<String>,
    pub(super) starts_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) ends_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub(super) struct ProviderServicePricing {
    pub(super) provider_id: Uuid,
    pub(super) taxonomy_node_id: Option<Uuid>,
    pub(super) unit_price: Option<f64>,
    pub(super) currency: String,
}

pub(super) struct TaskServiceContext {
    pub(super) assigned_to: Uuid,
    pub(super) assigned_by: Uuid,
    pub(super) provider_id: Option<Uuid>,
    pub(super) concierge_service_id: Option<Uuid>,
    pub(super) status: String,
    pub(super) service_status: Option<String>,
    pub(super) billing_status: String,
    pub(super) currency: String,
}

pub async fn bootstrap_default_service(
    state: &AppState,
    created_by: Uuid,
    appointment_id: Uuid,
) -> Result<(), axum::response::Response> {
    let Some(ctx) = load_non_medical_appointment_context(state, appointment_id).await? else {
        return Ok(());
    };

    let existing = sqlx::query("SELECT id FROM concierge_services WHERE appointment_id = $1 LIMIT 1")
        .bind(appointment_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to check concierge service bootstrap");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create concierge service")
        })?;

    if existing.is_some() {
        return Ok(());
    }

    let assigned_concierge_id = load_first_assigned_concierge_id(state, ctx.patient_id).await?;
    let title = ctx.title.clone();
    let taxonomy_node_id = load_primary_provider_taxonomy_node_id(state, ctx.provider_id).await?;
    let taxonomy_code = load_taxonomy_code(state, taxonomy_node_id).await;
    let service_kind =
        derive_service_kind(taxonomy_code.as_deref(), ctx.category.as_deref(), &title);

    let service_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_services (
                patient_id, appointment_id, order_id, provider_id, assigned_concierge_id, service_kind, taxonomy_node_id,
                title, status, starts_at, ends_at, billing_status, service_notes, request_source,
                created_by
           ) VALUES (
                $1, $2, $12, $3, $4, $5, $6,
                $7, 'planned', $8, $9, 'draft', $10, 'appointment_bootstrap', $11
           )
           RETURNING id"#,
    )
    .bind(ctx.patient_id)
    .bind(appointment_id)
    .bind(ctx.provider_id)
    .bind(assigned_concierge_id)
    .bind(service_kind.clone())
    .bind(taxonomy_node_id)
    .bind(title.clone())
    .bind(ctx.starts_at)
    .bind(ctx.ends_at)
    .bind(Some("Automatisch aus nichtmedizinischem Termin erstellt".to_string()))
    .bind(created_by)
    .bind(ctx.order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to bootstrap concierge service");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create concierge service")
    })?;

    ensure_and_notify_service_task(state, service_id, created_by).await;

    realtime::publish_concierge_service_event(
        state,
        Some(created_by),
        "concierge_service.created",
        service_id,
        serde_json::json!({
            "appointment_id": appointment_id,
            "request_source": "appointment_bootstrap",
            "service_kind": service_kind,
            "status": "planned",
        }),
    )
    .await;

    Ok(())
}

pub async fn mark_services_ready_for_billing(
    state: &AppState,
    created_by: Uuid,
    appointment_id: Uuid,
) -> Result<(), axum::response::Response> {
    let Some(_ctx) = load_non_medical_appointment_context(state, appointment_id).await? else {
        return Ok(());
    };

    let existing_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM concierge_services WHERE appointment_id = $1")
            .bind(appointment_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to count concierge services for billing handoff");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update concierge services",
                )
            })?;

    if existing_count == 0 {
        return Ok(());
    }

    let completed: Result<(Vec<sqlx::postgres::PgRow>, Vec<_>), sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let service_ids = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT id FROM concierge_services
               WHERE appointment_id = $1
                 AND status NOT IN ('completed', 'cancelled')
               ORDER BY created_at, id
               FOR UPDATE"#,
        )
        .bind(appointment_id)
        .fetch_all(&mut *tx)
        .await?;
        let mut checklist_changes = Vec::new();
        for service_id in &service_ids {
            checklist_changes.extend(
                service_tasks::close_service_in_tx(
                    &mut tx,
                    *service_id,
                    "completed",
                    &service_tasks::SystemStep {
                        actor_id: created_by,
                        reason: "appointment_completed",
                    },
                )
                .await?,
            );
        }
        let rows = sqlx::query(
            r#"SELECT id, status, billing_status FROM concierge_services
               WHERE id = ANY($1)"#,
        )
        .bind(&service_ids)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((rows, checklist_changes))
    }
    .await;
    let (rows, checklist_changes) = completed.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to mark concierge services ready for billing");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update concierge services",
        )
    })?;
    crate::workflow_checklists::publish_checklist_item_changes(
        state,
        created_by,
        &checklist_changes,
    )
    .await;

    for row in rows {
        if let Ok(service_id) = row.try_get::<Uuid, _>("id") {
            let billing_status = row
                .try_get::<String, _>("billing_status")
                .unwrap_or_default();
            state.audit_sender.try_send(audit::domain_event(
                "mark_concierge_service_ready_for_billing",
                Some(created_by),
                "concierge_service",
                Some(service_id),
                serde_json::json!({
                    "appointment_id": appointment_id,
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "billing_status": billing_status.clone(),
                    "reason": "appointment_completed",
                }),
            ));
            realtime::publish_concierge_service_event(
                state,
                Some(created_by),
                "concierge_service.billing_ready",
                service_id,
                serde_json::json!({
                    "appointment_id": appointment_id,
                    "billing_status": billing_status,
                }),
            )
            .await;
        }
    }

    Ok(())
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message
        })),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
pub(super) fn checked_details(
    kind: Option<details::DetailsKind>,
    value: &serde_json::Value,
) -> Result<serde_json::Value, axum::response::Response> {
    details::validate_details(kind, value).map_err(|message| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": details::DETAILS_INVALID_CODE,
                "code": details::DETAILS_INVALID_CODE,
                "message": message,
            })),
        )
            .into_response()
    })
}

pub(super) fn err_with_code(
    status: StatusCode,
    message: &str,
    code: &str,
) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
            "code": code
        })),
    )
        .into_response()
}

pub(super) async fn list_my_concierge_services<D: ConciergeServicesDeps>(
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
        r#"SELECT cs.id, cs.patient_id, cs.appointment_id, cs.provider_id, cs.provider_service_id, cs.assigned_concierge_id,
                  cs.service_kind, cs.taxonomy_node_id, cs.title, cs.status, cs.booking_reference, cs.vendor_name,
                  cs.vendor_contact, cs.service_address, cs.starts_at, cs.ends_at, cs.cost_estimate, cs.actual_cost,
                  cs.quantity, cs.unit_price, cs.currency, cs.billing_status,
                  cs.patient_request_note, cs.patient_visible_note, cs.patient_budget, cs.details,
                  cs.completed_at, cs.billed_at, cs.created_at, cs.updated_at, cs.request_source,
                  p.patient_id AS patient_code, p.first_name, p.last_name,
                  pr.name AS provider_name,
                  sc.service_name AS provider_service_name,
                  ptn.code AS taxonomy_node_code, ptn.name_de AS taxonomy_node_name_de,
                  ptn.name_ru AS taxonomy_node_name_ru,
                  u.name AS assigned_concierge_name,
                  a.title AS appointment_title
           FROM concierge_services cs
           JOIN patients p ON p.id = cs.patient_id
           LEFT JOIN providers pr ON pr.id = cs.provider_id
           LEFT JOIN service_catalog sc ON sc.id = cs.provider_service_id
           LEFT JOIN provider_taxonomy_nodes ptn ON ptn.id = cs.taxonomy_node_id
           LEFT JOIN users u ON u.id = cs.assigned_concierge_id
           LEFT JOIN appointments a ON a.id = cs.appointment_id
           WHERE cs.patient_id = $1
             -- A service booked for a planned visit shows once the visit
             -- is released to the patient (owner decision 2026-11-02).
             AND (a.id IS NULL OR a.portal_released_at IS NOT NULL)
             -- A closed cabinet shows the services of a kept order only.
             AND portal_item_visible(cs.patient_id, 'order', COALESCE(cs.order_id, a.order_id)::text)
           ORDER BY COALESCE(cs.starts_at, cs.created_at) DESC, cs.created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| build_portal_service_json(&row))
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, patient_id = %patient_id, "list my concierge services");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load concierge services",
            )
        }
    }
}

pub(super) async fn create_my_concierge_service<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateMyConciergeServiceRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    if body.title.trim().is_empty() || body.title.len() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service title is required (max 255)",
        );
    }
    let service_kind = body.service_kind.trim().to_string();
    if !is_valid_service_kind(&service_kind) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid service_kind");
    }
    if let Some(resp) = overlong_service_text(&[
        (
            "vendor_name",
            body.vendor_name.as_deref(),
            None,
            VENDOR_TEXT_MAX_CHARS,
        ),
        (
            "vendor_contact",
            body.vendor_contact.as_deref(),
            None,
            VENDOR_TEXT_MAX_CHARS,
        ),
        (
            "patient_note",
            body.patient_note.as_deref(),
            None,
            PATIENT_NOTE_MAX_CHARS,
        ),
    ]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let starts_at = match parse_optional_datetime(body.starts_at.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let ends_at = match parse_optional_datetime(body.ends_at.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    if let Some(starts_at) = starts_at
        && app_time::date_of(starts_at) < app_time::today()
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": "portal_service_start_in_past",
                "message": "starts_at must not be in the past"
            })),
        )
            .into_response();
    }
    if let (Some(starts_at), Some(ends_at)) = (starts_at.as_ref(), ends_at.as_ref())
        && ends_at <= starts_at
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": "portal_service_period_inverted",
                "message": "ends_at must be later than starts_at"
            })),
        )
            .into_response();
    }

    let currency = body.currency.unwrap_or_else(|| "EUR".to_string());
    if currency.trim().len() != 3 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "currency must be 3 letters",
        );
    }
    if body
        .patient_budget
        .is_some_and(|value| !(0.0..10_000_000_000.0).contains(&value))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "patient_budget must be a non-negative amount",
        );
    }

    let assigned_concierge_id = match load_first_assigned_concierge_id(&state, patient_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let normalized_vendor_name = normalize_optional_text(body.vendor_name.as_deref());
    let normalized_vendor_contact = normalize_optional_text(body.vendor_contact.as_deref());
    let normalized_notes = normalize_optional_text(body.patient_note.as_deref());
    if let Some(taxonomy_node_id) = body.taxonomy_node_id
        && let Err(resp) = validate_non_medical_taxonomy_node(&state, taxonomy_node_id).await
    {
        return resp;
    }
    let details_kind = details::details_kind(
        &service_kind,
        load_taxonomy_code(&state, body.taxonomy_node_id)
            .await
            .as_deref(),
    );
    let request_details = match checked_details(
        details_kind,
        body.details.as_ref().unwrap_or(&serde_json::Value::Null),
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let service_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_services (
                patient_id, appointment_id, provider_id, assigned_concierge_id, service_kind, taxonomy_node_id,
                title, status, booking_reference, vendor_name, vendor_contact,
                starts_at, ends_at, patient_budget, actual_cost, currency,
                billing_status, patient_request_note, billing_notes, request_source, created_by,
                details
           ) VALUES (
                $1, NULL, NULL, $2, $3, $4,
                $5, 'planned', NULL, $6, $7,
                $8, $9, $10, NULL, $11,
                'draft', $12, NULL, 'patient_portal', $13,
                $14
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(assigned_concierge_id)
    .bind(service_kind.as_str())
    .bind(body.taxonomy_node_id)
    .bind(body.title.trim())
    .bind(normalized_vendor_name.clone())
    .bind(normalized_vendor_contact.clone())
    .bind(starts_at)
    .bind(ends_at)
    .bind(body.patient_budget)
    .bind(currency.to_uppercase())
    .bind(normalized_notes.clone())
    .bind(auth.user_id)
    .bind(request_details)
    .fetch_one(&state.db)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, patient_id = %patient_id, "create patient portal concierge service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create concierge service request",
            );
        }
    };

    ensure_and_notify_service_task(&state, service_id, auth.user_id).await;

    state.audit_sender.try_send(audit::domain_event(
        "create_patient_portal_concierge_service",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "patient_id": patient_id,
            "service_kind": service_kind.clone(),
            "taxonomy_node_id": body.taxonomy_node_id,
            "assigned_concierge_id": assigned_concierge_id,
            "request_source": "patient_portal",
            "created_via": "patient_self_service",
        }),
    ));

    let patient_label = load_patient_label(&state, patient_id)
        .await
        .unwrap_or_else(|| "Patient".to_string());
    let (taxonomy_name_de, taxonomy_name_ru) =
        load_taxonomy_names(&state, body.taxonomy_node_id).await;
    let notification_body = serde_json::json!({
        "patient_label": patient_label,
        "service_kind": service_kind,
        "taxonomy_name_de": taxonomy_name_de,
        "taxonomy_name_ru": taxonomy_name_ru,
        "title": body.title.trim(),
        "starts_at": starts_at.map(|value| value.to_rfc3339()),
    })
    .to_string();
    if let Ok(notification_rows) = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
           SELECT recipients.user_id, 'concierge_service_request', $2, $3, 'concierge_service', $1
           FROM (
               SELECT pa.user_id
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $4
                 AND pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role IN ('patient_manager', 'concierge', 'ceo')
               UNION
               -- A patient with no assigned PM/concierge: every active CEO hears about it.
               SELECT ceo.id AS user_id
               FROM users ceo
               WHERE ceo.is_active = true
                 AND ceo.role = 'ceo'
                 AND NOT EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     JOIN users staff ON staff.id = pa.user_id
                     WHERE pa.patient_id = $4
                       AND pa.revoked_at IS NULL
                       AND staff.is_active = true
                       AND staff.role IN ('patient_manager', 'concierge')
                 )
           ) AS recipients
           RETURNING id, user_id"#,
    )
    .bind(service_id)
    .bind(format!("Patient service request: {patient_label}"))
    .bind(notification_body)
    .bind(patient_id)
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
                realtime::publish_notification_event(
                    &state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "concierge_service",
                        "entity_id": service_id,
                    }),
                )
                .await;
            }
        }
    }

    realtime::publish_concierge_service_event(
        &state,
        Some(auth.user_id),
        "concierge_service.created",
        service_id,
        serde_json::json!({
            "request_source": "patient_portal",
            "service_kind": service_kind,
            "status": "planned",
        }),
    )
    .await;

    match load_service_row(&state, service_id).await {
        Ok(Some(service)) => (
            StatusCode::CREATED,
            Json(build_portal_service_json(&service)),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn cancel_my_concierge_service<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let existing = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };

    let row_patient_id = match existing.try_get::<Uuid, _>("patient_id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate concierge service",
            );
        }
    };
    if row_patient_id != patient_id {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let request_source = existing
        .try_get::<String, _>("request_source")
        .unwrap_or_else(|_| "staff".to_string());
    let status = existing
        .try_get::<String, _>("status")
        .unwrap_or_else(|_| "planned".to_string());
    let booking_reference = existing
        .try_get::<Option<String>, _>("booking_reference")
        .unwrap_or_default();

    if request_source != "patient_portal" {
        return err(
            StatusCode::CONFLICT,
            "Only patient-portal requests can be cancelled here",
        );
    }
    if status != "planned" || booking_reference.is_some() {
        return err(
            StatusCode::CONFLICT,
            "Service request is already being processed and can no longer be cancelled",
        );
    }

    let cancelled: Result<(), sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        service_tasks::close_service_in_tx(
            &mut tx,
            service_id,
            "cancelled",
            &service_tasks::SystemStep {
                actor_id: auth.user_id,
                reason: "patient_cancelled",
            },
        )
        .await?;
        tx.commit().await
    }
    .await;
    match cancelled {
        Ok(()) => {
            state.audit_sender.try_send(audit::domain_event(
                "cancel_patient_portal_concierge_service",
                Some(auth.user_id),
                "concierge_service",
                Some(service_id),
                serde_json::json!({
                    "patient_id": patient_id,
                    "request_source": "patient_portal",
                }),
            ));

            realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_service.cancelled",
                service_id,
                serde_json::json!({
                    "request_source": "patient_portal",
                    "status": "cancelled",
                }),
            )
            .await;
            notify_staff_of_withdrawn_request(&state, &existing, patient_id).await;

            match load_service_row(&state, service_id).await {
                Ok(Some(service)) => Json(build_portal_service_json(&service)).into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
                Err(resp) => resp,
            }
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, service_id = %service_id, "cancel patient concierge service");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel concierge service request",
            )
        }
    }
}

pub(super) async fn notify_staff_of_withdrawn_request(
    state: &AppState,
    service: &sqlx::postgres::PgRow,
    patient_id: Uuid,
) {
    let Ok(service_id) = service.try_get::<Uuid, _>("id") else {
        return;
    };
    let assigned_concierge_id = service
        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
        .unwrap_or_default();
    let title = service.try_get::<String, _>("title").unwrap_or_default();
    let service_kind = service
        .try_get::<String, _>("service_kind")
        .unwrap_or_default();
    let starts_at = service
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
        .unwrap_or_default();
    let taxonomy_name_de = service
        .try_get::<Option<String>, _>("taxonomy_node_name_de")
        .unwrap_or_default();
    let taxonomy_name_ru = service
        .try_get::<Option<String>, _>("taxonomy_node_name_ru")
        .unwrap_or_default();
    let patient_label = load_patient_label(state, patient_id)
        .await
        .unwrap_or_else(|| "Patient".to_string());
    let body = serde_json::json!({
        "patient_label": patient_label,
        "service_kind": service_kind,
        "taxonomy_name_de": taxonomy_name_de,
        "taxonomy_name_ru": taxonomy_name_ru,
        "title": title,
        "starts_at": starts_at.map(|value| value.to_rfc3339()),
    })
    .to_string();
    let rows = match sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
           SELECT DISTINCT u.id, 'concierge_service_request_withdrawn', $2, $3, 'concierge_service', $1
           FROM users u
           WHERE u.is_active = true
             AND (
                 u.id = $5
                 OR (
                     u.role IN ('patient_manager', 'concierge', 'ceo')
                     AND EXISTS (
                         SELECT 1 FROM patient_assignments pa
                         WHERE pa.patient_id = $4
                           AND pa.user_id = u.id
                           AND pa.revoked_at IS NULL
                     )
                 )
                 OR (
                     u.role = 'ceo'
                     AND NOT EXISTS (
                         SELECT 1
                         FROM patient_assignments pa
                         JOIN users staff ON staff.id = pa.user_id
                         WHERE pa.patient_id = $4
                           AND pa.revoked_at IS NULL
                           AND staff.is_active = true
                           AND staff.role IN ('patient_manager', 'concierge')
                     )
                 )
             )
           RETURNING id, user_id"#,
    )
    .bind(service_id)
    .bind(format!("Patient withdrew a service request: {patient_label}"))
    .bind(body)
    .bind(patient_id)
    .bind(assigned_concierge_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "notify staff of a withdrawn service request");
            return;
        }
    };
    for row in rows {
        let (Ok(notification_id), Ok(user_id)) = (
            row.try_get::<Uuid, _>("id"),
            row.try_get::<Uuid, _>("user_id"),
        ) else {
            continue;
        };
        realtime::publish_notification_event(
            state,
            user_id,
            "notification.created",
            Some(notification_id),
            serde_json::json!({
                "entity_type": "concierge_service",
                "entity_id": service_id,
            }),
        )
        .await;
    }
}
