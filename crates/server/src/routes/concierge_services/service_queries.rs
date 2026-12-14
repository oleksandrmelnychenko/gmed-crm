use super::*;

pub(super) const SERVICE_ROW_SELECT: &str = r#"SELECT cs.id, cs.patient_id, cs.appointment_id, cs.provider_id, cs.provider_service_id, cs.assigned_concierge_id,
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

pub(super) async fn load_service_row(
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

pub(super) async fn load_task_service_row(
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

pub(super) async fn ensure_and_notify_service_task(
    state: &AppState,
    service_id: Uuid,
    actor_id: Uuid,
) {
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

pub(super) async fn ensure_task_for_service_inner(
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

pub(super) fn task_service_context(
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

#[allow(clippy::result_large_err)]
pub(super) fn require_service_task_write(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if auth.can(Capability::ServicesEdit) {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "Only the roles that run services can change a service task",
        ))
    }
}

pub(super) async fn can_access_task_service(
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
        Some(patient_id) => Ok(
            !crate::routes::appointments::patient_denied_by_explicit_rule(
                state, auth, patient_id, change,
            )
            .await?,
        ),
        None => Ok(true),
    }
}

pub(super) async fn load_task_non_medical_partner_id(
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

pub(super) fn is_key_task_row(row: &sqlx::postgres::PgRow) -> bool {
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

pub(super) fn build_task_service_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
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

pub(super) async fn load_non_medical_appointment_context(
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

pub(super) async fn load_first_assigned_concierge_id(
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

pub(super) async fn ensure_operational_service_access(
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

pub(super) async fn load_service_non_medical_partner_id(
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

pub(super) async fn load_active_operational_user_name(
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

pub(super) async fn load_active_task_staff_name(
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

pub(super) async fn load_active_concierge_role(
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

pub(super) async fn ensure_provider_accepts_new_work(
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

pub(super) async fn validate_non_medical_provider(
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

pub(super) async fn load_provider_service_pricing(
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

pub(super) async fn validate_non_medical_taxonomy_node(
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

pub(super) async fn load_taxonomy_names(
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

pub(super) async fn load_taxonomy_code(
    state: &AppState,
    taxonomy_node_id: Option<Uuid>,
) -> Option<String> {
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

pub(super) async fn load_primary_provider_taxonomy_node_id(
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
