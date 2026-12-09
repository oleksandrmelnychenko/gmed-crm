use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::patient_notice_language::Texts as PatientNoticeTexts;
use crate::routes::invoices::service_reversal;
use crate::routes::me::resolve_self_patient_id;
use crate::services::concierge_service_tasks as service_tasks;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

mod details;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/me/concierge-services",
            get(list_my_concierge_services).post(create_my_concierge_service),
        )
        .route(
            "/me/concierge-services/{service_id}/cancel",
            post(cancel_my_concierge_service),
        )
        .route(
            "/concierge-services",
            get(list_concierge_services).post(create_concierge_service),
        )
        .route(
            "/concierge-services/{service_id}",
            get(get_concierge_service).delete(delete_concierge_service),
        )
        .route(
            "/concierge-services/{service_id}/update",
            post(update_concierge_service),
        )
        .route(
            "/concierge-services/{service_id}/book-provider",
            post(book_concierge_service_provider),
        )
        .route(
            "/concierge-services/{service_id}/keep-booking",
            post(keep_concierge_service_booking),
        )
        .route(
            "/concierge-services/{service_id}/order",
            post(link_concierge_service_order),
        )
        .route(
            "/concierge-services/{service_id}/billing-reversal-options",
            get(concierge_service_billing_reversal_options),
        )
        .route(
            "/concierge-services/{service_id}/cancel-with-billing-reversal",
            post(cancel_concierge_service_with_billing_reversal),
        )
        .route(
            "/concierge-services/{service_id}/key-events",
            get(list_concierge_service_key_events).post(record_concierge_service_key_event),
        )
        .route(
            "/concierge-services/{service_id}/partner-interactions",
            get(list_concierge_service_partner_interactions)
                .post(record_concierge_service_partner_interaction),
        )
        .route(
            "/concierge-services/{service_id}/partner-interactions/{interaction_id}/apply-cost-estimate",
            post(apply_partner_quote_as_cost_estimate),
        )
        .route(
            "/tasks/{task_id}/book-provider",
            post(book_task_provider),
        )
        .route(
            "/tasks/{task_id}/key-events",
            get(list_task_key_events).post(record_task_key_event),
        )
        .route(
            "/tasks/{task_id}/partner-interactions",
            get(list_task_partner_interactions).post(record_task_partner_interaction),
        )
        .route(
            "/tasks/{task_id}/partner-interactions/{interaction_id}/apply-cost-estimate",
            post(apply_task_partner_quote_as_cost_estimate),
        )
}

#[derive(Deserialize)]
struct ListConciergeServicesQuery {
    search: Option<String>,
    patient_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    assigned_concierge_id: Option<Uuid>,
    service_kind: Option<String>,
    taxonomy_node_id: Option<Uuid>,
    status: Option<String>,
    billing_status: Option<String>,
    mine_only: Option<bool>,
    /// The services of one order, linked directly or through their visit
    /// (the order's completion confirmation names the open ones, QA final-A
    /// F4 2026-11-13).
    order_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct CreateConciergeServiceRequest {
    patient_id: Uuid,
    appointment_id: Option<Uuid>,
    /// An open order of the same patient the service belongs to (QA
    /// 2026-11-11 L1). Not with `appointment_id`: then the appointment's
    /// order counts.
    #[serde(default)]
    order_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    provider_service_id: Option<Uuid>,
    assigned_concierge_id: Option<Uuid>,
    service_kind: Option<String>,
    taxonomy_node_id: Option<Uuid>,
    title: String,
    booking_reference: Option<String>,
    vendor_name: Option<String>,
    vendor_contact: Option<String>,
    starts_at: Option<String>,
    ends_at: Option<String>,
    cost_estimate: Option<f64>,
    actual_cost: Option<f64>,
    quantity: Option<f64>,
    unit_price: Option<f64>,
    currency: Option<String>,
    /// Internal staff note; never sent to the patient (S2-1, 2026-11-11).
    service_notes: Option<String>,
    /// The only staff text the patient portal shows.
    patient_visible_note: Option<String>,
    billing_notes: Option<String>,
    /// Initial billing status: `"draft"` (default, billable) or `"waived"`
    /// (non-accounting / «не бух», CEO and PatientManager only).
    #[serde(default)]
    billing_status: Option<String>,
    /// The own fields of the service kind (restaurant, transfer, tickets);
    /// schema in `details.rs`.
    #[serde(default)]
    details: Option<serde_json::Value>,
}

#[derive(Default)]
enum NullablePatchValue {
    #[default]
    Missing,
    Null,
    Value(serde_json::Value),
}

impl NullablePatchValue {
    fn is_present(&self) -> bool {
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
struct UpdateConciergeServiceRequest {
    expected_updated_at: Option<String>,
    provider_id: NullablePatchValue,
    provider_service_id: NullablePatchValue,
    assigned_concierge_id: NullablePatchValue,
    service_kind: Option<String>,
    taxonomy_node_id: NullablePatchValue,
    title: Option<String>,
    status: Option<String>,
    billing_status: Option<String>,
    booking_reference: NullablePatchValue,
    vendor_name: NullablePatchValue,
    vendor_contact: NullablePatchValue,
    service_address: NullablePatchValue,
    starts_at: NullablePatchValue,
    ends_at: NullablePatchValue,
    cost_estimate: NullablePatchValue,
    actual_cost: NullablePatchValue,
    quantity: Option<f64>,
    unit_price: NullablePatchValue,
    currency: Option<String>,
    service_notes: NullablePatchValue,
    patient_visible_note: NullablePatchValue,
    billing_notes: NullablePatchValue,
    /// Replaces the own fields of the service kind; missing or `null`
    /// keeps them, `{}` clears them.
    details: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct DeleteConciergeServiceRequest {
    expected_updated_at: String,
}

#[derive(Deserialize)]
struct RecordConciergeServiceKeyEventRequest {
    action: String,
    responsible_user_id: Option<Uuid>,
    occurred_at: Option<String>,
    note: Option<String>,
}

#[derive(Deserialize)]
struct RecordConciergeServicePartnerInteractionRequest {
    request_id: Option<Uuid>,
    channel: String,
    direction: String,
    outcome: String,
    occurred_at: Option<String>,
    contact_person: Option<String>,
    note: Option<String>,
    quoted_cost: Option<f64>,
    quoted_currency: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BookConciergeServiceProviderRequest {
    request_id: Uuid,
    provider_id: Uuid,
    booking_state: String,
    channel: String,
    contact_person: Option<String>,
    vendor_contact: Option<String>,
    booking_reference: Option<String>,
    starts_at: String,
    ends_at: Option<String>,
    service_address: Option<String>,
    note: Option<String>,
}

#[derive(Deserialize)]
struct CreateMyConciergeServiceRequest {
    service_kind: String,
    taxonomy_node_id: Option<Uuid>,
    title: String,
    vendor_name: Option<String>,
    vendor_contact: Option<String>,
    starts_at: Option<String>,
    ends_at: Option<String>,
    /// The patient's own budget (owner 2026-11-11): stored apart from the
    /// internal `cost_estimate`, which staff overwrite; the patient sees it
    /// back. `cost_estimate` is the name older clients send.
    #[serde(alias = "cost_estimate")]
    patient_budget: Option<f64>,
    currency: Option<String>,
    /// The patient's own note; stored apart from every staff note so staff
    /// never overwrite it (`service_notes` is the name older clients send).
    #[serde(alias = "service_notes")]
    patient_note: Option<String>,
    /// The optional own fields of the service kind (restaurant, transfer,
    /// tickets) the patient filled in.
    #[serde(default)]
    details: Option<serde_json::Value>,
}

struct NonMedicalAppointmentContext {
    patient_id: Uuid,
    order_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    title: String,
    category: Option<String>,
    starts_at: Option<chrono::DateTime<chrono::Utc>>,
    ends_at: Option<chrono::DateTime<chrono::Utc>>,
}

struct ProviderServicePricing {
    provider_id: Uuid,
    taxonomy_node_id: Option<Uuid>,
    unit_price: Option<f64>,
    currency: String,
}

struct TaskServiceContext {
    assigned_to: Uuid,
    assigned_by: Uuid,
    provider_id: Option<Uuid>,
    concierge_service_id: Option<Uuid>,
    status: String,
    service_status: Option<String>,
    billing_status: String,
    currency: String,
}

pub(crate) async fn bootstrap_default_service(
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

    crate::realtime::publish_concierge_service_event(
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

pub(crate) async fn mark_services_ready_for_billing(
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

    // A cancelled service was not delivered: it stays cancelled and is not
    // handed to billing when the appointment completes. Every other service
    // is completed through its task (Q1), which hands it to billing.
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
    crate::routes::workflow_checklists::publish_checklist_item_changes(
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
            crate::realtime::publish_concierge_service_event(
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

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message
        })),
    )
        .into_response()
}

/// Checks the `details` of a request against the own fields of the service
/// kind; a refusal is coded, so the staff UI and the portal translate it.
#[allow(clippy::result_large_err)]
fn checked_details(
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

/// [`err`] with a machine-readable `code` the UI turns into its own words.
fn err_with_code(status: StatusCode, message: &str, code: &str) -> axum::response::Response {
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

async fn list_my_concierge_services(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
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

async fn create_my_concierge_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateMyConciergeServiceRequest>,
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

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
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

    // A wish for a day that has passed was taken and planned (QA 2026-11-11 V-17); today counts.
    if let Some(starts_at) = starts_at
        && crate::app_time::date_of(starts_at) < crate::app_time::today()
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
        // Coded: the portal shows it in its own language (global QA 2026-11-10).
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
    // NUMERIC(12, 2) and never negative (migration 20261111170015); NaN and
    // infinity fall outside the range too.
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
    // The optional own fields of the kind (restaurant, transfer, tickets).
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
    // The staff UI words the notification in its language from these facts.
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
                crate::realtime::publish_notification_event(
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

    crate::realtime::publish_concierge_service_event(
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

async fn cancel_my_concierge_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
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

    // Q1 / Q3: the request's task (if it already has one) is cancelled with a
    // history entry and the service follows it; an unbilled request is
    // waived.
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

            crate::realtime::publish_concierge_service_event(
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

/// Tells the service's concierge and the patient's managers that the patient
/// withdrew a portal request (concierge QA 2026-11-12 B S3-4): the same
/// recipients as the request notice, plus the assigned concierge. The
/// withdrawal is already saved; a failure is logged and changes nothing.
async fn notify_staff_of_withdrawn_request(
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
        crate::realtime::publish_notification_event(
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

async fn list_concierge_services(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListConciergeServicesQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ServicesView) {
        return e;
    }

    if let Some(ref value) = query.service_kind
        && !is_valid_service_kind(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid service_kind");
    }
    if let Some(ref value) = query.status
        && !is_valid_service_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    if let Some(ref value) = query.billing_status
        && !is_valid_billing_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid billing_status");
    }

    let mine_only = query.mine_only.unwrap_or(false);
    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let effective_assignee = if mine_only && matches!(auth.role, Role::Concierge | Role::Billing) {
        Some(auth.user_id)
    } else {
        query.assigned_concierge_id
    };

    let redact_medical = !auth.role.can_see_medical_data();
    let role_scope_mode: &str =
        if auth.role.has_full_access() || matches!(auth.role, Role::CeoAssistant | Role::Billing) {
            "all"
        } else if auth.role == Role::Concierge {
            "concierge"
        } else if access::requires_patient_assignment(auth.role) {
            "assigned"
        } else {
            "none"
        };
    let role_db_name = access::role_db_name(auth.role).unwrap_or_default();

    let sql = format!(
        r#"{SERVICE_ROW_SELECT}
           WHERE ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       CASE
                           WHEN $11::bool AND (
                               (cs.appointment_id IS NOT NULL AND COALESCE(a.appointment_type, '') <> 'non_medical')
                               OR (cs.provider_id IS NOT NULL AND COALESCE(pr.provider_type, '') <> 'non_medical')
                           ) THEN ''
                           ELSE COALESCE(cs.title, '')
                       END,
                       CASE
                           WHEN $11::bool AND cs.provider_id IS NOT NULL AND COALESCE(pr.provider_type, '') <> 'non_medical' THEN ''
                           ELSE concat_ws(' ',
                               cs.booking_reference, cs.vendor_name, cs.vendor_contact,
                               pr.name, sc.service_name,
                               ptn.code, ptn.name_de, ptn.name_ru
                           )
                       END,
                       CASE
                           WHEN $11::bool AND (
                               (cs.appointment_id IS NOT NULL AND COALESCE(a.appointment_type, '') <> 'non_medical')
                               OR (cs.provider_id IS NOT NULL AND COALESCE(pr.provider_type, '') <> 'non_medical')
                           ) THEN ''
                           ELSE concat_ws(' ',
                               cs.service_notes, cs.patient_request_note, cs.patient_visible_note
                           )
                       END,
                       cs.billing_notes,
                       CASE
                           WHEN $11::bool AND cs.appointment_id IS NOT NULL AND COALESCE(a.appointment_type, '') <> 'non_medical' THEN ''
                           ELSE COALESCE(a.title, '')
                       END,
                       u.name,
                       p.first_name, p.last_name, p.patient_id
                     )) LIKE de_normalize($1))
             AND ($2::uuid IS NULL OR cs.patient_id = $2)
             AND ($3::uuid IS NULL OR cs.appointment_id = $3)
             AND (
                 $4::uuid IS NULL
                 OR (
                     cs.provider_id = $4
                     AND (NOT $11::bool OR COALESCE(pr.provider_type, '') = 'non_medical')
                 )
             )
             AND ($5::uuid IS NULL OR cs.assigned_concierge_id = $5)
             AND ($6::text IS NULL OR cs.service_kind = $6)
             AND ($7::text IS NULL OR cs.status = $7)
             AND ($8::text IS NULL OR cs.billing_status = $8)
             AND (
                $9::uuid IS NULL
                OR (
                    (NOT $11::bool OR cs.provider_id IS NULL OR COALESCE(pr.provider_type, '') = 'non_medical')
                    AND EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE n.id = $9

                            UNION ALL

                            SELECT child.id
                            FROM provider_taxonomy_nodes child
                            JOIN selected_taxonomy parent
                              ON child.parent_id = parent.id
                        )
                        SELECT 1
                        FROM selected_taxonomy st
                        WHERE st.id = cs.taxonomy_node_id
                    )
                )
             )
             AND ($10::uuid IS NULL OR COALESCE(cs.order_id, a.order_id) = $10)
             -- Apply role scope BEFORE LIMIT 200 so assigned patients' services
             -- are never truncated by newer services of other patients.
             AND (
                 $12::text = 'all'
                 OR ($12::text = 'concierge' AND (
                     cs.assigned_concierge_id = $13
                     OR EXISTS (
                         SELECT 1 FROM patient_assignments pa
                         WHERE pa.patient_id = cs.patient_id
                           AND pa.user_id = $13
                           AND pa.revoked_at IS NULL
                     )
                 ))
                 OR ($12::text = 'assigned' AND EXISTS (
                     SELECT 1 FROM patient_assignments pa
                     WHERE pa.patient_id = cs.patient_id
                       AND pa.user_id = $13
                       AND pa.revoked_at IS NULL
                 ))
             )
             AND (
                 $14::text = 'ceo'
                 OR NOT EXISTS (
                     SELECT 1 FROM staff_user_access_rules rar
                     WHERE rar.user_id = $13
                       AND rar.granted_for_role = $14
                       AND rar.resource_type = 'patient'
                       AND rar.capability = 'view'
                       AND rar.effect = 'deny'
                       AND rar.revoked_at IS NULL
                       AND rar.valid_from <= now()
                       AND (rar.valid_until IS NULL OR rar.valid_until > now())
                       AND (rar.scope_type = 'all' OR (rar.scope_type = 'record' AND rar.resource_id = cs.patient_id))
                 )
             )
           ORDER BY COALESCE(cs.starts_at, cs.created_at) DESC, cs.created_at DESC
           LIMIT 200"#
    );
    let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(search_pattern)
        .bind(query.patient_id)
        .bind(query.appointment_id)
        .bind(query.provider_id)
        .bind(effective_assignee)
        .bind(query.service_kind)
        .bind(query.status)
        .bind(query.billing_status)
        .bind(query.taxonomy_node_id)
        .bind(query.order_id)
        .bind(redact_medical)
        .bind(role_scope_mode)
        .bind(auth.user_id)
        .bind(role_db_name)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, "list concierge services");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let patient_id: Uuid = match row.try_get("patient_id") {
            Ok(value) => value,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
        };
        let assigned_concierge_id = row
            .try_get::<Option<Uuid>, _>("assigned_concierge_id")
            .unwrap_or_default();
        match can_read_service(&state, &auth, patient_id, assigned_concierge_id).await {
            Ok(true) => items.push(build_service_json_for_actor(&row, &auth)),
            Ok(false) => {}
            Err(resp) => return resp,
        }
    }

    Json(items).into_response()
}

async fn get_concierge_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Concierge,
        Role::Billing,
    ]) {
        return e;
    }

    match load_service_row(&state, service_id).await {
        Ok(Some(row)) => {
            let patient_id: Uuid = match row.try_get("patient_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let assigned_concierge_id = row
                .try_get::<Option<Uuid>, _>("assigned_concierge_id")
                .unwrap_or_default();
            match can_read_service(&state, &auth, patient_id, assigned_concierge_id).await {
                Ok(true) => Json(build_service_json_for_actor(&row, &auth)).into_response(),
                Ok(false) => err(StatusCode::FORBIDDEN, "Insufficient permissions"),
                Err(resp) => resp,
            }
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => resp,
    }
}

async fn delete_concierge_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<DeleteConciergeServiceRequest>,
) -> axum::response::Response {
    if let Err(response) =
        auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge])
    {
        return response;
    }

    let expected_updated_at = match chrono::DateTime::parse_from_rfc3339(&body.expected_updated_at)
    {
        Ok(value) => value.with_timezone(&chrono::Utc),
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "expected_updated_at must be an RFC3339 timestamp",
            );
        }
    };

    let existing = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    let patient_id = match existing.try_get::<Uuid, _>("patient_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let assigned_concierge_id = existing
        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
        .unwrap_or_default();
    match can_access_service(&state, &auth, patient_id, assigned_concierge_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let billing_status = existing
        .try_get::<String, _>("billing_status")
        .unwrap_or_else(|_| "draft".to_string());
    if !matches!(billing_status.as_str(), "draft" | "waived") {
        return err(
            StatusCode::CONFLICT,
            "Concierge service with financial activity cannot be deleted",
        );
    }

    let has_expenses = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM concierge_expense_submissions e
               WHERE e.concierge_service_id = $1
                  OR e.task_id IN (SELECT t.id FROM tasks t WHERE t.concierge_service_id = $1)
           )"#,
    )
    .bind(service_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "check concierge service expenses before delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if has_expenses {
        return err(
            StatusCode::CONFLICT,
            "Concierge service with expense history cannot be deleted",
        );
    }
    // Key custody and partner contacts are append-only history (who held the
    // key, what the partner confirmed); deleting the service would delete it.
    let has_history = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
                   SELECT 1 FROM concierge_service_key_events ke
                   WHERE ke.concierge_service_id = $1
                      OR ke.task_id IN (SELECT t.id FROM tasks t WHERE t.concierge_service_id = $1)
               )
               OR EXISTS (
                   SELECT 1 FROM concierge_service_partner_interactions pi
                   WHERE pi.concierge_service_id = $1
                      OR pi.task_id IN (SELECT t.id FROM tasks t WHERE t.concierge_service_id = $1)
               )"#,
    )
    .bind(service_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "check concierge service history before delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if has_history {
        return err(
            StatusCode::CONFLICT,
            "Concierge service with key custody or partner history cannot be deleted; cancel it instead",
        );
    }

    let result = match sqlx::query(
        r#"DELETE FROM concierge_services
           WHERE id = $1
             AND updated_at = $2"#,
    )
    .bind(service_id)
    .bind(expected_updated_at)
    .execute(&state.db)
    .await
    {
        Ok(result) => result,
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23503") => {
            return err(
                StatusCode::CONFLICT,
                "Concierge service has related financial records and cannot be deleted",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "delete concierge service");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if result.rows_affected() == 0 {
        return err(
            StatusCode::CONFLICT,
            "Concierge service changed since it was opened. Refresh and try again",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "delete_concierge_service",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "patient_id": patient_id,
            "assigned_concierge_id": assigned_concierge_id,
        }),
    ));
    crate::realtime::publish_deleted_concierge_service_event(
        &state,
        Some(auth.user_id),
        service_id,
        patient_id,
        assigned_concierge_id,
        serde_json::json!({
            "patient_id": patient_id,
            "assigned_concierge_id": assigned_concierge_id,
        }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

/// Q4: a partner booking whose appointment was cancelled is not cancelled
/// automatically. Someone who runs services decides: cancel the service
/// (through its task) or keep the booking here, which clears the flag.
#[derive(Deserialize)]
struct CancelWithBillingReversalRequest {
    reason: String,
    /// The order line that billed the service; `None` when it was billed
    /// outside GMED (only the service's billing state is reversed).
    order_leistung_id: Option<Uuid>,
    /// Confirms the credit note for a line on a released invoice.
    issue_credit_note: Option<bool>,
}

const SERVICE_NOT_BILLED_CODE: &str = "concierge_service_not_billed";

/// Order lines of the service's patient that can have billed it: service and
/// logistics lines (no medical appointment, interpreter report or medical
/// provider), not cancelled; lines of the service's own order first.
const BILLING_REVERSAL_CANDIDATES_SQL: &str = r#"SELECT line.id, line.order_id, orders.order_number
    FROM order_leistungen line
    JOIN orders ON orders.id = line.order_id
    LEFT JOIN providers provider ON provider.id = line.provider_id
    WHERE orders.patient_id = $1
      AND line.status <> 'cancelled'
      AND line.source_medical_appointment_id IS NULL
      AND line.source_interpreter_report_id IS NULL
      AND line.doctor_id IS NULL
      AND (line.provider_id IS NULL OR provider.provider_type = 'non_medical')"#;

/// What cancelling a billed service with its billing reversed involves: the
/// order lines that can have billed it, each with what its cancellation does
/// (plain cancellation or credit note with amount).
async fn concierge_service_billing_reversal_options(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Billing])
    {
        return response;
    }
    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_operational_service_access(&state, &auth, &service).await {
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
        match service_reversal::preview_order_service_reversal(&mut conn, line_id).await {
            Ok(Some(preview)) => {
                let mut value = preview.to_json();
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
        "can_issue_credit_note": service_reversal::can_issue_credit_notes(&auth),
        "order_lines": lines,
    }))
    .into_response()
}

/// Cancels a billed or settled service and reverses its billing in one
/// transaction (owner decision 2026-09-29): the chosen order line is
/// cancelled (with a credit note when a released invoice bills it — CEO or
/// billing only), the service's billing becomes `reversed` with who, when,
/// why and which line, and the service is cancelled through its task under
/// the work-center rules (author or a higher role).
async fn cancel_concierge_service_with_billing_reversal(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<CancelWithBillingReversalRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Billing])
    {
        return response;
    }
    let reason = body.reason.trim();
    if !service_reversal::is_valid_reason(reason) {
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
    if let Err(response) = ensure_operational_service_access(&state, &auth, &service).await {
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
    // The task is locked before its service, in the order of the work center.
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

    // Refuse to mark a service `reversed` if it is billed directly on an open
    // F-C8 invoice (`invoice_concierge_service_lines`) that has neither been
    // cancelled nor 100% credited.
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
        match service_reversal::reverse_order_service_in_tx(
            &mut tx,
            &service_reversal::ReverseServiceRequest {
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
    let discard = |reversal: Option<service_reversal::ServiceReversal>| async move {
        if let Some(mut reversal) = reversal {
            reversal.discard_documents().await;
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
        // A legacy service in a medical context without a task.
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

    // QA 2026-12-08 T7-05: the calendar slot the order plan made for it.
    let cancelled_slot = match crate::routes::appointments::cancel_slot_of_cancelled_service_in_tx(
        &mut tx,
        service_id,
        auth.user_id,
    )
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
        .map(|value| value.credit_notes_json())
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
        reversal.publish(&state, auth.user_id).await;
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
    crate::realtime::publish_concierge_service_event(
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
                        "order_leistung": reversal.as_ref().map(|value| value.to_json()),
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

async fn keep_concierge_service_booking(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) =
        auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge])
    {
        return response;
    }
    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_operational_service_access(&state, &auth, &service).await {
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
    crate::realtime::publish_concierge_service_event(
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
struct LinkConciergeServiceOrderRequest {
    /// The open order of the service's patient; `null` removes the link.
    order_id: Option<Uuid>,
}

/// Links a concierge service to an order of its patient, or removes the link
/// (QA 2026-11-11 L1): a booking made on the Services page then counts for the
/// order's «non-medical services» planning and execution gates. A service
/// with a non-medical appointment belongs to the appointment's order.
async fn link_concierge_service_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<LinkConciergeServiceOrderRequest>,
) -> axum::response::Response {
    if let Err(response) =
        auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge])
    {
        return response;
    }
    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_operational_service_access(&state, &auth, &service).await {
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
        && let Err(response) = validate_service_order(&state, patient_id, order_id).await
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
    crate::realtime::publish_concierge_service_event(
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

/// An order a concierge service may be linked to: one of the same patient
/// that is still open and not paused (a paused order takes no new services,
/// QA T2-34).
async fn validate_service_order(
    state: &AppState,
    patient_id: Uuid,
    order_id: Uuid,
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
        Some("paused") => Err(crate::routes::orders::order_paused_for_new_work()),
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

async fn book_concierge_service_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<BookConciergeServiceProviderRequest>,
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
        return super::contracts::coded_err(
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
        ensure_operational_service_access(&state, &auth, &service_for_access).await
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
    match can_access_service(&state, &auth, patient_id, assigned_concierge_id).await {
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
    // The booking turns the service task into a calendar event and starts
    // it; a closed or archived task is not reopened behind the work center's
    // back, and a task with sub-tasks cannot become an event.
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
        r#"SELECT name, phone, email, address_supplement, address_street, address_city, address_country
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
    let provider_address = [
        provider
            .try_get::<Option<String>, _>("address_supplement")
            .unwrap_or_default(),
        provider
            .try_get::<Option<String>, _>("address_street")
            .unwrap_or_default(),
        provider
            .try_get::<Option<String>, _>("address_city")
            .unwrap_or_default(),
        provider
            .try_get::<Option<String>, _>("address_country")
            .unwrap_or_default(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|value| normalize_optional_text(Some(&value)))
    .collect::<Vec<_>>()
    .join(", ");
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
    crate::realtime::publish_concierge_service_event(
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
            // The patient hears of the booking and of its confirmation like of
            // any other status change (concierge QA 2026-11-12 D-3 / B S2-1).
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

async fn list_concierge_service_key_events(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
        return e;
    }

    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_operational_service_access(&state, &auth, &service).await {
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

async fn record_concierge_service_key_event(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<RecordConciergeServiceKeyEventRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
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
    if let Err(resp) = ensure_operational_service_access(&state, &auth, &service).await {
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
    crate::realtime::publish_concierge_service_event(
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

async fn list_concierge_service_partner_interactions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> axum::response::Response {
    // The CEO Assistant reads every service, read-only (owner decision
    // 2026-10-11, QA final-C S3-C5; `can_read_service`).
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
        && let Err(resp) = ensure_operational_service_access(&state, &auth, &service).await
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

async fn record_concierge_service_partner_interaction(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<RecordConciergeServicePartnerInteractionRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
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
    if let Err(resp) = ensure_operational_service_access(&state, &auth, &service).await {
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
    crate::realtime::publish_concierge_service_event(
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

async fn apply_partner_quote_as_cost_estimate(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, interaction_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
        return e;
    }

    let service = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_operational_service_access(&state, &auth, &service).await {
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
    // An approved receipt locks the costs for the concierge (QA 2026-12-08 T7-04).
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
    crate::realtime::publish_concierge_service_event(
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

async fn book_task_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
    Json(body): Json<BookConciergeServiceProviderRequest>,
) -> axum::response::Response {
    if let Err(response) = require_service_task_write(&auth) {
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
        return super::contracts::coded_err(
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

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "begin task provider booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let task_row = match sqlx::query(
        r#"SELECT t.id, t.assigned_to, t.assigned_by, t.provider_id, t.concierge_service_id,
                  t.status, t.service_status,
                  COALESCE(cs.billing_status, t.billing_status) AS billing_status,
                  t.currency,
                  t.archived_at IS NOT NULL AS archived
           FROM tasks t
           LEFT JOIN concierge_services cs ON cs.id = t.concierge_service_id
           WHERE t.id = $1 AND t.deleted_at IS NULL
           FOR UPDATE OF t"#,
    )
    .bind(task_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Task not found"),
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "lock task for provider booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let task = match task_service_context(&task_row) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match can_access_task_service(&state, &auth, task_id, &task, true).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    if task_row.try_get::<bool, _>("archived").unwrap_or(false) {
        return err(
            StatusCode::CONFLICT,
            "Restore the archived task before booking a provider",
        );
    }
    if matches!(task.status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Completed or cancelled task cannot be booked",
        );
    }
    // The service before the booking: the patient is told what changed.
    let service_before = match task.concierge_service_id {
        Some(service_id) => load_service_row(&state, service_id).await.ok().flatten(),
        None => None,
    };
    if matches!(
        task.billing_status.as_str(),
        "billed" | "settled" | "waived" | "reversed"
    ) {
        return err(StatusCode::CONFLICT, "Closed billing task cannot be booked");
    }
    match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM tasks WHERE parent_task_id = $1 AND deleted_at IS NULL)",
    )
    .bind(task_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(false) => {}
        Ok(true) => {
            return err(
                StatusCode::CONFLICT,
                "A task with sub-tasks cannot become a booked event",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "check sub-tasks before provider booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    let expected_outcome = if body.booking_state == "confirmed" {
        "booking_confirmed"
    } else {
        "booking_requested"
    };
    let existing_request = match sqlx::query(
        r#"SELECT id, provider_id, outcome
           FROM concierge_service_partner_interactions
           WHERE task_id = $1 AND request_id = $2"#,
    )
    .bind(task_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, request_id = %body.request_id, "load task booking request");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(existing) = existing_request {
        if existing.try_get::<Uuid, _>("provider_id").ok() != Some(body.provider_id)
            || existing.try_get::<String, _>("outcome").unwrap_or_default() != expected_outcome
        {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another booking operation",
            );
        }
        let interaction_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        if let Err(error) = transaction.commit().await {
            tracing::error!(error = %error, task_id = %task_id, "finish idempotent task booking");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        return match load_task_service_row(&state, task_id).await {
            Ok(Some(row)) => Json(serde_json::json!({
                "task": build_task_service_json(&row),
                "interaction_id": interaction_id,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Task not found"),
            Err(response) => response,
        };
    }

    let current_service_status = task.service_status.as_deref().unwrap_or("planned");
    if !matches!(current_service_status, "planned" | "booked") {
        return err(
            StatusCode::CONFLICT,
            "Only planned or booked tasks can enter the booking flow",
        );
    }
    if current_service_status == "booked" && body.booking_state == "requested" {
        return err(
            StatusCode::CONFLICT,
            "Booking was already requested; confirm it instead",
        );
    }
    if task
        .provider_id
        .is_some_and(|value| value != body.provider_id)
    {
        return err(
            StatusCode::CONFLICT,
            "Task is already linked to a different provider",
        );
    }

    let provider = match sqlx::query(
        r#"SELECT name, phone, email, address_supplement, address_street, address_city, address_country
           FROM providers
           WHERE id = $1 AND provider_type = 'non_medical' AND is_active = true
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
            tracing::error!(error = %error, provider_id = %body.provider_id, "load task booking provider");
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
    let provider_address = [
        provider
            .try_get::<Option<String>, _>("address_supplement")
            .unwrap_or_default(),
        provider
            .try_get::<Option<String>, _>("address_street")
            .unwrap_or_default(),
        provider
            .try_get::<Option<String>, _>("address_city")
            .unwrap_or_default(),
        provider
            .try_get::<Option<String>, _>("address_country")
            .unwrap_or_default(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|value| normalize_optional_text(Some(&value)))
    .collect::<Vec<_>>()
    .join(", ");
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

    let next_service_status = if body.booking_state == "confirmed" {
        "confirmed"
    } else {
        "booked"
    };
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
    .bind(next_service_status)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(error = %error, task_id = %task_id, "update task provider booking");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    // Booking starts an open task; a task waiting for review or on hold keeps
    // its work-center status. The start is part of the task history.
    if task.status == "open"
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
        }))
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(error = %error, task_id = %task_id, "record task start on provider booking");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Some(service_id) = task.concierge_service_id
        && let Err(error) = sqlx::query(
            r#"UPDATE concierge_services
               SET provider_id = $2, vendor_name = COALESCE(NULLIF(btrim(vendor_name), ''), $3), vendor_contact = $4,
                   booking_reference = $5, starts_at = $6, ends_at = $7,
                   service_address = $8, status = $9, updated_at = now()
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
        .bind(next_service_status)
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(error = %error, task_id = %task_id, service_id = %service_id, "sync legacy service booking");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let interaction_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO concierge_service_partner_interactions (
               task_id, concierge_service_id, provider_id, request_id, channel,
               direction, outcome, occurred_at, contact_person, note, recorded_by
           ) VALUES ($1, $2, $3, $4, $5, 'outbound', $6, now(), $7, $8, $9)
           RETURNING id"#,
    )
    .bind(task_id)
    .bind(task.concierge_service_id)
    .bind(body.provider_id)
    .bind(body.request_id)
    .bind(&body.channel)
    .bind(expected_outcome)
    .bind(contact_person.as_deref())
    .bind(note.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "record task booking interaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, task_id = %task_id, "commit task provider booking");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "book_task_provider",
        Some(auth.user_id),
        "task",
        Some(task_id),
        serde_json::json!({
            "provider_id": body.provider_id,
            "booking_state": body.booking_state,
            "service_status": next_service_status,
            "interaction_id": interaction_id,
        }),
    ));
    crate::realtime::publish_task_event(
        &state,
        Some(auth.user_id),
        if next_service_status == "confirmed" {
            "task.booking_confirmed"
        } else {
            "task.booking_requested"
        },
        task_id,
        serde_json::json!({
            "provider_id": body.provider_id,
            "service_status": next_service_status,
            "interaction_id": interaction_id,
        }),
    )
    .await;
    if let (Some(service_id), Some(before)) = (task.concierge_service_id, service_before.as_ref())
        && let Ok(Some(after)) = load_service_row(&state, service_id).await
    {
        notify_patient_of_service_change(&state, before, &after, auth.user_id).await;
    }

    match load_task_service_row(&state, task_id).await {
        Ok(Some(row)) => Json(serde_json::json!({
            "task": build_task_service_json(&row),
            "interaction_id": interaction_id,
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Task not found"),
        Err(response) => response,
    }
}

async fn list_task_key_events(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
) -> axum::response::Response {
    let task_row = match load_task_service_row(&state, task_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Task not found"),
        Err(response) => return response,
    };
    let task = match task_service_context(&task_row) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match can_access_task_service(&state, &auth, task_id, &task, false).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    if !is_key_task_row(&task_row) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Key custody is available only for key-related tasks",
        );
    }
    match sqlx::query(
        r#"SELECT event.id, event.task_id, event.concierge_service_id, event.action,
                  event.responsible_user_id, responsible.name AS responsible_user_name,
                  event.occurred_at, event.note, event.recorded_by,
                  recorder.name AS recorded_by_name, event.created_at
           FROM concierge_service_key_events event
           JOIN users responsible ON responsible.id = event.responsible_user_id
           JOIN users recorder ON recorder.id = event.recorded_by
           WHERE event.task_id = $1
           ORDER BY event.occurred_at, event.created_at, event.id"#,
    )
    .bind(task_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(rows.iter().map(build_key_event_json).collect::<Vec<_>>()).into_response(),
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "list task key events");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load key custody history",
            )
        }
    }
}

async fn record_task_key_event(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
    Json(body): Json<RecordConciergeServiceKeyEventRequest>,
) -> axum::response::Response {
    if let Err(response) = require_service_task_write(&auth) {
        return response;
    }
    if !is_valid_key_action(&body.action) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid key action");
    }
    let task_row = match load_task_service_row(&state, task_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Task not found"),
        Err(response) => return response,
    };
    let task = match task_service_context(&task_row) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match can_access_task_service(&state, &auth, task_id, &task, true).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    if !is_key_task_row(&task_row) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Key custody is available only for key-related tasks",
        );
    }
    let responsible_user_id = body.responsible_user_id.unwrap_or(auth.user_id);
    if auth.role == Role::Concierge && responsible_user_id != auth.user_id {
        return err(
            StatusCode::FORBIDDEN,
            "Concierge can only record their own key custody",
        );
    }
    let responsible_user_name = match load_active_task_staff_name(&state, responsible_user_id).await
    {
        Ok(Some(name)) => name,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "responsible_user_id must reference active staff",
            );
        }
        Err(response) => return response,
    };
    let recorded_by_name = if responsible_user_id == auth.user_id {
        responsible_user_name.clone()
    } else {
        match load_active_task_staff_name(&state, auth.user_id).await {
            Ok(Some(name)) => name,
            Ok(None) => return err(StatusCode::FORBIDDEN, "Recorder is not active staff"),
            Err(response) => return response,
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
    let current_status = task_row
        .try_get::<Option<String>, _>("key_status")
        .unwrap_or_default();
    let current_status_at = task_row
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

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "begin task key event");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record key custody",
            );
        }
    };
    let update = sqlx::query(
        r#"UPDATE tasks
           SET key_status = $2, key_responsible_user_id = $3,
               key_status_at = $4, updated_at = now()
           WHERE id = $1 AND deleted_at IS NULL
             AND key_status IS NOT DISTINCT FROM $5
             AND key_status_at IS NOT DISTINCT FROM $6"#,
    )
    .bind(task_id)
    .bind(&body.action)
    .bind(responsible_user_id)
    .bind(occurred_at)
    .bind(current_status.as_deref())
    .bind(current_status_at)
    .execute(&mut *transaction)
    .await;
    match update {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::CONFLICT,
                "Key custody changed; refresh before recording another action",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "update task key state");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record key custody",
            );
        }
    }
    if let Some(service_id) = task.concierge_service_id
        && let Err(error) = sqlx::query(
            r#"UPDATE concierge_services
               SET key_status = $2, key_responsible_user_id = $3,
                   key_status_at = $4, updated_at = now()
               WHERE id = $1"#,
        )
        .bind(service_id)
        .bind(&body.action)
        .bind(responsible_user_id)
        .bind(occurred_at)
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(error = %error, task_id = %task_id, service_id = %service_id, "sync legacy service key state");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record key custody",
        );
    }
    let event = match sqlx::query(
        r#"INSERT INTO concierge_service_key_events (
               task_id, concierge_service_id, action, responsible_user_id,
               occurred_at, note, recorded_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7)
           RETURNING id, created_at"#,
    )
    .bind(task_id)
    .bind(task.concierge_service_id)
    .bind(&body.action)
    .bind(responsible_user_id)
    .bind(occurred_at)
    .bind(note.as_deref())
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "insert task key event");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record key custody",
            );
        }
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, task_id = %task_id, "commit task key event");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record key custody",
        );
    }
    let event_id = event.try_get::<Uuid, _>("id").unwrap_or_default();
    let created_at = event
        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    state.audit_sender.try_send(audit::domain_event(
        "record_task_key_event",
        Some(auth.user_id),
        "task",
        Some(task_id),
        serde_json::json!({
            "event_id": event_id,
            "action": &body.action,
            "responsible_user_id": responsible_user_id,
            "occurred_at": occurred_at.to_rfc3339(),
        }),
    ));
    crate::realtime::publish_task_event(
        &state,
        Some(auth.user_id),
        "task.key_updated",
        task_id,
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
            "task_id": task_id,
            "concierge_service_id": task.concierge_service_id,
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

async fn list_task_partner_interactions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
) -> axum::response::Response {
    let task_row = match load_task_service_row(&state, task_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Task not found"),
        Err(response) => return response,
    };
    let task = match task_service_context(&task_row) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match can_access_task_service(&state, &auth, task_id, &task, false).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    if let Err(response) = load_task_non_medical_partner_id(&state, &task).await {
        return response;
    }
    match sqlx::query(
        r#"SELECT interaction.id, interaction.task_id,
                  interaction.concierge_service_id, interaction.provider_id,
                  provider.name AS provider_name, interaction.channel,
                  interaction.direction, interaction.outcome, interaction.occurred_at,
                  interaction.contact_person, interaction.note, interaction.quoted_cost,
                  interaction.quoted_currency,
                  decision.applied_at AS applied_as_cost_estimate_at,
                  decision.applied_by, applier.name AS applied_by_name,
                  interaction.recorded_by, recorder.name AS recorded_by_name,
                  interaction.created_at
           FROM concierge_service_partner_interactions interaction
           JOIN providers provider
             ON provider.id = interaction.provider_id
            AND provider.provider_type = 'non_medical'
            AND provider.is_active = true
           JOIN users recorder ON recorder.id = interaction.recorded_by
           LEFT JOIN concierge_service_cost_estimate_decisions decision
             ON decision.partner_interaction_id = interaction.id
           LEFT JOIN users applier ON applier.id = decision.applied_by
           WHERE interaction.task_id = $1
           ORDER BY interaction.occurred_at, interaction.created_at, interaction.id"#,
    )
    .bind(task_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(build_partner_interaction_json)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "list task partner interactions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load partner interaction history",
            )
        }
    }
}

async fn record_task_partner_interaction(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
    Json(body): Json<RecordConciergeServicePartnerInteractionRequest>,
) -> axum::response::Response {
    if let Err(response) = require_service_task_write(&auth) {
        return response;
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
        return err(
            StatusCode::CONFLICT,
            "Use the provider booking endpoint for booking lifecycle outcomes",
        );
    }
    let task_row = match load_task_service_row(&state, task_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Task not found"),
        Err(response) => return response,
    };
    let task = match task_service_context(&task_row) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match can_access_task_service(&state, &auth, task_id, &task, true).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let provider_id = match load_task_non_medical_partner_id(&state, &task).await {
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
        let value = body
            .quoted_currency
            .unwrap_or_else(|| task.currency.clone());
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
    let recorder_name = match load_active_task_staff_name(&state, auth.user_id).await {
        Ok(Some(name)) => name,
        Ok(None) => return err(StatusCode::FORBIDDEN, "Recorder is not active staff"),
        Err(response) => return response,
    };
    let request_id = body.request_id.unwrap_or_else(Uuid::new_v4);
    let interaction = match sqlx::query(
        r#"INSERT INTO concierge_service_partner_interactions (
               task_id, concierge_service_id, provider_id, request_id, channel,
               direction, outcome, occurred_at, contact_person, note,
               quoted_cost, quoted_currency, recorded_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
           ON CONFLICT (task_id, request_id)
           DO UPDATE SET request_id = EXCLUDED.request_id
           RETURNING id, created_at"#,
    )
    .bind(task_id)
    .bind(task.concierge_service_id)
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
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, provider_id = %provider_id, "record task partner interaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record partner interaction",
            );
        }
    };
    let interaction_id = interaction.try_get::<Uuid, _>("id").unwrap_or_default();
    let created_at = interaction
        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let provider_name = task_row
        .try_get::<Option<String>, _>("provider_name")
        .unwrap_or_default()
        .unwrap_or_default();
    state.audit_sender.try_send(audit::domain_event(
        "record_task_partner_interaction",
        Some(auth.user_id),
        "task",
        Some(task_id),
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
    crate::realtime::publish_task_event(
        &state,
        Some(auth.user_id),
        "task.partner_interaction_recorded",
        task_id,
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
        "concierge_service_id": task.concierge_service_id,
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

async fn apply_task_partner_quote_as_cost_estimate(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, interaction_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = require_service_task_write(&auth) {
        return response;
    }
    let task_row = match load_task_service_row(&state, task_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Task not found"),
        Err(response) => return response,
    };
    let task = match task_service_context(&task_row) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match can_access_task_service(&state, &auth, task_id, &task, true).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let provider_id = match load_task_non_medical_partner_id(&state, &task).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let applied_by_name = match load_active_task_staff_name(&state, auth.user_id).await {
        Ok(Some(name)) => name,
        Ok(None) => return err(StatusCode::FORBIDDEN, "User is not active staff"),
        Err(response) => return response,
    };
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, interaction_id = %interaction_id, "begin task partner quote application");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply partner quote",
            );
        }
    };
    let quote = match sqlx::query(
        r#"SELECT interaction.provider_id, interaction.quoted_cost,
                  interaction.quoted_currency, interaction.concierge_service_id,
                  decision.id AS decision_id, task.currency,
                  COALESCE(cs.billing_status, task.billing_status) AS billing_status,
                  task.status
           FROM concierge_service_partner_interactions interaction
           JOIN tasks task ON task.id = interaction.task_id
           LEFT JOIN concierge_services cs ON cs.id = task.concierge_service_id
           LEFT JOIN concierge_service_cost_estimate_decisions decision
             ON decision.partner_interaction_id = interaction.id
           WHERE interaction.id = $1 AND interaction.task_id = $2
             AND task.deleted_at IS NULL
           FOR UPDATE OF interaction, task"#,
    )
    .bind(interaction_id)
    .bind(task_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Partner quote not found"),
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, interaction_id = %interaction_id, "lock task partner quote");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply partner quote",
            );
        }
    };
    if quote.try_get::<Uuid, _>("provider_id").ok() != Some(provider_id) {
        return err(
            StatusCode::CONFLICT,
            "Partner quote does not match the task provider",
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
    let task_currency = quote
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    if quoted_currency != task_currency {
        return err(
            StatusCode::CONFLICT,
            "Partner quote currency must match the task currency",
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
            "Closed or billed task costs cannot be changed",
        );
    }
    // An approved receipt locks the costs for the concierge (QA 2026-12-08 T7-04).
    if service_tasks::posted_receipt_locks(auth.role) {
        match service_tasks::has_posted_receipt(
            &mut transaction,
            task.concierge_service_id,
            Some(task_id),
        )
        .await
        {
            Ok(true) => return service_tasks::receipt_posted_response(),
            Ok(false) => {}
            Err(error) => {
                tracing::error!(error = %error, task_id = %task_id, interaction_id = %interaction_id, "check posted receipts before a task partner quote");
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
    .bind(task.concierge_service_id)
    .bind(interaction_id)
    .bind(quoted_cost)
    .bind(&task_currency)
    .bind(auth.user_id)
    .bind(applied_at)
    .execute(&mut *transaction)
    .await
    {
        Ok(_) => {}
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23505") => {
            return err(StatusCode::CONFLICT, "Partner quote was already applied");
        }
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, interaction_id = %interaction_id, "mark task partner quote applied");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to apply partner quote",
            );
        }
    }
    if let Err(error) =
        sqlx::query("UPDATE tasks SET cost_estimate = $2, updated_at = now() WHERE id = $1")
            .bind(task_id)
            .bind(quoted_cost)
            .execute(&mut *transaction)
            .await
    {
        tracing::error!(error = %error, task_id = %task_id, interaction_id = %interaction_id, "apply partner quote to task");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply partner quote",
        );
    }
    if let Some(service_id) = task.concierge_service_id
        && let Err(error) = sqlx::query(
            "UPDATE concierge_services SET cost_estimate = $2, updated_at = now() WHERE id = $1",
        )
        .bind(service_id)
        .bind(quoted_cost)
        .execute(&mut *transaction)
        .await
    {
        if let Some(response) = service_tasks::service_state_error_response(&error) {
            return response;
        }
        tracing::error!(error = %error, task_id = %task_id, service_id = %service_id, "sync legacy service cost estimate");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply partner quote",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, task_id = %task_id, interaction_id = %interaction_id, "commit task partner quote application");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply partner quote",
        );
    }
    state.audit_sender.try_send(audit::domain_event(
        "apply_task_partner_quote_as_cost_estimate",
        Some(auth.user_id),
        "task",
        Some(task_id),
        serde_json::json!({
            "interaction_id": interaction_id,
            "provider_id": provider_id,
            "cost_estimate": quoted_cost,
            "currency": task_currency,
        }),
    ));
    crate::realtime::publish_task_event(
        &state,
        Some(auth.user_id),
        "task.cost_estimate_applied",
        task_id,
        serde_json::json!({
            "interaction_id": interaction_id,
            "cost_estimate": quoted_cost,
            "currency": task_currency,
        }),
    )
    .await;
    Json(serde_json::json!({
        "interaction_id": interaction_id,
        "cost_estimate": quoted_cost.round_cents().to_string(),
        "currency": task_currency,
        "applied_as_cost_estimate_at": applied_at.to_rfc3339(),
        "applied_by": auth.user_id,
        "applied_by_name": applied_by_name,
    }))
    .into_response()
}

async fn create_concierge_service(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateConciergeServiceRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
        return e;
    }

    if body.title.trim().is_empty() || body.title.len() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service title is required (max 255)",
        );
    }
    if let Some(resp) = overlong_service_text(&[
        (
            "booking_reference",
            body.booking_reference.as_deref(),
            None,
            BOOKING_REFERENCE_MAX_CHARS,
        ),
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
            "service_notes",
            body.service_notes.as_deref(),
            None,
            SERVICE_NOTE_MAX_CHARS,
        ),
        (
            "patient_visible_note",
            body.patient_visible_note.as_deref(),
            None,
            NOTE_FOR_PATIENT_MAX_CHARS,
        ),
        (
            "billing_notes",
            body.billing_notes.as_deref(),
            None,
            BILLING_NOTE_MAX_CHARS,
        ),
    ]) {
        return resp;
    }

    let appointment_ctx = match body.appointment_id {
        Some(appointment_id) => {
            match load_non_medical_appointment_context(&state, appointment_id).await {
                Ok(Some(ctx)) => Some(ctx),
                Ok(None) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "appointment_id must reference a non-medical appointment",
                    );
                }
                Err(resp) => return resp,
            }
        }
        None => None,
    };

    if let Some(ctx) = appointment_ctx.as_ref()
        && ctx.patient_id != body.patient_id
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "patient_id must match the selected appointment",
        );
    }

    if let Err(resp) = ensure_patient_access(&state, &auth, body.patient_id).await {
        return resp;
    }

    if let Some(order_id) = body.order_id {
        if body.appointment_id.is_some() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_id cannot be combined with appointment_id: the appointment's order counts",
            );
        }
        if let Err(resp) = validate_service_order(&state, body.patient_id, order_id).await {
            return resp;
        }
    } else if let Some(appointment_order_id) = appointment_ctx.as_ref().and_then(|ctx| ctx.order_id)
    {
        // A service for a visit of a paused order is new work on that order
        // too (QA T2-34).
        match sqlx::query_scalar::<_, bool>("SELECT status = 'paused' FROM orders WHERE id = $1")
            .bind(appointment_order_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(true)) => return crate::routes::orders::order_paused_for_new_work(),
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, order_id = %appointment_order_id, "check the appointment order pause for a concierge service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    let provider_service_pricing = match body.provider_service_id {
        Some(provider_service_id) => {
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
        None => None,
    };

    let provider_id = match (
        body.provider_id,
        provider_service_pricing
            .as_ref()
            .map(|service| service.provider_id),
        appointment_ctx.as_ref().and_then(|ctx| ctx.provider_id),
    ) {
        (Some(provider_id), Some(service_provider_id), _) if provider_id != service_provider_id => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_service_id must belong to provider_id",
            );
        }
        (Some(provider_id), _, _) => {
            if let Err(resp) = validate_non_medical_provider(&state, provider_id).await {
                return resp;
            }
            if let Err(resp) = ensure_provider_accepts_new_work(&state, provider_id).await {
                return resp;
            }
            Some(provider_id)
        }
        (None, Some(service_provider_id), _) => Some(service_provider_id),
        (None, None, some_provider) => some_provider,
    };
    let taxonomy_node_id = match body.taxonomy_node_id {
        Some(taxonomy_node_id) => {
            if let Err(resp) = validate_non_medical_taxonomy_node(&state, taxonomy_node_id).await {
                return resp;
            }
            Some(taxonomy_node_id)
        }
        None => provider_service_pricing
            .as_ref()
            .and_then(|service| service.taxonomy_node_id)
            .or(
                match load_primary_provider_taxonomy_node_id(&state, provider_id).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                },
            ),
    };

    let assigned_concierge_id = match body.assigned_concierge_id {
        Some(user_id) => match load_active_concierge_role(&state, user_id).await {
            Ok(Some(_)) => Some(user_id),
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "assigned_concierge_id must reference an active concierge",
                );
            }
            Err(resp) => return resp,
        },
        None if auth.role == Role::Concierge => Some(auth.user_id),
        None => match load_first_assigned_concierge_id(&state, body.patient_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        },
    };

    let billing_status = match body.billing_status.as_deref().map(str::trim) {
        None | Some("") | Some("draft") => "draft",
        Some("waived") => {
            if !matches!(auth.role, Role::Ceo | Role::PatientManager) {
                return err(
                    StatusCode::FORBIDDEN,
                    "Only CEO or PatientManager can create a non-billable concierge service",
                );
            }
            "waived"
        }
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "billing_status at creation must be 'draft' or 'waived'",
            );
        }
    };

    let service_kind = match body.service_kind {
        Some(value) => {
            if !is_valid_service_kind(&value) {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid service_kind");
            }
            value
        }
        None => derive_service_kind(
            load_taxonomy_code(&state, taxonomy_node_id)
                .await
                .as_deref(),
            appointment_ctx
                .as_ref()
                .and_then(|ctx| ctx.category.as_deref()),
            &body.title,
        ),
    };

    // The own fields of the kind (restaurant, transfer, tickets).
    let service_details = match body.details.as_ref() {
        Some(value) => {
            let details_kind = details::details_kind(
                &service_kind,
                load_taxonomy_code(&state, taxonomy_node_id)
                    .await
                    .as_deref(),
            );
            match checked_details(details_kind, value) {
                Ok(value) => value,
                Err(resp) => return resp,
            }
        }
        None => serde_json::json!({}),
    };

    let starts_at = match parse_optional_datetime(body.starts_at.as_deref()) {
        Ok(Some(value)) => Some(value),
        Ok(None) => appointment_ctx.as_ref().and_then(|ctx| ctx.starts_at),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let ends_at = match parse_optional_datetime(body.ends_at.as_deref()) {
        Ok(Some(value)) => Some(value),
        Ok(None) => appointment_ctx.as_ref().and_then(|ctx| ctx.ends_at),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    if let (Some(starts_at), Some(ends_at)) = (starts_at, ends_at)
        && ends_at <= starts_at
    {
        return super::contracts::coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_period_inverted",
            "ends_at must be later than starts_at",
        );
    }

    let quantity = match normalize_positive_number(body.quantity, 1.0, "quantity") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let unit_price = match provider_service_pricing.as_ref() {
        Some(service) => match service.unit_price {
            Some(value) => Some(value),
            None => match normalize_optional_non_negative(body.unit_price, "unit_price") {
                Ok(value) => value,
                Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
            },
        },
        None => match normalize_optional_non_negative(body.unit_price, "unit_price") {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        },
    };
    // The amounts are never negative, as on update (concierge QA 2026-11-12 D-1).
    let requested_cost_estimate =
        match normalize_optional_non_negative(body.cost_estimate, "cost_estimate") {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
    let actual_cost = match normalize_optional_non_negative(body.actual_cost, "actual_cost") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    // An estimate the user typed wins over quantity × catalogue price; the
    // catalogue total only fills an empty estimate (D-4).
    let cost_estimate = match (requested_cost_estimate, unit_price) {
        (Some(value), _) => Some(round_money(value)),
        (None, Some(value)) if provider_service_pricing.is_some() => {
            Some(round_money(quantity * value))
        }
        (None, _) => None,
    };

    let currency = body
        .currency
        .or_else(|| {
            provider_service_pricing
                .as_ref()
                .map(|service| service.currency.clone())
        })
        .unwrap_or_else(|| "EUR".to_string());
    if currency.trim().len() != 3 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "currency must be 3 letters",
        );
    }

    let effective_order_id = body
        .order_id
        .or_else(|| appointment_ctx.as_ref().and_then(|ctx| ctx.order_id));

    match sqlx::query(
        r#"INSERT INTO concierge_services (
                patient_id, appointment_id, provider_id, provider_service_id, assigned_concierge_id, service_kind, taxonomy_node_id,
                title, status, booking_reference, vendor_name, vendor_contact,
                starts_at, ends_at, cost_estimate, actual_cost, quantity, unit_price, currency,
                billing_status, service_notes, billing_notes, request_source, created_by,
                patient_visible_note, order_id, details
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, 'planned', $9, $10, $11,
                $12, $13, $14, $15, $16, $17, $18,
                $25, $19, $20, 'staff', $21,
                $22, $23, $24
           ) RETURNING id"#,
    )
    .bind(body.patient_id)
    .bind(body.appointment_id)
    .bind(provider_id)
    .bind(body.provider_service_id)
    .bind(assigned_concierge_id)
    .bind(service_kind.clone())
    .bind(taxonomy_node_id)
    .bind(body.title.trim())
    .bind(body.booking_reference)
    .bind(body.vendor_name)
    .bind(body.vendor_contact)
    .bind(starts_at)
    .bind(ends_at)
    .bind(cost_estimate)
    .bind(actual_cost)
    .bind(quantity)
    .bind(unit_price)
    .bind(currency.to_uppercase())
    .bind(body.service_notes)
    .bind(body.billing_notes)
    .bind(auth.user_id)
    .bind(normalize_optional_text(
        body.patient_visible_note.as_deref(),
    ))
    .bind(effective_order_id)
    .bind(service_details)
    .bind(billing_status)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let service_id: Uuid = match row.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            ensure_and_notify_service_task(&state, service_id, auth.user_id).await;
            state.audit_sender.try_send(audit::domain_event(
                "create_concierge_service",
                Some(auth.user_id),
                "concierge_service",
                Some(service_id),
                serde_json::json!({
                    "appointment_id": body.appointment_id,
                    "order_id": body.order_id,
                    "patient_id": body.patient_id,
                    "provider_id": provider_id,
                    "provider_service_id": body.provider_service_id,
                    "assigned_concierge_id": assigned_concierge_id,
                    "billing_status": billing_status,
                }),
            ));

            crate::realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_service.created",
                service_id,
                serde_json::json!({
                    "appointment_id": body.appointment_id,
                    "request_source": "staff",
                    "service_kind": service_kind,
                    "status": "planned",
                }),
            )
            .await;

            match load_service_row(&state, service_id).await {
                Ok(Some(service)) => {
                    // Created by staff (never a request of the patient): the
                    // patient hears of it like of a later change (QA B S3-3).
                    notify_patient_of_new_service(&state, &service, auth.user_id).await;
                    (
                        StatusCode::CREATED,
                        Json(build_service_json_for_actor(&service, &auth)),
                    )
                        .into_response()
                }
                Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
                Err(resp) => resp,
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "create concierge service");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn update_concierge_service(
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
    // The forms resend the unchanged status with every save; only moving a
    // service into booked or confirmed goes through the booking endpoint.
    if matches!(body.status.as_deref(), Some("booked" | "confirmed"))
        && body.status.as_deref() != Some(current_status.as_str())
    {
        return err(
            StatusCode::CONFLICT,
            "Use the provider booking endpoint for booked or confirmed status",
        );
    }
    // Q1: the service status follows its task. A requested status is a move
    // of the task under the work-center rules (assignee starts, author or a
    // higher role completes, cancels and reopens); a legacy service in a
    // medical context has no task and keeps the service lifecycle.
    let requested_status = body.status.clone().filter(|value| *value != current_status);
    let task_state = service_tasks::ServiceTaskState::from_row(&existing);
    let standalone = task_state.linked_task_id.is_none()
        && !existing
            .try_get::<bool, _>("task_eligible")
            .unwrap_or(false);
    if let Some(next_status) = requested_status.as_deref() {
        // Like an appointment, a service is not completed before the day it
        // starts (concierge QA 2026-11-12 C-3).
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
    // Fields the caller's role receives redacted come back from its editor
    // as empty values; saving them must not wipe what was stored.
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
    // Changing or clearing the partner without explicitly sending a catalog
    // service must clear the previous partner's catalog service link.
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
    // The note for the patient is the only staff text the portal shows. The
    // patient's own request note is not part of the patch at all: no staff
    // save changes it (S2-1, owner decision 2026-11-11).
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
    // The own fields of the kind the service has after this save; a caller
    // who sees the service redacted cannot change them.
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
    // Only a text the save changes meets the limits (QA T7-16).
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
        return super::contracts::coded_err(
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
    // Only recalculate cost_estimate from quantity * unit_price when pricing
    // inputs actually changed and the caller did not supply a custom estimate
    // (fixes overwriting custom estimates and locking billed services on save).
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
    // Q3: the amounts of a billed or settled service are locked; the forms
    // resend unchanged values with every save.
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

    // Q3: billing moves draft -> ready -> billed -> settled, waived only from
    // draft or ready; readiness itself follows the task. The forms resend the
    // unchanged billing status, which is no billing decision.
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
    // The task is locked before its service, in the order of the work center.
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
    // QA 2026-12-08 T7-04: once accounting approved a receipt of the service,
    // the concierge neither changes its costs nor cancels it; accounting
    // reverses the receipt first. The forms resend unchanged amounts.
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
        // "In service" is booking progress of an active task.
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
    } else if let Some(target) = requested_status.as_deref() {
        // A legacy service in a medical context without a task.
        if let Err(error) = sqlx::query(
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

    // Keep the canonical service task's assignee and billing_status in lockstep
    // with the concierge service (H21 + M13).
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

    // A moved service moves its booked task (an event of the calendar) too
    // (QA 2026-11-13, D-11: the task kept the old date). Without a new end
    // the task keeps its length.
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
    // QA 2026-12-08 T7-05: the calendar slot the order plan made for it.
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

/// The status of a service as the patient reads it: German, Russian,
/// Ukrainian, English.
fn patient_service_status_labels(status: &str) -> [&'static str; 4] {
    match status {
        "planned" => ["geplant", "запланирован", "заплановано", "planned"],
        "booked" => [
            "beim Partner angefragt",
            "бронь запрошена",
            "бронювання запитано",
            "booking requested",
        ],
        "confirmed" => ["bestätigt", "подтверждён", "підтверджено", "confirmed"],
        "in_service" => ["in Bearbeitung", "в работе", "в роботі", "in progress"],
        "completed" => ["abgeschlossen", "выполнен", "виконано", "completed"],
        "cancelled" => ["storniert", "отменён", "скасовано", "cancelled"],
        _ => ["aktualisiert", "обновлён", "оновлено", "updated"],
    }
}

/// "17.12.2026 14:00" in German time, or nothing for a service without a time.
fn patient_service_time(value: Option<chrono::DateTime<chrono::Utc>>) -> Option<String> {
    value.map(|instant| {
        crate::app_time::local(instant)
            .format("%d.%m.%Y %H:%M")
            .to_string()
    })
}

/// Title and text of the patient notification about a changed service, in
/// every language of the stored patient notices: `(title, body)`
/// (`crate::patient_notice_language`). The status leads when both the status
/// and the time changed in one save.
fn patient_service_notice_texts(
    title: &str,
    status_changed: bool,
    status: &str,
    starts_at: Option<&str>,
    previous_starts_at: Option<&str>,
) -> (PatientNoticeTexts, PatientNoticeTexts) {
    if status_changed {
        let [status_de, status_ru, status_uk, status_en] = patient_service_status_labels(status);
        let when = starts_at
            .map(|value| format!(" · {value}"))
            .unwrap_or_default();
        return (
            PatientNoticeTexts::new(
                "Status des Services geändert",
                "Статус сервиса изменён",
                "Статус сервісу змінено",
                "Service status changed",
            ),
            PatientNoticeTexts::new(
                format!("{title}: {status_de}{when}"),
                format!("{title}: {status_ru}{when}"),
                format!("{title}: {status_uk}{when}"),
                format!("{title}: {status_en}{when}"),
            ),
        );
    }
    let when = match (previous_starts_at, starts_at) {
        (Some(previous), Some(current)) if previous != current => {
            let moved = format!("{previous} → {current}");
            [moved.clone(), moved.clone(), moved.clone(), moved]
        }
        (_, Some(current)) => [
            current.to_string(),
            current.to_string(),
            current.to_string(),
            current.to_string(),
        ],
        (_, None) => [
            "Zeit wird noch abgestimmt".to_string(),
            "время уточняется".to_string(),
            "час уточнюється".to_string(),
            "time to be confirmed".to_string(),
        ],
    };
    let [when_de, when_ru, when_uk, when_en] = when;
    (
        PatientNoticeTexts::new(
            "Zeit des Services geändert",
            "Время сервиса изменено",
            "Час сервісу змінено",
            "Service time changed",
        ),
        PatientNoticeTexts::new(
            format!("{title}: {when_de}"),
            format!("{title}: {when_ru}"),
            format!("{title}: {when_uk}"),
            format!("{title}: {when_en}"),
        ),
    )
}

/// Tells the patient that the status or the time of a service changed (owner
/// decision 2026-11-10): one notification per save for every portal login of
/// the patient, never for the acting user. Only a service the portal shows
/// counts — the condition of `list_my_concierge_services`: a service of a
/// visit whose plan is not released yet stays silent. The change is already
/// saved; a failure here is logged and changes nothing.
pub(crate) async fn notify_patient_of_service_change(
    state: &AppState,
    before: &sqlx::postgres::PgRow,
    after: &sqlx::postgres::PgRow,
    actor_id: Uuid,
) {
    type Instant = Option<chrono::DateTime<chrono::Utc>>;
    let status_before = before.try_get::<String, _>("status").unwrap_or_default();
    let status_after = after.try_get::<String, _>("status").unwrap_or_default();
    let starts_before = before
        .try_get::<Instant, _>("starts_at")
        .unwrap_or_default();
    let starts_after = after.try_get::<Instant, _>("starts_at").unwrap_or_default();
    let ends_before = before.try_get::<Instant, _>("ends_at").unwrap_or_default();
    let ends_after = after.try_get::<Instant, _>("ends_at").unwrap_or_default();
    let status_changed = status_before != status_after;
    let time_changed = starts_before != starts_after || ends_before != ends_after;
    if !status_changed && !time_changed {
        return;
    }
    let (Ok(service_id), Ok(patient_id)) = (
        after.try_get::<Uuid, _>("id"),
        after.try_get::<Uuid, _>("patient_id"),
    ) else {
        return;
    };
    let title = after.try_get::<String, _>("title").unwrap_or_default();
    let starts_text = patient_service_time(starts_after);
    let previous_starts_text = patient_service_time(starts_before);
    let (notice_title, notice_body) = patient_service_notice_texts(
        &title,
        status_changed,
        &status_after,
        starts_text.as_deref(),
        previous_starts_text.as_deref(),
    );
    let kind = if status_changed {
        "patient_service_status_changed"
    } else {
        "patient_service_rescheduled"
    };
    let params = serde_json::json!({
        "service_title": title,
        "status": status_after,
        "previous_status": status_before,
        "starts_at": starts_after.map(|value| value.to_rfc3339()),
        "ends_at": ends_after.map(|value| value.to_rfc3339()),
        "previous_starts_at": starts_before.map(|value| value.to_rfc3339()),
        "previous_ends_at": ends_before.map(|value| value.to_rfc3339()),
    });
    deliver_patient_service_notice(
        state,
        service_id,
        patient_id,
        kind,
        &notice_title,
        &notice_body,
        params,
        actor_id,
    )
    .await;
}

/// Title and text of the patient notification about a service staff added:
/// `(title, body)` in every language of the stored patient notices.
fn patient_service_added_texts(
    title: &str,
    starts_at: Option<&str>,
) -> (PatientNoticeTexts, PatientNoticeTexts) {
    let [when_de, when_ru, when_uk, when_en] = match starts_at {
        Some(value) => [
            value.to_string(),
            value.to_string(),
            value.to_string(),
            value.to_string(),
        ],
        None => [
            "Zeit wird noch abgestimmt".to_string(),
            "время уточняется".to_string(),
            "час уточнюється".to_string(),
            "time to be confirmed".to_string(),
        ],
    };
    (
        PatientNoticeTexts::new(
            "Neuer Service geplant",
            "Добавлен новый сервис",
            "Додано новий сервіс",
            "New service added",
        ),
        PatientNoticeTexts::new(
            format!("{title}: {when_de}"),
            format!("{title}: {when_ru}"),
            format!("{title}: {when_uk}"),
            format!("{title}: {when_en}"),
        ),
    )
}

/// Tells the patient that staff added a service (release QA B S3-3: the
/// time and status changes notified, the creation did not). A service the
/// patient requested in the portal stays silent (the patient made it), and
/// the visibility condition is the one of the change notice.
async fn notify_patient_of_new_service(
    state: &AppState,
    service: &sqlx::postgres::PgRow,
    actor_id: Uuid,
) {
    type Instant = Option<chrono::DateTime<chrono::Utc>>;
    let source = service
        .try_get::<String, _>("request_source")
        .unwrap_or_default();
    if source == "patient_portal" {
        return;
    }
    let (Ok(service_id), Ok(patient_id)) = (
        service.try_get::<Uuid, _>("id"),
        service.try_get::<Uuid, _>("patient_id"),
    ) else {
        return;
    };
    let title = service.try_get::<String, _>("title").unwrap_or_default();
    let starts_at = service
        .try_get::<Instant, _>("starts_at")
        .unwrap_or_default();
    let ends_at = service.try_get::<Instant, _>("ends_at").unwrap_or_default();
    let status = service.try_get::<String, _>("status").unwrap_or_default();
    let starts_text = patient_service_time(starts_at);
    let (notice_title, notice_body) = patient_service_added_texts(&title, starts_text.as_deref());
    let params = serde_json::json!({
        "service_title": title,
        "status": status,
        "starts_at": starts_at.map(|value| value.to_rfc3339()),
        "ends_at": ends_at.map(|value| value.to_rfc3339()),
    });
    deliver_patient_service_notice(
        state,
        service_id,
        patient_id,
        "patient_service_added",
        &notice_title,
        &notice_body,
        params,
        actor_id,
    )
    .await;
}

/// Writes one patient notification about a service for every portal login of
/// the patient (never the acting user) while the portal shows the service,
/// and announces it in real time. A failure is logged and changes nothing.
#[allow(clippy::too_many_arguments)]
async fn deliver_patient_service_notice(
    state: &AppState,
    service_id: Uuid,
    patient_id: Uuid,
    kind: &str,
    notice_title: &PatientNoticeTexts,
    notice_body: &PatientNoticeTexts,
    params: serde_json::Value,
    actor_id: Uuid,
) {
    let insert_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT DISTINCT u.id, $2::text,
                  {title_sql},
                  {body_sql},
                  'concierge_service'::text, cs.id, cs.patient_id, $5::jsonb
           FROM concierge_services cs
           LEFT JOIN appointments a ON a.id = cs.appointment_id
           JOIN patient_assignments pa ON pa.patient_id = cs.patient_id
           JOIN users u ON u.id = pa.user_id
           WHERE cs.id = $1
             AND (a.id IS NULL OR a.portal_released_at IS NOT NULL)
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = 'patient'
             AND u.id <> $6
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$3", "u", "cs.patient_id"),
        body_sql = crate::patient_notice_language::text_sql("$4", "u", "cs.patient_id"),
    );
    let inserted = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(service_id)
        .bind(kind)
        .bind(notice_title.to_json())
        .bind(notice_body.to_json())
        .bind(params)
        .bind(actor_id)
        .fetch_all(&state.db)
        .await;
    let rows = match inserted {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, patient_id = %patient_id, "notify patient about a changed concierge service");
            return;
        }
    };
    for row in &rows {
        let (Ok(notification_id), Ok(user_id)) = (
            row.try_get::<Uuid, _>("id"),
            row.try_get::<Uuid, _>("user_id"),
        ) else {
            continue;
        };
        crate::realtime::publish_notification_event(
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

fn conflict_with_code(code: &str, message: &str) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "Conflict",
            "code": code,
            "message": message,
        })),
    )
        .into_response()
}

/// A service with its canonical task (Q1: the task is the single source of
/// truth) and the task facts the service rules need; a service without a
/// task yet reports the task it will get (its creator as author, for a
/// patient-portal request the coordinating staff member).
const SERVICE_ROW_SELECT: &str = r#"SELECT cs.id, cs.patient_id, cs.appointment_id, cs.provider_id, cs.provider_service_id, cs.assigned_concierge_id,
                  cs.service_kind, cs.taxonomy_node_id, cs.title, cs.status, cs.booking_reference, cs.vendor_name,
                  cs.vendor_contact, cs.service_address, cs.starts_at, cs.ends_at, cs.cost_estimate, cs.actual_cost,
                  cs.quantity, cs.unit_price, cs.currency, cs.billing_status, cs.service_notes, cs.billing_notes, cs.request_source,
                  cs.patient_request_note, cs.patient_visible_note, cs.patient_budget, cs.details,
                  cs.key_status, cs.key_responsible_user_id, cs.key_status_at,
                  cs.completed_at, cs.billed_at, cs.created_at, cs.updated_at,
                  cs.booking_decision_required_at,
                  cs.billing_reversed_at, cs.billing_reversal_reason, cs.billing_reversal_order_leistung_id,
                  p.patient_id AS patient_code, p.first_name, p.last_name,
                  pr.name AS provider_name, pr.provider_type AS linked_provider_type,
                  sc.service_name AS provider_service_name,
                  ptn.code AS taxonomy_node_code, ptn.name_de AS taxonomy_node_name_de,
                  ptn.name_ru AS taxonomy_node_name_ru,
                  u.name AS assigned_concierge_name,
                  ku.name AS key_responsible_user_name,
                  a.title AS appointment_title, a.appointment_type AS linked_appointment_type,
                  a.status AS linked_appointment_status,
                  cs.order_id AS direct_order_id,
                  COALESCE(cs.order_id, a.order_id) AS linked_order_id,
                  (SELECT linked_order.order_number FROM orders linked_order
                    WHERE linked_order.id = COALESCE(cs.order_id, a.order_id)) AS linked_order_number,
                  (cs.provider_id IS NULL OR pr.provider_type = 'non_medical')
                  AND (cs.appointment_id IS NULL OR a.appointment_type = 'non_medical')
                      AS task_eligible,
                  service_task.id AS linked_task_id,
                  service_task.status AS linked_task_status,
                  service_task.archived AS linked_task_archived,
                  COALESCE(
                      service_task.assigned_to,
                      cs.assigned_concierge_id,
                      concierge_service_coordinator_id(cs.patient_id),
                      service_task_author.author_id
                  ) AS task_assignee_id,
                  service_task_author.author_id AS task_author_id,
                  task_author.role AS task_author_role,
                  -- An approved receipt that is not reversed locks the costs
                  -- and the cancellation for the concierge (QA 2026-12-08
                  -- T7-04, `concierge_service_tasks::has_posted_receipt`).
                  EXISTS (
                      SELECT 1
                      FROM concierge_expense_submissions receipt
                      JOIN concierge_expense_review_events posting
                        ON posting.expense_id = receipt.id
                       AND posting.action = 'posted'
                      WHERE (receipt.concierge_service_id = cs.id
                             OR receipt.task_id IN (
                                 SELECT receipt_task.id FROM tasks receipt_task
                                 WHERE receipt_task.concierge_service_id = cs.id))
                        AND NOT EXISTS (
                            SELECT 1 FROM concierge_expense_review_events reversal
                            WHERE reversal.reverses_event_id = posting.id
                              AND reversal.action = 'reversed')
                  ) AS has_posted_receipt
           FROM concierge_services cs
           JOIN patients p ON p.id = cs.patient_id
           LEFT JOIN providers pr ON pr.id = cs.provider_id
           LEFT JOIN service_catalog sc ON sc.id = cs.provider_service_id
           LEFT JOIN provider_taxonomy_nodes ptn ON ptn.id = cs.taxonomy_node_id
           LEFT JOIN users u ON u.id = cs.assigned_concierge_id
           LEFT JOIN users ku ON ku.id = cs.key_responsible_user_id
           LEFT JOIN appointments a ON a.id = cs.appointment_id
           LEFT JOIN users service_creator ON service_creator.id = cs.created_by
           LEFT JOIN LATERAL (
               SELECT task.id, task.status, task.assigned_to, task.assigned_by,
                      task.archived_at IS NOT NULL AS archived
               FROM tasks task
               WHERE task.id = concierge_service_canonical_task_id(cs.id)
           ) service_task ON true
           LEFT JOIN LATERAL (
               SELECT COALESCE(
                          service_task.assigned_by,
                          CASE WHEN service_creator.role = 'patient'
                               THEN concierge_service_coordinator_id(cs.patient_id)
                               ELSE cs.created_by
                          END
                      ) AS author_id
           ) service_task_author ON true
           LEFT JOIN users task_author ON task_author.id = service_task_author.author_id"#;

async fn load_service_row(
    state: &AppState,
    service_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "{SERVICE_ROW_SELECT} WHERE cs.id = $1"
    )))
    .bind(service_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, service_id = %service_id, "Failed to load concierge service");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })
}

async fn load_task_service_row(
    state: &AppState,
    task_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(
        r#"SELECT task.id, task.title, task.patient_id, task.appointment_id,
                  task.assigned_to, task.assigned_by, task.provider_id,
                  task.concierge_service_id, task.status, task.service_status,
                  task.billing_status, task.currency, task.booking_reference,
                  task.vendor_name, task.vendor_contact, task.service_address,
                  task.starts_at, task.ends_at, task.cost_estimate,
                  task.key_status, task.key_responsible_user_id, task.key_status_at,
                  task.taxonomy_node_id, task.updated_at,
                  provider.name AS provider_name,
                  provider.provider_type AS linked_provider_type,
                  provider.is_active AS linked_provider_active,
                  taxonomy.code AS taxonomy_node_code,
                  taxonomy.name_de AS taxonomy_node_name_de,
                  taxonomy.name_ru AS taxonomy_node_name_ru,
                  responsible.name AS key_responsible_user_name
           FROM tasks task
           LEFT JOIN providers provider ON provider.id = task.provider_id
           LEFT JOIN provider_taxonomy_nodes taxonomy ON taxonomy.id = task.taxonomy_node_id
           LEFT JOIN users responsible ON responsible.id = task.key_responsible_user_id
           WHERE task.id = $1 AND task.deleted_at IS NULL"#,
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, task_id = %task_id, "load task service context");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load task")
    })
}

pub(crate) async fn ensure_task_for_service(
    state: &AppState,
    service_id: Uuid,
) -> Result<Uuid, axum::response::Response> {
    ensure_task_for_service_inner(state, service_id)
        .await
        .map(|(task_id, _)| task_id)
}

/// Eagerly creates the canonical Work Center task for a newly created
/// concierge service and notifies its assignee when someone else created it.
/// Best-effort: logs any error so an already-persisted service is never lost.
async fn ensure_and_notify_service_task(state: &AppState, service_id: Uuid, actor_id: Uuid) {
    let (task_id, created) = match ensure_task_for_service_inner(state, service_id).await {
        Ok(value) => value,
        Err(resp) => {
            tracing::error!(
                service_id = %service_id,
                status = ?resp.status(),
                "eagerly ensure canonical task for new concierge service"
            );
            return;
        }
    };
    if !created {
        return;
    }
    let Ok(Some((assigned_to, title))) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT assigned_to, title FROM tasks WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await
    else {
        return;
    };

    crate::realtime::publish_concierge_operational_task_event(
        state,
        Some(actor_id),
        "concierge_operational_item.created",
        task_id,
        assigned_to,
        serde_json::json!({
            "assigned_to": assigned_to,
            "status": "open",
            "concierge_service_id": service_id,
        }),
    )
    .await;

    if assigned_to != actor_id {
        match sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
               VALUES ($1, 'operational_task_assigned', 'New task', $2, 'concierge_task', $3)
               RETURNING id"#,
        )
        .bind(assigned_to)
        .bind(&title)
        .bind(task_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(notification_id) => {
                crate::realtime::publish_notification_event(
                    state,
                    assigned_to,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "concierge_task",
                        "entity_id": task_id,
                    }),
                )
                .await;
            }
            Err(error) => {
                tracing::error!(
                    error = %error,
                    service_id = %service_id,
                    task_id = %task_id,
                    "notify concierge of new service task"
                );
            }
        }
    }
}

async fn ensure_task_for_service_inner(
    state: &AppState,
    service_id: Uuid,
) -> Result<(Uuid, bool), axum::response::Response> {
    let mut transaction = state.db.begin().await.map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "begin service task resolution");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve service task",
        )
    })?;
    sqlx::query(
        r#"SELECT id FROM concierge_services
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(service_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "lock service task source");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve service task",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Concierge service not found"))?;

    if let Some(task_id) = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM tasks
           WHERE concierge_service_id = $1 AND deleted_at IS NULL
           ORDER BY (task_scope = 'concierge_operational') DESC, created_at, id
           LIMIT 1"#,
    )
    .bind(service_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "load linked service task");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve service task",
        )
    })? {
        transaction.commit().await.map_err(|error| {
            tracing::error!(error = %error, service_id = %service_id, "commit service task lookup");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to resolve service task",
            )
        })?;
        return Ok((task_id, false));
    }

    let task_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO tasks (
               title, description, assigned_to, assigned_by, patient_id,
               appointment_id, order_id, provider_id, due_date, priority, status,
               completed_at, task_scope, task_kind, concierge_service_id,
               starts_at, ends_at, location, task_audience, service_kind,
               service_status, provider_service_id, taxonomy_node_id,
               request_source, booking_reference, vendor_name, vendor_contact,
               service_address, quantity, unit_price, currency, cost_estimate,
               actual_cost, billing_status, service_notes, billing_notes,
               billed_at, key_status, key_responsible_user_id, key_status_at,
               created_at, updated_at
           )
           SELECT title, COALESCE(service_notes, patient_request_note),
                  -- No concierge on the service: the patient's coordinating
                  -- concierge (else manager, else CEO) works it, not whoever
                  -- happened to book it (QA C2-15).
                  COALESCE(
                      assigned_concierge_id,
                      concierge_service_coordinator_id(concierge_services.patient_id),
                      author.id
                  ),
                  author.id,
                  patient_id, appointment_id,
                  COALESCE(
                      concierge_services.order_id,
                      (SELECT appointment.order_id FROM appointments appointment
                       WHERE appointment.id = concierge_services.appointment_id)
                  ),
                  provider_id,
                  CASE WHEN starts_at IS NULL THEN ends_at ELSE NULL END,
                  'normal',
                  CASE status
                      WHEN 'completed' THEN 'completed'
                      WHEN 'cancelled' THEN 'cancelled'
                      WHEN 'planned' THEN 'open'
                      ELSE 'in_progress'
                  END,
                  CASE WHEN status = 'completed'
                       THEN COALESCE(completed_at, updated_at) ELSE NULL END,
                  'general',
                  CASE WHEN starts_at IS NOT NULL THEN 'event' ELSE 'task' END,
                  $1, starts_at,
                  CASE WHEN starts_at IS NOT NULL AND ends_at > starts_at
                       THEN ends_at ELSE NULL END,
                  service_address, 'internal', service_kind, status,
                  provider_service_id, taxonomy_node_id, request_source,
                  booking_reference, vendor_name, vendor_contact,
                  service_address, quantity, unit_price,
                  CASE WHEN upper(btrim(currency)) ~ '^[A-Z]{3}$'
                       THEN upper(btrim(currency)) ELSE 'EUR' END,
                  cost_estimate, actual_cost, billing_status, service_notes,
                  billing_notes, billed_at, key_status,
                  key_responsible_user_id, key_status_at, created_at, updated_at
           FROM concierge_services
           -- Q15: a patient-portal request is authored by the staff member
           -- who coordinates the patient's services, never by the patient.
           CROSS JOIN LATERAL (
               SELECT COALESCE(
                          CASE WHEN creator.role = 'patient'
                               THEN concierge_service_coordinator_id(concierge_services.patient_id)
                               ELSE concierge_services.created_by
                          END,
                          concierge_services.created_by
                      ) AS id
               FROM users creator
               WHERE creator.id = concierge_services.created_by
           ) author
           WHERE concierge_services.id = $1
           RETURNING id"#,
    )
    .bind(service_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, "create canonical service task");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve service task",
        )
    })?;
    // A service without a concierge takes the concierge its new task went to
    // (the patient's coordinating concierge), as the work center does when a
    // task is linked to a service: the service and its task share one
    // assignee, and the task detail then shows the booking ("Подтвердить
    // бронь") and the expenses of the service (QA C3-07).
    sqlx::query(
        r#"UPDATE concierge_services service
           SET assigned_concierge_id = task.assigned_to,
               updated_at = now()
           FROM tasks task
           JOIN users assignee ON assignee.id = task.assigned_to
           WHERE service.id = $1
             AND task.id = $2
             AND service.assigned_concierge_id IS NULL
             AND assignee.role = 'concierge'
             AND assignee.is_active"#,
    )
    .bind(service_id)
    .bind(task_id)
    .execute(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, task_id = %task_id, "assign service to its task's concierge");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve service task",
        )
    })?;
    transaction.commit().await.map_err(|error| {
        tracing::error!(error = %error, service_id = %service_id, task_id = %task_id, "commit canonical service task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to resolve service task")
    })?;
    Ok((task_id, true))
}

fn task_service_context(
    row: &sqlx::postgres::PgRow,
) -> Result<TaskServiceContext, axum::response::Response> {
    Ok(TaskServiceContext {
        assigned_to: row
            .try_get("assigned_to")
            .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
        assigned_by: row
            .try_get("assigned_by")
            .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
        provider_id: row.try_get("provider_id").unwrap_or_default(),
        concierge_service_id: row.try_get("concierge_service_id").unwrap_or_default(),
        status: row.try_get("status").unwrap_or_default(),
        service_status: row.try_get("service_status").unwrap_or_default(),
        billing_status: row.try_get("billing_status").unwrap_or_default(),
        currency: row
            .try_get("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
    })
}

/// Booking, key custody, partner calls and quotes on a service task change the
/// service: only the roles that run services (`services.edit`: CEO, patient
/// manager, concierge) may do it, never the read-only CEO assistant or a
/// task collaborator from another department.
#[allow(clippy::result_large_err)]
fn require_service_task_write(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if auth.can(Capability::ServicesEdit) {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "Only the roles that run services can change a service task",
        ))
    }
}

/// Booking, key custody, partner calls and quotes of a service task follow the
/// task manager's rule: the CEO, the CEO assistant (reads; the mutating routes
/// refuse it through [`require_service_task_write`]), the task's assignee and
/// creator, and a patient manager only for the patients of its pool (active
/// assignment to the task's patient). An explicit per-user deny on that
/// patient closes the task's service data for everyone but the CEO; `change`
/// also honours a deny of editing.
async fn can_access_task_service(
    state: &AppState,
    auth: &AuthUser,
    task_id: Uuid,
    task: &TaskServiceContext,
    change: bool,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, task_id = %task_id, "validate task service access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate task access",
        )
    };
    // The task's own patient, or the patient of the service it runs.
    let patient_id = sqlx::query_scalar::<_, Option<Uuid>>(
        r#"SELECT COALESCE(task.patient_id, service.patient_id)
           FROM tasks task
           LEFT JOIN concierge_services service
             ON service.id = task.concierge_service_id
           WHERE task.id = $1"#,
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await
    .map_err(failed)?
    .flatten();

    let own_task = task.assigned_to == auth.user_id || task.assigned_by == auth.user_id;
    let admitted = if own_task || auth.role == Role::CeoAssistant {
        true
    } else if auth.role == Role::PatientManager {
        match patient_id {
            Some(patient_id) => {
                access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
                    .await
                    .map_err(failed)?
            }
            None => false,
        }
    } else {
        false
    };
    if !admitted {
        return Ok(false);
    }
    match patient_id {
        Some(patient_id) => Ok(!super::appointments::patient_denied_by_explicit_rule(
            state, auth, patient_id, change,
        )
        .await?),
        None => Ok(true),
    }
}

async fn load_task_non_medical_partner_id(
    state: &AppState,
    task: &TaskServiceContext,
) -> Result<Uuid, axum::response::Response> {
    let Some(provider_id) = task.provider_id else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Task has no linked non-medical partner",
        ));
    };
    let valid = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM providers
               WHERE id = $1
                 AND provider_type = 'non_medical'
                 AND is_active = true
           )"#,
    )
    .bind(provider_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, provider_id = %provider_id, "validate task partner");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate task partner",
        )
    })?;
    if valid {
        Ok(provider_id)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Task has no linked active non-medical partner",
        ))
    }
}

fn is_key_task_row(row: &sqlx::postgres::PgRow) -> bool {
    let searchable = [
        row.try_get::<String, _>("title").unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_code")
            .unwrap_or_default()
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_name_de")
            .unwrap_or_default()
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_name_ru")
            .unwrap_or_default()
            .unwrap_or_default(),
    ]
    .join(" ")
    .to_lowercase();
    ["key", "schlüssel", "schluessel", "ключ"]
        .iter()
        .any(|marker| searchable.contains(marker))
}

fn build_task_service_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "title": row.try_get::<String, _>("title").unwrap_or_default(),
        "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
        "assigned_to": row.try_get::<Uuid, _>("assigned_to").unwrap_or_default(),
        "assigned_by": row.try_get::<Uuid, _>("assigned_by").unwrap_or_default(),
        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "service_status": row.try_get::<Option<String>, _>("service_status").unwrap_or_default(),
        "billing_status": row.try_get::<String, _>("billing_status").unwrap_or_default(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "booking_reference": row.try_get::<Option<String>, _>("booking_reference").unwrap_or_default(),
        "vendor_name": row.try_get::<Option<String>, _>("vendor_name").unwrap_or_default(),
        "vendor_contact": row.try_get::<Option<String>, _>("vendor_contact").unwrap_or_default(),
        "service_address": row.try_get::<Option<String>, _>("service_address").unwrap_or_default(),
        "starts_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "ends_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "cost_estimate": row.try_get::<Option<rust_decimal::Decimal>, _>("cost_estimate").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "key_status": row.try_get::<Option<String>, _>("key_status").unwrap_or_default(),
        "key_responsible_user_id": row.try_get::<Option<Uuid>, _>("key_responsible_user_id").unwrap_or_default(),
        "key_responsible_user_name": row.try_get::<Option<String>, _>("key_responsible_user_name").unwrap_or_default(),
        "key_status_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("key_status_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

async fn load_non_medical_appointment_context(
    state: &AppState,
    appointment_id: Uuid,
) -> Result<Option<NonMedicalAppointmentContext>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT patient_id, order_id, provider_id, title, category,
                  appointment_type,
                  CASE
                      WHEN time_start IS NULL THEN NULL
                      ELSE (date::timestamp + time_start) AT TIME ZONE 'Europe/Berlin'
                  END AS starts_at,
                  CASE
                      WHEN time_end IS NULL THEN NULL
                      ELSE (COALESCE(end_date, date)::timestamp + time_end) AT TIME ZONE 'Europe/Berlin'
                  END AS ends_at
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load appointment context");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate appointment")
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let appointment_type: String = row.try_get("appointment_type").unwrap_or_default();
    if appointment_type != "non_medical" {
        return Ok(None);
    }

    let patient_id: Uuid = row.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment",
        )
    })?;

    Ok(Some(NonMedicalAppointmentContext {
        patient_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        provider_id: row
            .try_get::<Option<Uuid>, _>("provider_id")
            .unwrap_or_default(),
        title: row.try_get::<String, _>("title").unwrap_or_default(),
        category: row
            .try_get::<Option<String>, _>("category")
            .unwrap_or_default(),
        starts_at: row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
            .unwrap_or_default(),
        ends_at: row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at")
            .unwrap_or_default(),
    }))
}

async fn load_first_assigned_concierge_id(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Option<Uuid>, axum::response::Response> {
    sqlx::query(
        r#"SELECT u.id
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = 'concierge'
           ORDER BY pa.assigned_at, u.name
           LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "Failed to load concierge assignment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate concierge assignment",
        )
    })
    .map(|row| row.and_then(|value| value.try_get::<Uuid, _>("id").ok()))
}

async fn ensure_operational_service_access(
    state: &AppState,
    auth: &AuthUser,
    service: &sqlx::postgres::PgRow,
) -> Result<(), axum::response::Response> {
    let patient_id: Uuid = service.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate key custody access",
        )
    })?;
    let assigned_concierge_id = service
        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
        .unwrap_or_default();
    match can_access_service(state, auth, patient_id, assigned_concierge_id).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

async fn load_service_non_medical_partner_id(
    state: &AppState,
    service: &sqlx::postgres::PgRow,
) -> Result<Uuid, axum::response::Response> {
    let Some(provider_id) = service
        .try_get::<Option<Uuid>, _>("provider_id")
        .unwrap_or_default()
    else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service has no linked non-medical partner",
        ));
    };

    let is_non_medical = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM providers
               WHERE id = $1
                 AND provider_type = 'non_medical'
                 AND is_active = true
           )"#,
    )
    .bind(provider_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to validate service partner");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate service partner",
        )
    })?;

    if is_non_medical {
        Ok(provider_id)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service has no linked non-medical partner",
        ))
    }
}

async fn load_active_operational_user_name(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    sqlx::query_scalar::<_, String>(
        r#"SELECT name
           FROM users
           WHERE id = $1
             AND is_active = true
             AND role IN ('ceo', 'patient_manager', 'concierge')"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "Failed to validate operational user");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate operational user",
        )
    })
}

async fn load_active_task_staff_name(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    sqlx::query_scalar::<_, String>(
        r#"SELECT name
           FROM users
           WHERE id = $1 AND is_active = true AND role <> 'patient'"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, user_id = %user_id, "validate active task staff");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate task staff",
        )
    })
}

async fn load_active_concierge_role(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    let row = sqlx::query("SELECT role FROM users WHERE id = $1 AND is_active = true")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "Failed to validate concierge user");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate concierge user",
            )
        })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let role: String = row.try_get("role").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate concierge user",
        )
    })?;

    if role == "concierge" {
        Ok(Some(role))
    } else {
        Ok(None)
    }
}

/// A new concierge service (or a changed provider) needs an active, not
/// archived provider; existing services keep theirs (owner decision
/// 2026-09-28, Q11).
async fn ensure_provider_accepts_new_work(
    state: &AppState,
    provider_id: Uuid,
) -> Result<(), axum::response::Response> {
    match crate::services::assignment_eligibility::provider_accepts_new_work(&state.db, provider_id)
        .await
    {
        Ok(Some(false)) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::services::assignment_eligibility::INACTIVE_PROVIDER_MESSAGE,
        )),
        Ok(_) => Ok(()),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to check provider status");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            ))
        }
    }
}

async fn validate_non_medical_provider(
    state: &AppState,
    provider_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query("SELECT provider_type FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to validate provider");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            )
        })?;

    let Some(row) = row else {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found"));
    };

    let provider_type: String = row.try_get("provider_type").unwrap_or_default();
    if provider_type != "non_medical" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Provider must be non_medical for concierge services",
        ));
    }

    Ok(())
}

async fn load_provider_service_pricing(
    state: &AppState,
    provider_service_id: Uuid,
) -> Result<Option<ProviderServicePricing>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT s.provider_id,
                  s.taxonomy_node_id,
                  CASE
                      WHEN s.price_type = 'on_request' THEN NULL
                      WHEN s.price_type = 'range' THEN COALESCE(s.price_from, s.price)
                      ELSE s.price
                  END::float8 AS unit_price,
                  s.currency
           FROM service_catalog s
           JOIN providers p ON p.id = s.provider_id
           WHERE s.id = $1
             AND p.provider_type = 'non_medical'
             AND p.is_active = true
             AND (s.valid_to IS NULL OR s.valid_to >= CURRENT_DATE)"#,
    )
    .bind(provider_service_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_service_id = %provider_service_id, "Failed to load provider service pricing");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate provider service",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(ProviderServicePricing {
        provider_id: row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
        taxonomy_node_id: row
            .try_get::<Option<Uuid>, _>("taxonomy_node_id")
            .unwrap_or_default(),
        unit_price: row
            .try_get::<Option<f64>, _>("unit_price")
            .unwrap_or_default(),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
    }))
}

async fn validate_non_medical_taxonomy_node(
    state: &AppState,
    taxonomy_node_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM provider_taxonomy_nodes
               WHERE id = $1
                 AND provider_kind = 'non_medical'
                 AND level = 'type'
                 AND is_active = true
           )"#,
    )
    .bind(taxonomy_node_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, taxonomy_node_id = %taxonomy_node_id, "Failed to validate taxonomy node");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate taxonomy")
    })?;

    if exists {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "taxonomy_node_id must reference an active non-medical taxonomy leaf",
        ))
    }
}

/// Code of a partner category, used to derive a service kind; a lookup
/// failure only means the kind is derived from the title.
/// The German and Russian name of a service category, for the staff notice of
/// a portal request: «Рестораны» says more than the kind «Другое» (release QA
/// 2026-11-13, A6). A failure leaves the names out; the notice still goes.
async fn load_taxonomy_names(
    state: &AppState,
    taxonomy_node_id: Option<Uuid>,
) -> (Option<String>, Option<String>) {
    let Some(taxonomy_node_id) = taxonomy_node_id else {
        return (None, None);
    };
    sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT name_de, name_ru FROM provider_taxonomy_nodes WHERE id = $1",
    )
    .bind(taxonomy_node_id)
    .fetch_optional(&state.db)
    .await
    .unwrap_or_else(|error| {
        tracing::warn!(error = %error, taxonomy_node_id = %taxonomy_node_id, "load taxonomy names for a notice");
        None
    })
    .unwrap_or((None, None))
}

async fn load_taxonomy_code(state: &AppState, taxonomy_node_id: Option<Uuid>) -> Option<String> {
    let taxonomy_node_id = taxonomy_node_id?;
    sqlx::query_scalar::<_, String>("SELECT code FROM provider_taxonomy_nodes WHERE id = $1")
        .bind(taxonomy_node_id)
        .fetch_optional(&state.db)
        .await
        .unwrap_or_else(|error| {
            tracing::warn!(error = %error, taxonomy_node_id = %taxonomy_node_id, "load taxonomy code for service kind");
            None
        })
}

async fn load_primary_provider_taxonomy_node_id(
    state: &AppState,
    provider_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    let Some(provider_id) = provider_id else {
        return Ok(None);
    };

    sqlx::query_scalar::<_, Option<Uuid>>(
        r#"SELECT pta.taxonomy_node_id
           FROM provider_taxonomy_assignments pta
           JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
           WHERE pta.provider_id = $1
             AND ptn.provider_kind = 'non_medical'
             AND ptn.level = 'type'
             AND ptn.is_active = true
           ORDER BY pta.is_primary DESC, ptn.sort_order
           LIMIT 1"#,
    )
    .bind(provider_id)
    .fetch_optional(&state.db)
    .await
    .map(|value| value.flatten())
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider taxonomy node");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider taxonomy",
        )
    })
}

#[allow(clippy::result_large_err)]
fn validate_update_fields_for_role(
    auth: &AuthUser,
    body: &UpdateConciergeServiceRequest,
) -> Result<(), axum::response::Response> {
    if auth.role.has_full_access() || auth.role == Role::PatientManager {
        return Ok(());
    }

    // Concierge keeps the operational fields and, by the owner's decision of
    // 2026-11-12, the internal cost estimate of an existing service; title,
    // provider, quantity, prices and billing stay with PM and CEO.
    if auth.role == Role::Concierge {
        if body.provider_id.is_present()
            || body.provider_service_id.is_present()
            || body.assigned_concierge_id.is_present()
            || body.service_kind.is_some()
            || body.taxonomy_node_id.is_present()
            || body.title.is_some()
            || body.quantity.is_some()
            || body.unit_price.is_present()
            || body.billing_status.is_some()
            || body.billing_notes.is_present()
            || body.currency.is_some()
        {
            return Err(err(
                StatusCode::FORBIDDEN,
                "Concierge can only update operational service fields",
            ));
        }
        return Ok(());
    }

    if auth.role == Role::Billing {
        if body.provider_id.is_present()
            || body.provider_service_id.is_present()
            || body.assigned_concierge_id.is_present()
            || body.service_kind.is_some()
            || body.taxonomy_node_id.is_present()
            || body.title.is_some()
            || body.status.is_some()
            || body.booking_reference.is_present()
            || body.vendor_name.is_present()
            || body.vendor_contact.is_present()
            || body.service_address.is_present()
            || body.starts_at.is_present()
            || body.ends_at.is_present()
            || body.cost_estimate.is_present()
            || body.quantity.is_some()
            || body.unit_price.is_present()
            || body.service_notes.is_present()
            || body.patient_visible_note.is_present()
            || body.details.is_some()
            || body.currency.is_some()
        {
            return Err(err(
                StatusCode::FORBIDDEN,
                "Billing can only update cost handoff and billing fields",
            ));
        }
        return Ok(());
    }

    Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
}

fn is_valid_key_action(value: &str) -> bool {
    matches!(value, "received" | "stored" | "handed_over" | "returned")
}

fn is_valid_key_transition(current: Option<&str>, next: &str) -> bool {
    matches!(
        (current, next),
        (None, "received")
            | (Some("received"), "stored" | "handed_over" | "returned")
            | (Some("stored"), "handed_over" | "returned")
            | (Some("handed_over"), "returned")
            | (Some("returned"), "received")
    )
}

fn is_key_service_row(row: &sqlx::postgres::PgRow) -> bool {
    let searchable = [
        row.try_get::<String, _>("title").unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_code")
            .unwrap_or_default()
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_name_de")
            .unwrap_or_default()
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_name_ru")
            .unwrap_or_default()
            .unwrap_or_default(),
    ]
    .join(" ")
    .to_lowercase();

    ["key", "schlüssel", "schluessel", "ключ"]
        .iter()
        .any(|marker| searchable.contains(marker))
}

fn is_valid_partner_channel(value: &str) -> bool {
    matches!(
        value,
        "phone" | "email" | "messaging" | "in_person" | "other"
    )
}

fn is_valid_partner_outcome(value: &str) -> bool {
    matches!(
        value,
        "no_answer"
            | "reached"
            | "quote_requested"
            | "quote_received"
            | "follow_up_needed"
            | "booking_requested"
            | "booking_confirmed"
            | "declined"
            | "cancelled"
    )
}

async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    match can_access_service(state, auth, patient_id, None).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

/// Whether the actor may read a service (list and detail). The CEO assistant
/// reads every service and changes none (owner decision 2026-10-11, matrix
/// column "VIP-сервіси": "Перегляд"); for everybody else reading follows
/// [`can_access_service`]. Every write keeps its own role gate and
/// [`can_access_service`], neither of which admits the assistant.
async fn can_read_service(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    assigned_concierge_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::CeoAssistant {
        return super::patients::has_patient_access(state, auth, patient_id).await;
    }
    can_access_service(state, auth, patient_id, assigned_concierge_id).await
}

async fn can_access_service(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    assigned_concierge_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    if auth.role.has_full_access() {
        return Ok(true);
    }

    let admitted = if auth.role == Role::Billing
        || (auth.role == Role::Concierge && assigned_concierge_id == Some(auth.user_id))
    {
        true
    } else if !access::requires_patient_assignment(auth.role) {
        false
    } else {
        access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate concierge service access");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate concierge service access",
                )
            })?
    };
    if !admitted {
        return Ok(false);
    }

    // An explicit per-user deny on the patient (the rule
    // `patients::has_patient_access` honours) closes its services too; an
    // allow rule opens nothing beyond the checks above.
    Ok(
        !super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, false)
            .await?,
    )
}

fn parse_optional_datetime(
    value: Option<&str>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::DateTime::parse_from_rfc3339(raw)
            .map(|value| Some(value.with_timezone(&chrono::Utc)))
            .map_err(|_| "Invalid datetime (RFC3339)"),
        _ => Ok(None),
    }
}

/// Longest texts of a concierge service (QA T7-16: a 20 000-character note
/// reached the patient portal). A booking number and a partner's name or
/// contact are one line, as in the partner booking; notes stay generous.
const BOOKING_REFERENCE_MAX_CHARS: usize = 160;
const VENDOR_TEXT_MAX_CHARS: usize = 255;
const SERVICE_NOTE_MAX_CHARS: usize = 10_000;
const NOTE_FOR_PATIENT_MAX_CHARS: usize = 4_000;
const BILLING_NOTE_MAX_CHARS: usize = 4_000;
const PATIENT_NOTE_MAX_CHARS: usize = 4_000;

/// The error for the first text of a save longer than its limit: `(field,
/// value, stored value, limit)`. A stored text passes while the save keeps
/// it, so a service saved before the limits stays editable.
fn overlong_service_text(
    texts: &[(&'static str, Option<&str>, Option<&str>, usize)],
) -> Option<axum::response::Response> {
    texts.iter().find_map(|&(field, value, stored, max_chars)| {
        let value = value?.trim();
        if stored.is_some_and(|stored| stored.trim() == value) || value.chars().count() <= max_chars
        {
            return None;
        }
        Some(
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({
                    "error": "concierge_service_text_too_long",
                    "message": format!("{field} must not exceed {max_chars} characters"),
                    "field": field,
                    "max_length": max_chars,
                })),
            )
                .into_response(),
        )
    })
}

fn parse_optional_text_patch(
    value: &NullablePatchValue,
    existing: Option<String>,
    field: &'static str,
) -> Result<Option<String>, &'static str> {
    match value {
        NullablePatchValue::Missing => Ok(existing),
        NullablePatchValue::Null => Ok(None),
        NullablePatchValue::Value(serde_json::Value::String(value)) => {
            Ok(normalize_optional_text(Some(value)))
        }
        NullablePatchValue::Value(_) => match field {
            "booking_reference" => Err("booking_reference must be text or null"),
            "vendor_name" => Err("vendor_name must be text or null"),
            "vendor_contact" => Err("vendor_contact must be text or null"),
            "service_address" => Err("service_address must be text or null"),
            "service_notes" => Err("service_notes must be text or null"),
            "patient_visible_note" => Err("patient_visible_note must be text or null"),
            "billing_notes" => Err("billing_notes must be text or null"),
            _ => Err("field must be text or null"),
        },
    }
}

fn parse_optional_datetime_patch(
    value: &NullablePatchValue,
    existing: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, &'static str> {
    match value {
        NullablePatchValue::Missing => Ok(existing),
        NullablePatchValue::Null => Ok(None),
        NullablePatchValue::Value(serde_json::Value::String(value)) => {
            parse_optional_datetime(Some(value))
        }
        NullablePatchValue::Value(_) => Err("datetime field must be RFC3339 text or null"),
    }
}

fn normalize_positive_number(
    value: Option<f64>,
    default_value: f64,
    field: &'static str,
) -> Result<f64, &'static str> {
    let value = value.unwrap_or(default_value);
    if !value.is_finite() || value <= 0.0 {
        return match field {
            "quantity" => Err("quantity must be greater than zero"),
            _ => Err("value must be greater than zero"),
        };
    }
    if field == "quantity" && value.fract().abs() > f64::EPSILON {
        return Err("quantity must be a whole number");
    }
    Ok(value)
}

fn normalize_optional_non_negative(
    value: Option<f64>,
    field: &'static str,
) -> Result<Option<f64>, &'static str> {
    let Some(value) = value else {
        return Ok(None);
    };
    if !value.is_finite() || value < 0.0 {
        return match field {
            "unit_price" => Err("unit_price must be non-negative"),
            _ => Err("value must be non-negative"),
        };
    }
    Ok(Some(value))
}

fn parse_optional_non_negative_patch(
    value: &NullablePatchValue,
    existing: Option<f64>,
    field: &'static str,
) -> Result<Option<f64>, &'static str> {
    match value {
        NullablePatchValue::Missing => Ok(existing),
        NullablePatchValue::Null => Ok(None),
        NullablePatchValue::Value(serde_json::Value::Number(value)) => match value.as_f64() {
            Some(value) => normalize_optional_non_negative(Some(value), field),
            None => Err("value must be numeric or null"),
        },
        NullablePatchValue::Value(_) => Err("value must be numeric or null"),
    }
}

fn parse_optional_uuid_patch(
    value: &NullablePatchValue,
    existing: Option<Uuid>,
    field: &'static str,
) -> Result<Option<Uuid>, &'static str> {
    match value {
        NullablePatchValue::Missing => Ok(existing),
        NullablePatchValue::Null => Ok(None),
        NullablePatchValue::Value(serde_json::Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Uuid::parse_str(trimmed).map(Some).map_err(|_| match field {
                    "provider_id" => "provider_id must be a valid UUID or null",
                    "provider_service_id" => "provider_service_id must be a valid UUID or null",
                    "assigned_concierge_id" => "assigned_concierge_id must be a valid UUID or null",
                    "taxonomy_node_id" => "taxonomy_node_id must be a valid UUID or null",
                    _ => "field must be a valid UUID or null",
                })
            }
        }
        NullablePatchValue::Value(_) => match field {
            "provider_id" => Err("provider_id must be a valid UUID or null"),
            "provider_service_id" => Err("provider_service_id must be a valid UUID or null"),
            "assigned_concierge_id" => Err("assigned_concierge_id must be a valid UUID or null"),
            "taxonomy_node_id" => Err("taxonomy_node_id must be a valid UUID or null"),
            _ => Err("field must be a valid UUID or null"),
        },
    }
}

fn round_money(value: f64) -> f64 {
    crate::money::round_cents_f64(value)
}

fn is_valid_service_kind(value: &str) -> bool {
    matches!(
        value,
        "hotel"
            | "transfer"
            | "vip_terminal"
            | "flight"
            | "chauffeur"
            | "translation_support"
            | "other"
    )
}

fn is_valid_service_status(value: &str) -> bool {
    matches!(
        value,
        "planned" | "booked" | "confirmed" | "in_service" | "completed" | "cancelled"
    )
}

fn is_allowed_service_status_transition(current: &str, next: &str, can_reopen: bool) -> bool {
    if current == next {
        return true;
    }

    matches!(
        (current, next),
        ("planned", "in_service" | "cancelled")
            | ("booked", "cancelled")
            | ("confirmed", "in_service" | "cancelled")
            | ("in_service", "completed" | "cancelled")
    ) || (can_reopen
        && matches!(
            (current, next),
            ("completed", "in_service") | ("cancelled", "planned")
        ))
}

fn is_valid_billing_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "ready" | "billed" | "settled" | "waived" | "reversed"
    )
}

/// The service kind a non-medical partner category implies, when it is
/// unambiguous. Restaurants, culture, wellness and similar partners are
/// "other" whatever their booking is called.
fn service_kind_for_taxonomy(code: &str) -> Option<&'static str> {
    match code {
        "nonmedical_hotels" | "nonmedical_private_accommodation" => Some("hotel"),
        "nonmedical_chauffeur" => Some("chauffeur"),
        "nonmedical_ground_transport" | "nonmedical_car_rental" => Some("transfer"),
        "nonmedical_aviation" | "nonmedical_business_aviation" => Some("flight"),
        "nonmedical_restaurants"
        | "nonmedical_cafe"
        | "nonmedical_bars"
        | "nonmedical_catering"
        | "nonmedical_private_cook"
        | "nonmedical_gastronomy_nutrition"
        | "nonmedical_culture"
        | "nonmedical_spa_wellness"
        | "nonmedical_wellness_freizeit"
        | "nonmedical_sport"
        | "nonmedical_nightclubs"
        | "nonmedical_legal"
        | "nonmedical_admin_legal"
        | "nonmedical_government_offices" => Some("other"),
        _ => None,
    }
}

/// Derives the service kind of a service created without an explicit one:
/// from the partner category first, then from an appointment category that
/// already names a kind, and only then from words of the category and title.
fn derive_service_kind(taxonomy_code: Option<&str>, category: Option<&str>, title: &str) -> String {
    if let Some(kind) = taxonomy_code.and_then(service_kind_for_taxonomy) {
        return kind.to_string();
    }
    let category = category.unwrap_or_default().trim().to_lowercase();
    if is_valid_service_kind(&category) {
        return category;
    }
    let normalized = format!("{category} {}", title.to_lowercase());
    let words = normalized
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    let has_word = |candidates: &[&str]| words.iter().any(|word| candidates.contains(word));
    // A ticket alone is a museum, theatre or event ticket; only an air
    // ticket books a flight.
    let air_ticket = has_word(&["ticket", "tickets"])
        && has_word(&["air", "plane", "airline", "airlines", "boarding"]);

    // A ride names the place it starts or ends at ("Chauffeur Hotel →
    // Helios"): the ride words win over the hotel, which is only the kind
    // when nothing else is named (QA 2026-11-11 L1: a chauffeur ride was
    // stored as «Hotel»).
    if has_word(&["vip"]) && normalized.contains("terminal") {
        "vip_terminal".to_string()
    } else if normalized.contains("flight") || air_ticket {
        "flight".to_string()
    } else if normalized.contains("chauffeur") || normalized.contains("driver") {
        "chauffeur".to_string()
    } else if normalized.contains("transfer") || normalized.contains("airport") {
        "transfer".to_string()
    } else if normalized.contains("hotel") {
        "hotel".to_string()
    } else if normalized.contains("translation") {
        "translation_support".to_string()
    } else {
        "other".to_string()
    }
}

fn normalize_optional_text(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn can_patient_cancel_service(row: &sqlx::postgres::PgRow) -> bool {
    row.try_get::<String, _>("request_source")
        .map(|value| value == "patient_portal")
        .unwrap_or(false)
        && row
            .try_get::<String, _>("status")
            .map(|value| value == "planned")
            .unwrap_or(false)
        && row
            .try_get::<Option<String>, _>("booking_reference")
            .unwrap_or_default()
            .is_none()
}

/// The service as the patient sees it (S2-1, owner decision 2026-11-11):
/// the patient's own request note, the note staff wrote for the patient, and
/// what is meant for the patient — booking reference, vendor, address, time.
/// The internal staff note, the billing note, the vendor's contact and every
/// amount of the internal calculation (estimate, quantity, unit price) stay
/// with staff; the patient sees only the budget they typed into their own
/// request (`patient_budget`, owner 2026-11-11).
fn build_portal_service_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    // The own fields of the kind (persons, time, pickup place, event) are
    // the patient's booking facts, never a staff note (owner 2026-11-12).
    let (details_kind, details) = details::details_json(row);
    serde_json::json!({
        "details_kind": details_kind,
        "details": details,
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
        "appointment_title": row.try_get::<Option<String>, _>("appointment_title").unwrap_or_default(),
        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "provider_service_id": row.try_get::<Option<Uuid>, _>("provider_service_id").unwrap_or_default(),
        "provider_service_name": row.try_get::<Option<String>, _>("provider_service_name").unwrap_or_default(),
        "assigned_concierge_name": row.try_get::<Option<String>, _>("assigned_concierge_name").unwrap_or_default(),
        "service_kind": row.try_get::<String, _>("service_kind").unwrap_or_default(),
        "taxonomy_node_id": row.try_get::<Option<Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
        "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
        "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
        "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
        "title": row.try_get::<String, _>("title").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "booking_reference": row.try_get::<Option<String>, _>("booking_reference").unwrap_or_default(),
        "vendor_name": row.try_get::<Option<String>, _>("vendor_name").unwrap_or_default(),
        "service_address": row.try_get::<Option<String>, _>("service_address").unwrap_or_default(),
        "starts_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "ends_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "patient_note": row.try_get::<Option<String>, _>("patient_request_note").unwrap_or_default(),
        // The patient's own budget from the request; never the internal estimate.
        "patient_budget": row.try_get::<Option<rust_decimal::Decimal>, _>("patient_budget").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "patient_visible_note": row.try_get::<Option<String>, _>("patient_visible_note").unwrap_or_default(),
        "request_source": row.try_get::<String, _>("request_source").unwrap_or_else(|_| "staff".to_string()),
        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "can_cancel": can_patient_cancel_service(row),
    })
}

fn build_service_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let patient_name = format!(
        "{} {}",
        row.try_get::<String, _>("first_name").unwrap_or_default(),
        row.try_get::<String, _>("last_name").unwrap_or_default()
    );

    let mut service = serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
        "patient_name": patient_name,
        "patient_pid": row.try_get::<String, _>("patient_code").unwrap_or_default(),
        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
        "appointment_title": row.try_get::<Option<String>, _>("appointment_title").unwrap_or_default(),
        // The order the service counts for: linked directly, or through its
        // non-medical appointment (QA 2026-11-11 L1).
        "order_id": row.try_get::<Option<Uuid>, _>("linked_order_id").unwrap_or_default(),
        "order_number": row.try_get::<Option<String>, _>("linked_order_number").unwrap_or_default(),
        "order_linked_directly": row.try_get::<Option<Uuid>, _>("direct_order_id").unwrap_or_default().is_some(),
        "task_eligible": row.try_get::<bool, _>("task_eligible").unwrap_or(false),
        "linked_task_id": row.try_get::<Option<Uuid>, _>("linked_task_id").unwrap_or_default(),
        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "provider_service_id": row.try_get::<Option<Uuid>, _>("provider_service_id").unwrap_or_default(),
        "provider_service_name": row.try_get::<Option<String>, _>("provider_service_name").unwrap_or_default(),
        "assigned_concierge_id": row.try_get::<Option<Uuid>, _>("assigned_concierge_id").unwrap_or_default(),
        "assigned_concierge_name": row.try_get::<Option<String>, _>("assigned_concierge_name").unwrap_or_default(),
        "service_kind": row.try_get::<String, _>("service_kind").unwrap_or_default(),
        "taxonomy_node_id": row.try_get::<Option<Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
        "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
        "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
        "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
        "title": row.try_get::<String, _>("title").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "booking_reference": row.try_get::<Option<String>, _>("booking_reference").unwrap_or_default(),
        "vendor_name": row.try_get::<Option<String>, _>("vendor_name").unwrap_or_default(),
        "vendor_contact": row.try_get::<Option<String>, _>("vendor_contact").unwrap_or_default(),
        "service_address": row.try_get::<Option<String>, _>("service_address").unwrap_or_default(),
        "starts_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "ends_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "cost_estimate": row.try_get::<Option<rust_decimal::Decimal>, _>("cost_estimate").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "actual_cost": row.try_get::<Option<rust_decimal::Decimal>, _>("actual_cost").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "quantity": row.try_get::<rust_decimal::Decimal, _>("quantity").map(|value| value.round_commercial(2).normalize().to_string()).unwrap_or_else(|_| "1".to_string()),
        "unit_price": row.try_get::<Option<rust_decimal::Decimal>, _>("unit_price").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "billing_status": row.try_get::<String, _>("billing_status").unwrap_or_default(),
        "key_status": row.try_get::<Option<String>, _>("key_status").unwrap_or_default(),
        "key_responsible_user_id": row.try_get::<Option<Uuid>, _>("key_responsible_user_id").unwrap_or_default(),
        "key_responsible_user_name": row.try_get::<Option<String>, _>("key_responsible_user_name").unwrap_or_default(),
        "key_status_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("key_status_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        // Internal staff note; never sent to the patient.
        "service_notes": row.try_get::<Option<String>, _>("service_notes").unwrap_or_default(),
        // The patient's own request text, read-only for staff.
        "patient_note": row.try_get::<Option<String>, _>("patient_request_note").unwrap_or_default(),
        // The patient's own budget from the request, read-only for staff.
        "patient_budget": row.try_get::<Option<rust_decimal::Decimal>, _>("patient_budget").unwrap_or_default().map(|value| value.round_cents().to_string()),
        // The only staff text the patient portal shows.
        "patient_visible_note": row.try_get::<Option<String>, _>("patient_visible_note").unwrap_or_default(),
        "billing_notes": row.try_get::<Option<String>, _>("billing_notes").unwrap_or_default(),
        "request_source": row.try_get::<String, _>("request_source").unwrap_or_else(|_| "staff".to_string()),
        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "billed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("billed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "billing_reversed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("billing_reversed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "billing_reversal_reason": row.try_get::<Option<String>, _>("billing_reversal_reason").unwrap_or_default(),
        "billing_reversal_order_leistung_id": row.try_get::<Option<Uuid>, _>("billing_reversal_order_leistung_id").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    });
    // The own fields of the service kind (restaurant, transfer, tickets).
    let (details_kind, details) = details::details_json(row);
    if let Some(object) = service.as_object_mut() {
        object.insert("details_kind".to_string(), details_kind);
        object.insert("details".to_string(), details);
    }
    service
}

/// What a role without medical access must not see of a service: the
/// context of a linked medical appointment, and the details of a linked
/// medical provider. A service without a provider (a restaurant or florist
/// booked directly) keeps its vendor and booking details visible.
#[derive(Clone, Copy, Default)]
struct ServiceRedaction {
    medical_appointment: bool,
    medical_provider: bool,
}

impl ServiceRedaction {
    fn hides_notes(self) -> bool {
        self.medical_appointment || self.medical_provider
    }
}

/// The patch of a field the caller only sees redacted is ignored.
fn visible_patch<'a>(
    patch: &'a NullablePatchValue,
    hidden: bool,
    unchanged: &'a NullablePatchValue,
) -> &'a NullablePatchValue {
    if hidden { unchanged } else { patch }
}

fn service_redaction_for_role(row: &sqlx::postgres::PgRow, role: Role) -> ServiceRedaction {
    if role.can_see_medical_data() {
        return ServiceRedaction::default();
    }
    let has_appointment = row
        .try_get::<Option<Uuid>, _>("appointment_id")
        .unwrap_or_default()
        .is_some();
    let appointment_type = row
        .try_get::<Option<String>, _>("linked_appointment_type")
        .unwrap_or_default();
    let has_provider = row
        .try_get::<Option<Uuid>, _>("provider_id")
        .unwrap_or_default()
        .is_some();
    let provider_type = row
        .try_get::<Option<String>, _>("linked_provider_type")
        .unwrap_or_default();
    ServiceRedaction {
        medical_appointment: has_appointment && appointment_type.as_deref() != Some("non_medical"),
        medical_provider: has_provider && provider_type.as_deref() != Some("non_medical"),
    }
}

fn build_service_json_for_role(row: &sqlx::postgres::PgRow, role: Role) -> serde_json::Value {
    let mut value = build_service_json(row);
    let redaction = service_redaction_for_role(row, role);

    let Some(service) = value.as_object_mut() else {
        return value;
    };
    // The UI names a redacted service in the viewer's language
    // ("Сервисный запрос" / "Serviceanfrage"); the English title is only a
    // fallback for API clients.
    service.insert(
        "title_redacted".to_string(),
        serde_json::Value::Bool(redaction.medical_appointment || redaction.medical_provider),
    );
    if redaction.medical_appointment {
        service.insert(
            "title".to_string(),
            serde_json::Value::String("Service request".to_string()),
        );
        service.insert("appointment_title".to_string(), serde_json::Value::Null);
    }

    if redaction.hides_notes() {
        for field in [
            "service_notes",
            "patient_note",
            "patient_visible_note",
            "details_kind",
        ] {
            service.insert(field.to_string(), serde_json::Value::Null);
        }
        service.insert("details".to_string(), serde_json::json!({}));
    }

    if redaction.medical_provider {
        service.insert(
            "title".to_string(),
            serde_json::Value::String("Service request".to_string()),
        );
        for field in [
            "provider_id",
            "provider_name",
            "provider_service_id",
            "provider_service_name",
            "vendor_name",
            "vendor_contact",
            "booking_reference",
            "service_address",
            "taxonomy_node_id",
            "taxonomy_node_code",
            "taxonomy_node_name_de",
            "taxonomy_node_name_ru",
        ] {
            service.insert(field.to_string(), serde_json::Value::Null);
        }
    }

    value
}

/// The service as this actor sees it, with what the actor may change now:
/// the service statuses its task rules allow (Q1), the billing moves (Q3)
/// and whether the amounts are locked because the service is billed (for the
/// concierge also because accounting approved one of its receipts).
fn build_service_json_for_actor(row: &sqlx::postgres::PgRow, auth: &AuthUser) -> serde_json::Value {
    let mut value = build_service_json_for_role(row, auth.role);
    let state = service_tasks::ServiceTaskState::from_row(row);
    let task_eligible = row.try_get::<bool, _>("task_eligible").unwrap_or(false);
    let mut allowed_statuses = if state.linked_task_id.is_none() && !task_eligible {
        standalone_allowed_statuses(auth, &state.service_status)
    } else {
        service_tasks::allowed_service_statuses(auth, &state.facts())
    };
    // A service that starts on a later day is not offered as completed (C-3).
    if state.service_status != "completed" && completion_blocking_start(row).is_some() {
        allowed_statuses.retain(|status| status != "completed");
    }
    // An approved receipt locks the costs and the cancellation for the
    // concierge (QA 2026-12-08 T7-04): the form shows the amounts read-only
    // and does not offer «cancelled».
    let has_posted_receipt = row
        .try_get::<bool, _>("has_posted_receipt")
        .unwrap_or(false);
    let receipt_locked = has_posted_receipt && service_tasks::posted_receipt_locks(auth.role);
    if receipt_locked && state.service_status != "cancelled" {
        allowed_statuses.retain(|status| status != "cancelled");
    }
    if let Some(service) = value.as_object_mut() {
        service.insert(
            "has_posted_receipt".to_string(),
            serde_json::json!(has_posted_receipt),
        );
        service.insert(
            "linked_task_status".to_string(),
            serde_json::json!(
                row.try_get::<Option<String>, _>("linked_task_status")
                    .unwrap_or_default()
            ),
        );
        service.insert(
            "allowed_statuses".to_string(),
            serde_json::json!(allowed_statuses),
        );
        service.insert(
            "allowed_billing_statuses".to_string(),
            serde_json::json!(service_tasks::allowed_billing_statuses(
                auth.role,
                &state.service_status,
                &state.billing_status,
            )),
        );
        service.insert(
            "financial_locked".to_string(),
            serde_json::json!(
                service_tasks::is_financially_locked(&state.billing_status) || receipt_locked
            ),
        );
        service.insert(
            "booking_decision_required_at".to_string(),
            serde_json::json!(
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(
                    "booking_decision_required_at"
                )
                .unwrap_or_default()
                .map(|value| value.to_rfc3339())
            ),
        );
        service.insert(
            "linked_appointment_status".to_string(),
            serde_json::json!(
                row.try_get::<Option<String>, _>("linked_appointment_status")
                    .unwrap_or_default()
            ),
        );
    }
    value
}

/// The start of a service that begins on a later Berlin day than today: such
/// a service cannot be completed yet (the appointment rule "not completed
/// before its date", concierge QA 2026-11-12 C-3). `None` when the service
/// has no start or starts today or earlier.
fn completion_blocking_start(row: &sqlx::postgres::PgRow) -> Option<chrono::DateTime<chrono::Utc>> {
    let starts_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
        .ok()
        .flatten()?;
    service_tasks::completion_precedes_start(starts_at, crate::app_time::today())
        .then_some(starts_at)
}

/// A legacy service in a medical context never gets a task; its status keeps
/// the service lifecycle (reopening for CEO and patient manager).
fn standalone_allowed_statuses(auth: &AuthUser, current: &str) -> Vec<String> {
    let mut allowed = vec![current.to_string()];
    if !matches!(
        auth.role,
        Role::Ceo | Role::PatientManager | Role::Concierge
    ) {
        return allowed;
    }
    let can_reopen = matches!(auth.role, Role::Ceo | Role::PatientManager);
    for target in ["planned", "in_service", "completed", "cancelled"] {
        if target != current && is_allowed_service_status_transition(current, target, can_reopen) {
            allowed.push(target.to_string());
        }
    }
    allowed
}

fn build_key_event_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "task_id": row.try_get::<Uuid, _>("task_id").unwrap_or_default(),
        "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
        "action": row.try_get::<String, _>("action").unwrap_or_default(),
        "responsible_user_id": row.try_get::<Uuid, _>("responsible_user_id").unwrap_or_default(),
        "responsible_user_name": row.try_get::<String, _>("responsible_user_name").unwrap_or_default(),
        "occurred_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("occurred_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
        "recorded_by": row.try_get::<Uuid, _>("recorded_by").unwrap_or_default(),
        "recorded_by_name": row.try_get::<String, _>("recorded_by_name").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

fn build_partner_interaction_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "task_id": row.try_get::<Uuid, _>("task_id").unwrap_or_default(),
        "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
        "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
        "channel": row.try_get::<String, _>("channel").unwrap_or_default(),
        "direction": row.try_get::<String, _>("direction").unwrap_or_default(),
        "outcome": row.try_get::<String, _>("outcome").unwrap_or_default(),
        "occurred_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("occurred_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "contact_person": row.try_get::<Option<String>, _>("contact_person").unwrap_or_default(),
        "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
        "quoted_cost": row.try_get::<Option<rust_decimal::Decimal>, _>("quoted_cost").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "quoted_currency": row.try_get::<Option<String>, _>("quoted_currency").unwrap_or_default(),
        "applied_as_cost_estimate_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("applied_as_cost_estimate_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "applied_by": row.try_get::<Option<Uuid>, _>("applied_by").unwrap_or_default(),
        "applied_by_name": row.try_get::<Option<String>, _>("applied_by_name").unwrap_or_default(),
        "recorded_by": row.try_get::<Uuid, _>("recorded_by").unwrap_or_default(),
        "recorded_by_name": row.try_get::<String, _>("recorded_by_name").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

async fn load_patient_label(state: &AppState, patient_id: Uuid) -> Option<String> {
    sqlx::query(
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
}

#[cfg(test)]
mod service_kind_tests {
    use super::derive_service_kind;

    #[test]
    fn a_ticket_alone_is_not_a_flight() {
        assert_eq!(derive_service_kind(None, None, "Museum tickets"), "other");
        assert_eq!(
            derive_service_kind(None, None, "Ticket für die Oper"),
            "other"
        );
        assert_eq!(
            derive_service_kind(None, None, "Plane ticket to Kyiv"),
            "flight"
        );
        assert_eq!(derive_service_kind(None, None, "Flight home"), "flight");
    }

    #[test]
    fn a_ride_from_the_hotel_is_not_a_hotel() {
        assert_eq!(
            derive_service_kind(None, None, "QA-LC Chauffeur Hotel → Helios (Concierge)"),
            "chauffeur"
        );
        assert_eq!(
            derive_service_kind(None, None, "Hotel transfer to the clinic"),
            "transfer"
        );
        assert_eq!(derive_service_kind(None, None, "Hotel Adlon"), "hotel");
        assert_eq!(derive_service_kind(None, None, "Begleitung"), "other");
    }

    #[test]
    fn the_partner_category_and_an_explicit_category_win_over_the_title() {
        assert_eq!(
            derive_service_kind(
                Some("nonmedical_restaurants"),
                None,
                "Hotel restaurant dinner"
            ),
            "other"
        );
        assert_eq!(
            derive_service_kind(Some("nonmedical_hotels"), None, "Room"),
            "hotel"
        );
        assert_eq!(
            derive_service_kind(None, Some("transfer"), "Hotel pickup"),
            "transfer"
        );
        assert_eq!(
            derive_service_kind(Some("nonmedical_other"), Some("Freizeit"), "VIP terminal"),
            "vip_terminal"
        );
    }
}

#[cfg(test)]
mod completion_tests {
    use super::normalize_optional_non_negative;
    use crate::services::concierge_service_tasks::completion_precedes_start;
    use chrono::{NaiveDate, TimeZone, Utc};

    #[test]
    fn a_service_of_a_later_berlin_day_is_not_completed_yet() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
        // 13.11 08:00 Berlin.
        let tomorrow = Utc.with_ymd_and_hms(2026, 11, 13, 7, 0, 0).unwrap();
        assert!(completion_precedes_start(tomorrow, today));
        // 12.11 22:30 Berlin: today counts.
        let late_today = Utc.with_ymd_and_hms(2026, 11, 12, 21, 30, 0).unwrap();
        assert!(!completion_precedes_start(late_today, today));
        // 13.11 00:30 Berlin, still 12.11 in UTC: a later day.
        let after_midnight = Utc.with_ymd_and_hms(2026, 11, 12, 23, 30, 0).unwrap();
        assert!(completion_precedes_start(after_midnight, today));
    }

    #[test]
    fn negative_amounts_are_refused_on_create() {
        assert_eq!(
            normalize_optional_non_negative(Some(-5.0), "cost_estimate"),
            Err("value must be non-negative")
        );
        assert_eq!(
            normalize_optional_non_negative(Some(-0.01), "actual_cost"),
            Err("value must be non-negative")
        );
        assert_eq!(
            normalize_optional_non_negative(Some(95.25), "cost_estimate"),
            Ok(Some(95.25))
        );
        assert_eq!(
            normalize_optional_non_negative(None, "actual_cost"),
            Ok(None)
        );
    }
}
