use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::types::Decimal;
use uuid::Uuid;

use crate::state::AppState;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RealtimeEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
    pub id: Uuid,
    #[serde(rename = "type")]
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub actor_user_id: Option<Uuid>,
    pub target_user_ids: Vec<Uuid>,
    pub role_names: Vec<String>,
    pub payload: Value,
    pub occurred_at: String,
}

impl RealtimeEvent {
    pub fn new(
        event_type: impl Into<String>,
        entity_type: impl Into<String>,
        entity_id: Uuid,
    ) -> Self {
        Self {
            seq: None,
            id: Uuid::new_v4(),
            event_type: event_type.into(),
            entity_type: entity_type.into(),
            entity_id,
            patient_id: None,
            actor_user_id: None,
            target_user_ids: Vec::new(),
            role_names: Vec::new(),
            payload: json!({}),
            occurred_at: Utc::now().to_rfc3339(),
        }
    }

    pub fn patient_id(mut self, patient_id: Uuid) -> Self {
        self.patient_id = Some(patient_id);
        self
    }

    pub fn actor(mut self, actor_user_id: Option<Uuid>) -> Self {
        self.actor_user_id = actor_user_id;
        self
    }

    pub fn target_users(mut self, target_user_ids: Vec<Uuid>) -> Self {
        self.target_user_ids = dedupe_uuids(target_user_ids);
        self
    }

    pub fn roles(mut self, role_names: &[&str]) -> Self {
        self.role_names = role_names.iter().map(|role| (*role).to_string()).collect();
        self
    }

    pub fn payload(mut self, payload: Value) -> Self {
        self.payload = payload;
        self
    }
}

pub async fn publish_event(state: &AppState, mut event: RealtimeEvent) {
    match persist_realtime_event(state, &event).await {
        Ok((seq, occurred_at)) => {
            event.seq = Some(seq);
            event.occurred_at = occurred_at.to_rfc3339();
        }
        Err(error) => {
            tracing::warn!(
                error = %error,
                event_id = %event.id,
                event_type = %event.event_type,
                "failed to persist realtime event"
            );
        }
    }

    let _ = state.realtime_events.send(event);
}

pub async fn publish_company_finance_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    entity_type: &str,
    entity_id: Uuid,
    payload: Value,
) {
    publish_event(
        state,
        RealtimeEvent::new(event_type, entity_type, entity_id)
            .actor(actor_user_id)
            .roles(&["ceo", "billing"])
            .payload(payload),
    )
    .await;
}

pub async fn latest_realtime_event_seq(state: &AppState) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>("SELECT COALESCE(MAX(seq), 0) FROM realtime_events")
        .fetch_one(&state.db)
        .await
}

pub async fn load_realtime_events_after(
    state: &AppState,
    after_seq: i64,
    limit: i64,
) -> Result<Vec<RealtimeEvent>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT seq, id, event_type, entity_type, entity_id, patient_id, actor_user_id,
                  target_user_ids, role_names, payload, occurred_at
           FROM realtime_events
           WHERE seq > $1
           ORDER BY seq ASC
           LIMIT $2"#,
    )
    .bind(after_seq)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| row_to_realtime_event(&row).ok())
        .collect())
}

pub async fn publish_patient_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    patient_id: Uuid,
    payload: Value,
) {
    publish_patient_event_with_targets(
        state,
        actor_user_id,
        event_type,
        patient_id,
        Vec::new(),
        payload,
    )
    .await;
}

pub async fn publish_patient_event_with_targets(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    patient_id: Uuid,
    extra_target_user_ids: Vec<Uuid>,
    payload: Value,
) {
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend(extra_target_user_ids);
    if let Some(actor_user_id) = actor_user_id {
        target_user_ids.push(actor_user_id);
    }

    publish_event(
        state,
        RealtimeEvent::new(event_type, "patient", patient_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "ceo_assistant", "billing"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_appointment_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    appointment_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        "SELECT patient_id, order_id, owner_user_id, interpreter_id FROM appointments WHERE id = $1",
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let order_id: Option<Uuid> = row.try_get("order_id").unwrap_or_default();
    let owner_user_id: Option<Uuid> = row.try_get("owner_user_id").unwrap_or_default();
    let interpreter_id: Option<Uuid> = row.try_get("interpreter_id").unwrap_or_default();
    let mut payload = payload;
    if let Some(order_id) = order_id
        && let Some(map) = payload.as_object_mut()
    {
        map.entry("order_id".to_string())
            .or_insert_with(|| Value::String(order_id.to_string()));
    }
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend(
        [actor_user_id, owner_user_id, interpreter_id]
            .into_iter()
            .flatten(),
    );

    publish_event(
        state,
        RealtimeEvent::new(event_type, "appointment", appointment_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_deleted_appointment_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    appointment_id: Uuid,
    patient_id: Uuid,
    owner_user_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    payload: Value,
) {
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend(
        [actor_user_id, owner_user_id, interpreter_id]
            .into_iter()
            .flatten(),
    );

    publish_event(
        state,
        RealtimeEvent::new("appointment.deleted", "appointment", appointment_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_appointment_request_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    request_id: Uuid,
    patient_id: Uuid,
    requested_by: Option<Uuid>,
    payload: Value,
) {
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend([actor_user_id, requested_by].into_iter().flatten());

    publish_event(
        state,
        RealtimeEvent::new(event_type, "appointment_request", request_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo"])
            .payload(payload),
    )
    .await;
    publish_patient_portal_request_changed(state, actor_user_id, patient_id).await;
}

pub async fn publish_concierge_service_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    service_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        "SELECT patient_id, assigned_concierge_id, request_source FROM concierge_services WHERE id = $1",
    )
    .bind(service_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let assigned_concierge_id: Option<Uuid> =
        row.try_get("assigned_concierge_id").unwrap_or_default();
    let from_portal = row
        .try_get::<String, _>("request_source")
        .is_ok_and(|source| source == "patient_portal");
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend([actor_user_id, assigned_concierge_id].into_iter().flatten());

    publish_event(
        state,
        RealtimeEvent::new(event_type, "concierge_service", service_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "billing"])
            .payload(payload),
    )
    .await;
    if from_portal {
        publish_patient_portal_request_changed(state, actor_user_id, patient_id).await;
    }
}

pub async fn publish_deleted_concierge_service_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    service_id: Uuid,
    patient_id: Uuid,
    assigned_concierge_id: Option<Uuid>,
    payload: Value,
) {
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend([actor_user_id, assigned_concierge_id].into_iter().flatten());

    publish_event(
        state,
        RealtimeEvent::new("concierge_service.deleted", "concierge_service", service_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "billing"])
            .payload(payload),
    )
    .await;
    publish_patient_portal_request_changed(state, actor_user_id, patient_id).await;
}

pub async fn publish_document_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    document_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query("SELECT patient_id, uploaded_by FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_optional(&state.db)
        .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return;
    };
    let uploaded_by: Option<Uuid> = row.try_get("uploaded_by").unwrap_or_default();
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend([actor_user_id, uploaded_by].into_iter().flatten());

    publish_event(
        state,
        RealtimeEvent::new(event_type, "document", document_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "billing"])
            .payload(payload),
    )
    .await;
    if event_type.starts_with("document.translation_") {
        publish_patient_portal_request_changed(state, actor_user_id, patient_id).await;
    }
}

pub async fn sync_order_payment_notifications(
    state: &AppState,
    order_id: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(20260907, 2050)")
        .fetch_one(&mut *tx)
        .await?;
    if !locked {
        return Ok(0);
    }
    let changes = sqlx::query(
        r#"SELECT tracking.*, previous.payment_status AS previous_status
           FROM order_payment_tracking tracking
           LEFT JOIN order_payment_notification_state previous ON previous.order_id=tracking.order_id
           WHERE ($1::uuid IS NULL OR tracking.order_id=$1)
             AND (tracking.signed OR tracking.received_amount > 0 OR previous.order_id IS NOT NULL)
             AND (previous.order_id IS NULL
               OR previous.payment_status IS DISTINCT FROM tracking.payment_status
               OR previous.required_amount IS DISTINCT FROM tracking.required_amount
               OR previous.received_amount IS DISTINCT FROM tracking.received_amount
               OR previous.due_at IS DISTINCT FROM tracking.prepayment_due_at
               OR previous.signed IS DISTINCT FROM tracking.signed)"#,
    )
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut deliveries = Vec::new();
    let mut changed_orders = Vec::new();
    for row in changes {
        let order: Uuid = row.try_get("order_id")?;
        let status: String = row.try_get("payment_status")?;
        let previous: Option<String> = row.try_get("previous_status")?;
        let required: Decimal = row.try_get("required_amount")?;
        let received: Decimal = row.try_get("received_amount")?;
        let remaining: Decimal = row.try_get("remaining_amount")?;
        let due: Option<chrono::DateTime<Utc>> = row.try_get("prepayment_due_at")?;
        let signed: bool = row.try_get("signed")?;
        changed_orders.push((order, row.try_get::<Option<Uuid>, _>("source_lead_id")?));
        if status != "not_required"
            && (previous.is_some()
                || status != "paid"
                || (order_id.is_some() && received > Decimal::ZERO))
        {
            let body = json!({
                "order_number": row.try_get::<String, _>("order_number")?,
                "payment_status": status,
                "required_amount": required.normalize().to_string(),
                "received_amount": received.normalize().to_string(),
                "remaining_amount": remaining.normalize().to_string(),
                "currency": row.try_get::<String, _>("currency")?,
                "due_at": due.map(|date| date.to_rfc3339()),
            })
            .to_string();
            let notifications = sqlx::query(
                r#"INSERT INTO user_notifications(user_id,kind,title,body,entity_type,entity_id)
                   SELECT recipient.id,'order_payment_status','Payment status updated',$2,'order',$1
                   FROM users recipient
                   WHERE recipient.is_active AND (
                     recipient.role IN ('ceo','billing')
                     OR (recipient.role='patient_manager' AND EXISTS (
                       SELECT 1 FROM patient_assignments assignment JOIN orders o ON o.patient_id=assignment.patient_id
                       WHERE o.id=$1 AND assignment.user_id=recipient.id AND assignment.revoked_at IS NULL))
                     OR (recipient.role='patient_manager' AND EXISTS (
                       SELECT 1 FROM orders o JOIN leads lead ON lead.id=o.source_lead_id
                       WHERE o.id=$1 AND lead.created_by=recipient.id))
                   ) RETURNING id,user_id"#,
            )
            .bind(order)
            .bind(body)
            .fetch_all(&mut *tx)
            .await?;
            for notification in notifications {
                deliveries.push((
                    notification.try_get::<Uuid, _>("id")?,
                    notification.try_get::<Uuid, _>("user_id")?,
                    order,
                ));
            }
        }
        sqlx::query(
            r#"INSERT INTO order_payment_notification_state(order_id,payment_status,required_amount,received_amount,due_at,signed)
               VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(order_id) DO UPDATE SET
               payment_status=EXCLUDED.payment_status,required_amount=EXCLUDED.required_amount,
               received_amount=EXCLUDED.received_amount,due_at=EXCLUDED.due_at,signed=EXCLUDED.signed,updated_at=now()"#,
        )
        .bind(order)
        .bind(status)
        .bind(required)
        .bind(received)
        .bind(due)
        .bind(signed)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    for (order, lead) in changed_orders {
        publish_order_event(
            state,
            None,
            "order.payment_status_changed",
            order,
            json!({}),
        )
        .await;
        if let Some(lead) = lead {
            publish_lead_event(state, None, "lead.payment_status_changed", lead, json!({})).await;
        }
    }
    for (notification, user, order) in &deliveries {
        publish_notification_event(
            state,
            *user,
            "notification.created",
            Some(*notification),
            json!({ "entity_type": "order", "entity_id": order }),
        )
        .await;
    }
    Ok(deliveries.len() as u64)
}

pub async fn publish_invoice_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    invoice_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query("SELECT patient_id, created_by, order_id FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&state.db)
        .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    if let Ok(order_id) = row.try_get::<Uuid, _>("order_id")
        && let Err(error) = sync_order_payment_notifications(state, Some(order_id)).await
    {
        tracing::error!(%error, %order_id, "notify invoice payment change");
    }

    let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
    let created_by: Option<Uuid> = row.try_get("created_by").unwrap_or_default();
    let mut target_user_ids = if let Some(pid) = patient_id {
        load_active_patient_assignment_user_ids(state, pid)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    target_user_ids.extend([actor_user_id, created_by].into_iter().flatten());

    let mut event = RealtimeEvent::new(event_type, "invoice", invoice_id)
        .actor(actor_user_id)
        .target_users(target_user_ids)
        .roles(&["ceo", "ceo_assistant", "billing"])
        .payload(payload);
    if let Some(pid) = patient_id {
        event = event.patient_id(pid);
    }
    publish_event(state, event).await;
}

pub async fn publish_privacy_request_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    request_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        r#"SELECT patient_id, requested_by, reviewed_by, executed_by
           FROM patient_privacy_requests
           WHERE id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let requested_by: Option<Uuid> = row.try_get("requested_by").unwrap_or_default();
    let reviewed_by: Option<Uuid> = row.try_get("reviewed_by").unwrap_or_default();
    let executed_by: Option<Uuid> = row.try_get("executed_by").unwrap_or_default();
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend(
        [actor_user_id, requested_by, reviewed_by, executed_by]
            .into_iter()
            .flatten(),
    );

    publish_event(
        state,
        RealtimeEvent::new(event_type, "privacy_request", request_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "it_admin"])
            .payload(payload),
    )
    .await;
    publish_patient_portal_request_changed(state, actor_user_id, patient_id).await;
}

pub async fn publish_feedback_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    feedback_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        r#"SELECT patient_id, submitted_by, patient_manager_id, interpreter_id, concierge_id
           FROM patient_feedback_forms
           WHERE id = $1"#,
    )
    .bind(feedback_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let submitted_by: Option<Uuid> = row.try_get("submitted_by").unwrap_or_default();
    let patient_manager_id: Option<Uuid> = row.try_get("patient_manager_id").unwrap_or_default();
    let interpreter_id: Option<Uuid> = row.try_get("interpreter_id").unwrap_or_default();
    let concierge_id: Option<Uuid> = row.try_get("concierge_id").unwrap_or_default();
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend(
        [
            actor_user_id,
            submitted_by,
            patient_manager_id,
            interpreter_id,
            concierge_id,
        ]
        .into_iter()
        .flatten(),
    );

    publish_event(
        state,
        RealtimeEvent::new(event_type, "feedback", feedback_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "ceo_assistant"])
            .payload(payload),
    )
    .await;
}

pub fn portal_order_event_payload(event_type: &str, payload: &Value) -> Option<Value> {
    let fields: &[&str] = match event_type {
        "order.created" => &["order_number", "phase"],
        "order.status_changed" => &["from_status", "status", "phase"],
        "order.phase_changed" => &["from_phase", "phase"],
        "order.followup_flow_updated"
        | "order.payment_status_changed"
        | "order.external_invoice_overdue" => &[],
        _ => return None,
    };
    let mut view = serde_json::Map::new();
    if let Some(object) = payload.as_object() {
        for field in fields {
            if let Some(value) = object.get(*field) {
                view.insert((*field).to_string(), value.clone());
            }
        }
    }
    Some(Value::Object(view))
}

async fn external_invoice_is_patient_receivable(state: &AppState, payload: &Value) -> bool {
    let Some(external_invoice_id) = payload
        .get("external_invoice_id")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
    else {
        return false;
    };
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM external_invoice_receivable_balances
               WHERE external_invoice_id = $1
                 AND patient_receivable_gross + waived_receivable_gross > 0
           )"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_else(|error| {
        tracing::warn!(%error, %external_invoice_id, "check supplier invoice receivable");
        false
    })
}

pub async fn publish_order_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    order_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query("SELECT patient_id, created_by FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let created_by: Option<Uuid> = row.try_get("created_by").unwrap_or_default();
    let mut target_user_ids = load_active_patient_assignment_user_ids_for_roles(
        state,
        patient_id,
        &[
            "patient_manager",
            "teamlead_interpreter",
            "interpreter",
            "concierge",
        ],
    )
    .await
    .unwrap_or_default();
    target_user_ids.extend([actor_user_id, created_by].into_iter().flatten());

    let patient_logins =
        load_active_patient_assignment_user_ids_for_roles(state, patient_id, &["patient"])
            .await
            .unwrap_or_default();
    target_user_ids.retain(|user_id| !patient_logins.contains(user_id));
    let mut portal_payload = portal_order_event_payload(event_type, &payload);
    if portal_payload.is_some()
        && event_type == "order.external_invoice_overdue"
        && !external_invoice_is_patient_receivable(state, &payload).await
    {
        portal_payload = None;
    }
    if let Some(portal_payload) = portal_payload
        && !patient_logins.is_empty()
    {
        publish_event(
            state,
            RealtimeEvent::new(event_type, "order", order_id)
                .patient_id(patient_id)
                .actor(actor_user_id)
                .target_users(patient_logins)
                .payload(portal_payload),
        )
        .await;
    }

    publish_event(
        state,
        RealtimeEvent::new(event_type, "order", order_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "billing"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_contract_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    contract_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query("SELECT patient_id, created_by FROM framework_contracts WHERE id = $1")
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let created_by: Option<Uuid> = row.try_get("created_by").unwrap_or_default();
    let mut target_user_ids = load_active_patient_assignment_user_ids_for_roles(
        state,
        patient_id,
        &["patient_manager", "patient"],
    )
    .await
    .unwrap_or_default();
    target_user_ids.extend([actor_user_id, created_by].into_iter().flatten());

    publish_event(
        state,
        RealtimeEvent::new(event_type, "framework_contract", contract_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "ceo_assistant", "billing"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_deleted_contract_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    contract_id: Uuid,
    patient_id: Option<Uuid>,
    created_by: Option<Uuid>,
    payload: Value,
) {
    let mut target_user_ids = if let Some(patient_id) = patient_id {
        load_active_patient_assignment_user_ids_for_roles(
            state,
            patient_id,
            &["patient_manager", "patient"],
        )
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    target_user_ids.extend([actor_user_id, created_by].into_iter().flatten());

    let mut event = RealtimeEvent::new(
        "framework_contract.deleted",
        "framework_contract",
        contract_id,
    )
    .actor(actor_user_id)
    .target_users(target_user_ids)
    .roles(&["ceo", "ceo_assistant", "billing"])
    .payload(payload);
    if let Some(patient_id) = patient_id {
        event = event.patient_id(patient_id);
    }
    publish_event(state, event).await;
}

pub async fn publish_quote_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    quote_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        r#"SELECT q.order_id, q.created_by, o.patient_id
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.id = $1"#,
    )
    .bind(quote_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let created_by: Option<Uuid> = row.try_get("created_by").unwrap_or_default();
    let mut target_user_ids = load_active_patient_assignment_user_ids_for_roles(
        state,
        patient_id,
        &["patient_manager", "patient"],
    )
    .await
    .unwrap_or_default();
    target_user_ids.extend([actor_user_id, created_by].into_iter().flatten());

    publish_event(
        state,
        RealtimeEvent::new(event_type, "quote", quote_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo", "ceo_assistant", "billing"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_deleted_quote_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    quote_id: Uuid,
    patient_id: Option<Uuid>,
    created_by: Option<Uuid>,
    payload: Value,
) {
    let mut target_user_ids = if let Some(patient_id) = patient_id {
        load_active_patient_assignment_user_ids_for_roles(
            state,
            patient_id,
            &["patient_manager", "patient"],
        )
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    target_user_ids.extend([actor_user_id, created_by].into_iter().flatten());

    let mut event = RealtimeEvent::new("quote.deleted", "quote", quote_id)
        .actor(actor_user_id)
        .target_users(target_user_ids)
        .roles(&["ceo", "ceo_assistant", "billing"])
        .payload(payload);
    if let Some(patient_id) = patient_id {
        event = event.patient_id(patient_id);
    }
    publish_event(state, event).await;
}

pub async fn publish_case_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    case_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query("SELECT patient_id, manager_id FROM cases WHERE id = $1")
        .bind(case_id)
        .fetch_optional(&state.db)
        .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let manager_id: Option<Uuid> = row.try_get("manager_id").unwrap_or_default();
    let mut target_user_ids =
        load_active_patient_assignment_user_ids_for_roles(state, patient_id, &["patient_manager"])
            .await
            .unwrap_or_default();
    target_user_ids.extend([actor_user_id, manager_id].into_iter().flatten());

    publish_event(
        state,
        RealtimeEvent::new(event_type, "case", case_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_task_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    task_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        r#"SELECT assigned_to, assigned_by, patient_id, order_id, appointment_id
           FROM tasks
           WHERE id = $1"#,
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let assigned_to: Option<Uuid> = row.try_get("assigned_to").ok();
    let assigned_by: Option<Uuid> = row.try_get("assigned_by").ok();
    let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
    let mut target_user_ids = if let Some(patient_id) = patient_id {
        load_active_patient_assignment_user_ids(state, patient_id)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    target_user_ids.extend(
        [actor_user_id, assigned_to, assigned_by]
            .into_iter()
            .flatten(),
    );

    let mut event = RealtimeEvent::new(event_type, "task", task_id)
        .actor(actor_user_id)
        .target_users(target_user_ids)
        .roles(&["ceo"])
        .payload(payload);
    if let Some(patient_id) = patient_id {
        event = event.patient_id(patient_id);
    }

    publish_event(state, event).await;
    publish_portal_request_changed_for_task(state, actor_user_id, task_id).await;
}

pub async fn publish_concierge_operational_task_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    task_id: Uuid,
    assigned_to: Uuid,
    payload: Value,
) {
    let mut target_user_ids: Vec<Uuid> = [actor_user_id, Some(assigned_to)]
        .into_iter()
        .flatten()
        .collect();
    let mut patient_id: Option<Uuid> = None;
    if let Ok(Some(row)) = sqlx::query(
        r#"SELECT t.assigned_by, t.project_id,
                  COALESCE(t.patient_id, o.patient_id, a.patient_id) AS patient_id
           FROM tasks t
           LEFT JOIN orders o ON o.id = t.order_id
           LEFT JOIN appointments a ON a.id = t.appointment_id
           WHERE t.id = $1"#,
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await
    {
        if let Ok(assigned_by) = row.try_get::<Uuid, _>("assigned_by") {
            target_user_ids.push(assigned_by);
        }
        patient_id = row.try_get::<Option<Uuid>, _>("patient_id").ok().flatten();
        if let Ok(Some(project_id)) = row.try_get::<Option<Uuid>, _>("project_id")
            && let Ok(project_users) = sqlx::query_scalar::<_, Uuid>(
                r#"SELECT owner_id FROM crm_projects WHERE id = $1 AND archived_at IS NULL
                   UNION
                   SELECT user_id FROM crm_project_members WHERE project_id = $1"#,
            )
            .bind(project_id)
            .fetch_all(&state.db)
            .await
        {
            target_user_ids.extend(project_users);
        }
    }
    if let Some(prev_assignee) = payload
        .get("previous_assigned_to")
        .and_then(|value| value.as_str())
        .and_then(|value| Uuid::parse_str(value).ok())
    {
        target_user_ids.push(prev_assignee);
    }
    target_user_ids.sort_unstable();
    target_user_ids.dedup();
    let mut event = RealtimeEvent::new(event_type, "task", task_id)
        .actor(actor_user_id)
        .target_users(target_user_ids)
        .roles(&["ceo"])
        .payload(payload);
    if let Some(patient_id) = patient_id {
        event = event.patient_id(patient_id);
    }
    publish_event(state, event).await;
    publish_portal_request_changed_for_task(state, actor_user_id, task_id).await;
}

pub async fn publish_workflow_checklist_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    item_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        r#"SELECT patient_id, order_id, scope_type, scope_id, owner_user_id, created_by
           FROM workflow_checklist_items
           WHERE id = $1"#,
    )
    .bind(item_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let owner_user_id: Option<Uuid> = row.try_get("owner_user_id").unwrap_or_default();
    let created_by: Option<Uuid> = row.try_get("created_by").ok();
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend(
        [actor_user_id, owner_user_id, created_by]
            .into_iter()
            .flatten(),
    );

    publish_event(
        state,
        RealtimeEvent::new(event_type, "workflow_checklist_item", item_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_appointment_checklist_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    item_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        r#"SELECT ac.appointment_id, a.patient_id, a.owner_user_id, a.interpreter_id
           FROM appointment_checklists ac
           JOIN appointments a ON a.id = ac.appointment_id
           WHERE ac.id = $1"#,
    )
    .bind(item_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let patient_id: Uuid = match row.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return,
    };
    let owner_user_id: Option<Uuid> = row.try_get("owner_user_id").unwrap_or_default();
    let interpreter_id: Option<Uuid> = row.try_get("interpreter_id").unwrap_or_default();
    let mut target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    target_user_ids.extend(
        [actor_user_id, owner_user_id, interpreter_id]
            .into_iter()
            .flatten(),
    );

    publish_event(
        state,
        RealtimeEvent::new(event_type, "appointment_checklist", item_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_reminder_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    reminder_id: Uuid,
    payload: Value,
) {
    let row = sqlx::query(
        r#"SELECT r.appointment_id, r.user_id, a.patient_id, a.owner_user_id, a.interpreter_id
           FROM reminders r
           LEFT JOIN appointments a ON a.id = r.appointment_id
           WHERE r.id = $1"#,
    )
    .bind(reminder_id)
    .fetch_optional(&state.db)
    .await;

    let Some(row) = row.ok().flatten() else {
        return;
    };

    let reminder_user_id: Option<Uuid> = row.try_get("user_id").ok();
    let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
    let owner_user_id: Option<Uuid> = row.try_get("owner_user_id").unwrap_or_default();
    let interpreter_id: Option<Uuid> = row.try_get("interpreter_id").unwrap_or_default();
    let mut target_user_ids = if let Some(patient_id) = patient_id {
        load_active_patient_assignment_user_ids(state, patient_id)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    target_user_ids.extend(
        [
            actor_user_id,
            reminder_user_id,
            owner_user_id,
            interpreter_id,
        ]
        .into_iter()
        .flatten(),
    );

    let mut event = RealtimeEvent::new(event_type, "reminder", reminder_id)
        .actor(actor_user_id)
        .target_users(target_user_ids)
        .roles(&["ceo"])
        .payload(payload);
    if let Some(patient_id) = patient_id {
        event = event.patient_id(patient_id);
    }

    publish_event(state, event).await;
}

pub async fn publish_provider_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    provider_id: Uuid,
    payload: Value,
) {
    publish_event(
        state,
        RealtimeEvent::new(event_type, "provider", provider_id)
            .actor(actor_user_id)
            .target_users(actor_user_id.into_iter().collect())
            .roles(&["ceo", "patient_manager", "concierge", "billing", "sales"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_lead_document_signed(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    document_id: Uuid,
) {
    let lead_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT lead_id FROM documents WHERE id = $1")
            .bind(document_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .flatten();
    if let Some(lead_id) = lead_id {
        publish_lead_event(
            state,
            actor_user_id,
            "lead.updated",
            lead_id,
            serde_json::json!({ "document_id": document_id, "change": "document_signed" }),
        )
        .await;
    }
}

pub async fn publish_lead_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    lead_id: Uuid,
    payload: Value,
) {
    let created_by =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT created_by FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .flatten();
    let mut targets: Vec<Uuid> = [actor_user_id, created_by].into_iter().flatten().collect();
    if event_type == "lead.portal_updated" {
        let portal_users = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT portal_user_id FROM leads WHERE id = $1 AND portal_user_id IS NOT NULL
               UNION
               SELECT user_id FROM lead_portal_access
               WHERE lead_id = $1 AND kind = 'guardian' AND revoked_at IS NULL"#,
        )
        .bind(lead_id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        targets.extend(portal_users);
    }

    publish_event(
        state,
        RealtimeEvent::new(event_type, "lead", lead_id)
            .actor(actor_user_id)
            .target_users(targets)
            .roles(&["ceo", "ceo_assistant", "patient_manager", "sales"])
            .payload(payload),
    )
    .await;
}

pub fn spawn_realtime_events_purger(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(3600));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;
        loop {
            interval.tick().await;
            let mut total_deleted = 0u64;
            for _ in 0..20 {
                match sqlx::query(
                    r#"DELETE FROM realtime_events
                       WHERE seq IN (
                           SELECT seq FROM realtime_events
                           WHERE occurred_at < now() - interval '48 hours'
                           ORDER BY seq ASC
                           LIMIT 5000
                       )"#,
                )
                .execute(&state.db)
                .await
                {
                    Ok(res) => {
                        let n = res.rows_affected();
                        total_deleted += n;
                        if n < 5000 {
                            break;
                        }
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "purge expired realtime_events");
                        break;
                    }
                }
            }
            if total_deleted > 0 {
                tracing::info!(deleted = total_deleted, "purged expired realtime_events");
            }
        }
    });
}

pub const LEAD_PORTAL_ACCESS_ENDED: &str = "lead.portal_access_ended";

pub async fn publish_lead_portal_access_ended(
    state: &AppState,
    lead_id: Uuid,
    portal_user_ids: Vec<Uuid>,
    reason: &str,
) {
    if portal_user_ids.is_empty() {
        return;
    }
    publish_event(
        state,
        RealtimeEvent::new(LEAD_PORTAL_ACCESS_ENDED, "lead", lead_id)
            .target_users(portal_user_ids)
            .payload(json!({ "reason": reason })),
    )
    .await;
}

pub async fn publish_message_peer_event(
    state: &AppState,
    target_user_id: Uuid,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    peer_id: Uuid,
    payload: Value,
) {
    publish_event(
        state,
        RealtimeEvent::new(event_type, "message_peer", peer_id)
            .actor(actor_user_id)
            .target_users(vec![target_user_id])
            .payload(payload),
    )
    .await;
}

pub async fn publish_admin_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    entity_type: &str,
    entity_id: Uuid,
    payload: Value,
) {
    publish_event(
        state,
        RealtimeEvent::new(event_type, entity_type, entity_id)
            .actor(actor_user_id)
            .target_users(actor_user_id.into_iter().collect())
            .roles(&["ceo", "it_admin"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_user_profile_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    user_id: Uuid,
    payload: Value,
) {
    publish_event(
        state,
        RealtimeEvent::new("user.updated", "user", user_id)
            .actor(actor_user_id)
            .target_users(actor_user_id.into_iter().chain([user_id]).collect())
            .roles(&["ceo", "it_admin"])
            .payload(payload),
    )
    .await;
}

pub async fn publish_announcement_event(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    event_type: &str,
    announcement_id: Uuid,
    audience: &str,
    payload: Value,
) {
    let roles: &[&str] = match audience {
        "staff" => &[
            "ceo",
            "ceo_assistant",
            "patient_manager",
            "teamlead_interpreter",
            "interpreter",
            "concierge",
            "billing",
            "sales",
            "it_admin",
        ],
        "patients" => &["ceo", "it_admin", "patient"],
        _ => &[
            "ceo",
            "ceo_assistant",
            "patient_manager",
            "teamlead_interpreter",
            "interpreter",
            "concierge",
            "billing",
            "sales",
            "it_admin",
            "patient",
        ],
    };
    publish_event(
        state,
        RealtimeEvent::new(event_type, "announcement", announcement_id)
            .actor(actor_user_id)
            .target_users(actor_user_id.into_iter().collect())
            .roles(roles)
            .payload(payload),
    )
    .await;
}

pub async fn publish_announcement_user_event(
    state: &AppState,
    user_id: Uuid,
    event_type: &str,
    announcement_id: Uuid,
    payload: Value,
) {
    publish_event(
        state,
        RealtimeEvent::new(event_type, "announcement", announcement_id)
            .actor(Some(user_id))
            .target_users(vec![user_id])
            .payload(payload),
    )
    .await;
}

pub async fn publish_notification_event(
    state: &AppState,
    user_id: Uuid,
    event_type: &str,
    notification_id: Option<Uuid>,
    payload: Value,
) {
    publish_event(
        state,
        RealtimeEvent::new(
            event_type,
            "notification",
            notification_id.unwrap_or(user_id),
        )
        .actor(None)
        .target_users(vec![user_id])
        .payload(payload),
    )
    .await;
}

async fn persist_realtime_event(
    state: &AppState,
    event: &RealtimeEvent,
) -> Result<(i64, chrono::DateTime<Utc>), sqlx::Error> {
    let row = sqlx::query(
        r#"INSERT INTO realtime_events (
                id, event_type, entity_type, entity_id, patient_id, actor_user_id,
                target_user_ids, role_names, payload
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING seq, occurred_at"#,
    )
    .bind(event.id)
    .bind(&event.event_type)
    .bind(&event.entity_type)
    .bind(event.entity_id)
    .bind(event.patient_id)
    .bind(event.actor_user_id)
    .bind(&event.target_user_ids)
    .bind(&event.role_names)
    .bind(&event.payload)
    .fetch_one(&state.db)
    .await?;

    Ok((
        row.try_get::<i64, _>("seq")?,
        row.try_get::<chrono::DateTime<Utc>, _>("occurred_at")?,
    ))
}

fn row_to_realtime_event(row: &sqlx::postgres::PgRow) -> Result<RealtimeEvent, sqlx::Error> {
    let occurred_at = row
        .try_get::<chrono::DateTime<Utc>, _>("occurred_at")?
        .to_rfc3339();

    Ok(RealtimeEvent {
        seq: Some(row.try_get("seq")?),
        id: row.try_get("id")?,
        event_type: row.try_get("event_type")?,
        entity_type: row.try_get("entity_type")?,
        entity_id: row.try_get("entity_id")?,
        patient_id: row.try_get("patient_id")?,
        actor_user_id: row.try_get("actor_user_id")?,
        target_user_ids: row.try_get("target_user_ids")?,
        role_names: row.try_get("role_names")?,
        payload: row.try_get("payload")?,
        occurred_at,
    })
}

async fn load_active_patient_assignment_user_ids(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT user_id
           FROM patient_assignments
           WHERE patient_id = $1
             AND revoked_at IS NULL"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| row.try_get::<Uuid, _>("user_id").ok())
        .collect())
}

async fn load_active_patient_assignment_user_ids_for_roles(
    state: &AppState,
    patient_id: Uuid,
    role_names: &[&str],
) -> Result<Vec<Uuid>, sqlx::Error> {
    if role_names.is_empty() {
        return Ok(Vec::new());
    }

    let role_names: Vec<String> = role_names.iter().map(|role| (*role).to_string()).collect();
    let rows = sqlx::query(
        r#"SELECT pa.user_id
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = ANY($2)"#,
    )
    .bind(patient_id)
    .bind(&role_names)
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| row.try_get::<Uuid, _>("user_id").ok())
        .collect())
}

fn dedupe_uuids(values: Vec<Uuid>) -> Vec<Uuid> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(values.len());
    for value in values {
        if seen.insert(value) {
            out.push(value);
        }
    }
    out
}

pub async fn publish_patient_portal_request_changed(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    patient_id: Uuid,
) {
    let target_user_ids = load_active_patient_assignment_user_ids(state, patient_id)
        .await
        .unwrap_or_default();
    publish_event(
        state,
        RealtimeEvent::new("portal_request.changed", "patient", patient_id)
            .patient_id(patient_id)
            .actor(actor_user_id)
            .target_users(target_user_ids)
            .roles(&["ceo"])
            .payload(json!({ "subject": "patient" })),
    )
    .await;
}

pub async fn publish_lead_portal_request_changed(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    lead_id: Uuid,
) {
    publish_event(
        state,
        RealtimeEvent::new("portal_request.changed", "lead", lead_id)
            .actor(actor_user_id)
            .roles(&["ceo", "patient_manager"])
            .payload(json!({ "subject": "lead" })),
    )
    .await;
}

async fn publish_portal_request_changed_for_task(
    state: &AppState,
    actor_user_id: Option<Uuid>,
    task_id: Uuid,
) {
    let Ok(Some(row)) = sqlx::query(
        r#"SELECT
              (SELECT cs.patient_id FROM tasks t
                 JOIN concierge_services cs ON cs.id = t.concierge_service_id
                WHERE t.id = $1 AND cs.request_source = 'patient_portal') AS patient_id,
              (SELECT r.lead_id FROM lead_portal_plan_requests r
                WHERE r.task_id = $1 LIMIT 1) AS lead_id"#,
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await
    else {
        return;
    };
    if let Ok(Some(patient_id)) = row.try_get::<Option<Uuid>, _>("patient_id") {
        publish_patient_portal_request_changed(state, actor_user_id, patient_id).await;
    }
    if let Ok(Some(lead_id)) = row.try_get::<Option<Uuid>, _>("lead_id") {
        publish_lead_portal_request_changed(state, actor_user_id, lead_id).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portal_view_of_an_order_event_keeps_only_the_portal_fields() {
        let payload = json!({
            "from_status": "active",
            "status": "cancelled",
            "phase": "execution",
            "note": "Zahlung erst nach Rueckruf",
            "accrued_gross": "1200.00",
            "balance_gross": "300.00",
        });
        assert_eq!(
            portal_order_event_payload("order.status_changed", &payload),
            Some(json!({ "from_status": "active", "status": "cancelled", "phase": "execution" }))
        );
        assert_eq!(
            portal_order_event_payload(
                "order.external_invoice_overdue",
                &json!({ "external_invoice_number": "LR-1", "due_date": "2026-12-01" }),
            ),
            Some(json!({}))
        );
    }

    #[test]
    fn staff_only_order_events_have_no_portal_view() {
        for event_type in [
            "order.external_invoice_created",
            "order.external_invoice_updated",
            "order.external_invoice_allocation_created",
            "order.external_invoice_allocation_reversed",
            "order.leistung_added",
            "order.leistung_planned_cost_updated",
            "order.termination_settlement_settled",
            "order.contract_detached",
            "order.debt_management_updated",
            "order.updated",
        ] {
            assert_eq!(
                portal_order_event_payload(event_type, &json!({ "amount_gross": "100.00" })),
                None,
                "{event_type}"
            );
        }
    }
}
