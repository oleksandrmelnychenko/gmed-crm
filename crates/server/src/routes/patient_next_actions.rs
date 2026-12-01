use axum::{
    Json, Router,
    extract::{Extension, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::routes::me::resolve_self_patient_id;
use crate::routes::service_packages::COUNTED_QUANTITY_SQL;
use crate::state::AppState;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new().route("/me/next-actions", get(list_my_next_actions))
}

async fn list_my_next_actions(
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

    let mut items = Vec::new();

    match load_recommendation_actions(&state, patient_id).await {
        Ok(mut rows) => items.append(&mut rows),
        Err(resp) => return resp,
    }
    match load_appointment_actions(&state, patient_id).await {
        Ok(mut rows) => items.append(&mut rows),
        Err(resp) => return resp,
    }
    match load_document_actions(&state, patient_id, auth.user_id).await {
        Ok(mut rows) => items.append(&mut rows),
        Err(resp) => return resp,
    }
    match load_invoice_actions(&state, patient_id, auth.user_id).await {
        Ok(mut rows) => items.append(&mut rows),
        Err(resp) => return resp,
    }
    match load_package_actions(&state, patient_id).await {
        Ok(mut rows) => items.append(&mut rows),
        Err(resp) => return resp,
    }

    // A closed cabinet (owner decision 2026-11-30) asks only about kept
    // items; a tariff's question follows its order (filtered above).
    let gate = match crate::routes::patient_portal_closure::gate_for(&state, patient_id).await {
        Ok(gate) => gate,
        Err(resp) => return resp,
    };
    if gate.is_closed() {
        items.retain(|item| {
            let entity_type = item
                .get("entity_type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let entity_id = item
                .get("entity_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match entity_type {
                "recommendation" | "appointment" | "document" | "invoice" => {
                    gate.allows(entity_type, entity_id)
                }
                "service_package" => true,
                _ => false,
            }
        });
    }

    Json(json!({
        "items": items,
        "total": items.len(),
    }))
    .into_response()
}

async fn load_recommendation_actions(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, title, description, recommendation_type, due_at, priority, status,
                  patient_decision
           FROM patient_recommendations
           WHERE patient_id = $1
             AND portal_visible = true
             AND portal_item_visible(patient_id, 'recommendation', id::text)
             AND status = 'active'
             -- A decided one is not a next action (QA 2026-11-01, Z2).
             AND patient_decision IS NULL
           ORDER BY due_at NULLS LAST, created_at DESC
           LIMIT 10"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load recommendation next actions");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load next actions",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            json!({
                "id": format!("recommendation:{id}"),
                "kind": "recommendation",
                "entity_type": "recommendation",
                "entity_id": id,
                "title": row.try_get::<String, _>("title").unwrap_or_default(),
                "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "priority": row.try_get::<String, _>("priority").unwrap_or_else(|_| "normal".to_string()),
                "due_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "action_label": "Review recommendation",
                "action_url": "/recommendations",
                "metadata": {
                    "recommendation_type": row.try_get::<String, _>("recommendation_type").unwrap_or_default(),
                    "patient_decision": row.try_get::<Option<String>, _>("patient_decision").unwrap_or_default(),
                },
            })
        })
        .collect())
}

async fn load_appointment_actions(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, title, date, end_date, time_start, time_end, status, location, category
           FROM appointments
           WHERE patient_id = $1
             AND appointment_type <> 'internal'
             -- Only the plan released to the patient (owner decision 2026-11-02).
             AND portal_released_at IS NOT NULL
             AND portal_item_visible(patient_id, 'appointment', id::text)
             AND status IN ('planned', 'confirmed', 'in_progress')
             -- A visit of today is ahead until its end (else its start) has
             -- passed; a running one and one without a time stay for the day
             -- (global QA 2026-11-10; sessions run in German time).
             -- A visit over several days counts by its last day.
             AND (
                 COALESCE(end_date, date) > current_date
                 OR (
                     COALESCE(end_date, date) = current_date
                     AND (
                         status = 'in_progress'
                         OR COALESCE(time_end, time_start) IS NULL
                         OR COALESCE(time_end, time_start) > localtime
                     )
                 )
             )
           ORDER BY date ASC, time_start ASC NULLS LAST
           LIMIT 5"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load appointment next actions");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load next actions",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            let date = row.try_get::<chrono::NaiveDate, _>("date").ok();
            let time_start = row
                .try_get::<Option<chrono::NaiveTime>, _>("time_start")
                .unwrap_or_default();
            json!({
                "id": format!("appointment:{id}"),
                "kind": "upcoming_appointment",
                "entity_type": "appointment",
                "entity_id": id,
                "title": row.try_get::<String, _>("title").unwrap_or_default(),
                "description": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "priority": "normal",
                "due_at": date.map(|date| appointment_due_at(date, time_start)),
                "action_label": "Open appointments",
                "action_url": "/appointments",
                "metadata": {
                    "date": date.map(|value| value.to_string()).unwrap_or_default(),
                    "time_start": time_start.map(|value| value.format("%H:%M").to_string()),
                    "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
                    "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
                    "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
                },
            })
        })
        .collect())
}

/// When an upcoming appointment is due. Its date and start time are Berlin
/// wall-clock values, so the due time is sent as that instant in RFC 3339
/// like every other timed `due_at`; a naive "YYYY-MM-DDTHH:MM" would be read
/// as the browser's local time and shift the visit outside Germany. An
/// appointment without a start time is due on its calendar date.
fn appointment_due_at(date: chrono::NaiveDate, time_start: Option<chrono::NaiveTime>) -> String {
    match time_start {
        Some(time) => crate::app_time::from_local(date.and_time(time)).to_rfc3339(),
        None => date.to_string(),
    }
}

async fn load_document_actions(
    state: &AppState,
    patient_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<Value>, axum::response::Response> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.id, d.auto_name, d.category, d.art, ds.shared_at
           FROM documents d
           JOIN document_shares ds
             ON ds.document_id = d.id
            AND ds.shared_with_user_id = $2
            AND ds.revoked_at IS NULL
           WHERE d.patient_id = $1
             AND d.visibility = 'patient_visible'
             AND {}
             AND portal_item_visible(d.patient_id, 'document', d.id::text)
             AND ds.requires_confirmation = true
             AND ds.confirmed = false
           ORDER BY ds.shared_at ASC
           LIMIT 10"#,
        crate::routes::me::PORTAL_CURRENT_DOCUMENT_SQL
    )))
    .bind(patient_id)
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load document next actions");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load next actions",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            json!({
                "id": format!("document_confirmation:{id}"),
                "kind": "document_confirmation",
                "entity_type": "document",
                "entity_id": id,
                "title": row.try_get::<String, _>("auto_name").unwrap_or_default(),
                "description": "Please confirm receipt of this document.",
                "status": "pending",
                "priority": "normal",
                "due_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("shared_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "action_label": "Open documents",
                "action_url": "/documents",
                "metadata": {
                    "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
                    "art": row.try_get::<String, _>("art").unwrap_or_default(),
                },
            })
        })
        .collect())
}

/// Open invoices the signed-in login is asked to pay. A third party's
/// (Kostenübernehmer) invoice and, for a parent's login, the other parent's
/// are not the viewer's to pay (owner decisions 2026-11-12 #7, 2026-11-13).
async fn load_invoice_actions(
    state: &AppState,
    patient_id: Uuid,
    viewer: Uuid,
) -> Result<Vec<Value>, axum::response::Response> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT i.id, i.invoice_number, i.status, i.due_date, i.currency, i.total_gross,
                  i.credited_amount, i.paid_amount, i.prepayment_applied_amount,
                  i.portal_visible, i.hide_amounts_from_patient, i.pdf_visible_to_patient
           FROM invoices i
           LEFT JOIN orders o ON o.id = i.order_id
           WHERE i.patient_id = $1
             AND i.portal_visible = true
             AND portal_item_visible(i.patient_id, 'invoice', i.id::text)
             AND i.hide_amounts_from_patient = false
             AND i.status IN ('sent', 'partially_paid', 'overdue')
             AND (i.total_gross - i.credited_amount - i.paid_amount - i.prepayment_applied_amount) > 0
             AND NOT (COALESCE((i.recipient_snapshot ->> 'is_payer')::boolean, false)
                      AND (CASE WHEN i.payer_patient_id IS NOT NULL
                                     OR i.payer_patient_relation_id IS NOT NULL
                                     OR NULLIF(btrim(i.payer_contact_name), '') IS NOT NULL
                                THEN i.payer_role ELSE o.payer_role END)
                          IS NOT DISTINCT FROM 'cost_bearer')
             AND NOT {other_representative}
           ORDER BY i.due_date ASC NULLS LAST, i.issued_at DESC"#,
        other_representative =
            crate::routes::invoices::payer::other_representative_payer_sql("i", "$2"),
    )))
    .bind(patient_id)
    .bind(viewer)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load invoice next actions");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load next actions",
        )
    })?;

    let invoice_ids = rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect::<Vec<_>>();
    let amounts_to_pay = if invoice_ids.is_empty() {
        std::collections::BTreeMap::new()
    } else {
        crate::routes::invoices::advance_application::invoice_amounts_to_pay(
            &state.db,
            &invoice_ids,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "net invoice next actions against advances");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load next actions",
            )
        })?
    };

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
            let total = row
                .try_get::<Decimal, _>("total_gross")
                .unwrap_or(Decimal::ZERO);
            let paid = row
                .try_get::<Decimal, _>("paid_amount")
                .unwrap_or(Decimal::ZERO);
            let credited = row
                .try_get::<Decimal, _>("credited_amount")
                .unwrap_or(Decimal::ZERO);
            let prepayment = row
                .try_get::<Decimal, _>("prepayment_applied_amount")
                .unwrap_or(Decimal::ZERO);
            let raw_balance = (total - credited - paid - prepayment).max(Decimal::ZERO);
            let balance = amounts_to_pay
                .get(&id)
                .copied()
                .unwrap_or(raw_balance)
                .max(Decimal::ZERO);
            if balance <= Decimal::ZERO {
                return None;
            }
            let currency = row
                .try_get::<String, _>("currency")
                .ok()
                .map(|value| value.trim().to_uppercase())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "EUR".to_string());
            let due_date = row
                .try_get::<Option<chrono::NaiveDate>, _>("due_date")
                .unwrap_or_default()
                .map(|value| value.to_string());
            let pdf_visible = row
                .try_get::<bool, _>("portal_visible")
                .unwrap_or(false)
                && !row
                    .try_get::<bool, _>("hide_amounts_from_patient")
                    .unwrap_or(true)
                && row
                    .try_get::<bool, _>("pdf_visible_to_patient")
                    .unwrap_or(false);
            Some(json!({
                "id": format!("invoice:{id}"),
                "kind": "invoice_payment",
                "entity_type": "invoice",
                "entity_id": id,
                "title": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "description": "Outstanding invoice balance.",
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "priority": if row.try_get::<String, _>("status").unwrap_or_default() == "overdue" { "high" } else { "normal" },
                "due_at": due_date,
                "action_label": "Open invoices",
                "action_url": "/invoices",
                "amount": balance.round_cents().normalize().to_string(),
                "currency": currency,
                "metadata": {
                    "pdf_action_visible": pdf_visible,
                },
            }))
        })
        .take(10)
        .collect())
}

async fn load_package_actions(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<Value>, axum::response::Response> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT psp.id AS patient_service_package_id,
                  psp.package_id,
                  sp.name AS package_name,
                  spi.id AS package_item_id,
                  spi.description,
                  spi.included_quantity,
                  COALESCE(spi.requires_patient_approval, false) AS requires_patient_approval,
                  COALESCE(SUM({COUNTED_QUANTITY_SQL}), 0) AS used_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (
                      WHERE spc.approval_status = 'pending'
                  ), 0) AS overage_quantity,
                  COALESCE(bool_or(spc.approval_status = 'pending'), false) AS pending_approval
           FROM patient_service_packages psp
           JOIN service_packages sp ON sp.id = psp.package_id
           LEFT JOIN service_package_items spi ON spi.package_id = sp.id
           LEFT JOIN service_package_consumptions spc
                  ON spc.patient_service_package_id = psp.id
                 AND (spc.package_item_id = spi.id OR (spc.package_item_id IS NULL AND spi.id IS NULL))
           WHERE psp.patient_id = $1
             AND psp.status = 'active'
             -- A package hidden from the portal asks the patient for nothing
             -- (QA 2026-10-31): `/me/subscriptions` does not list it either.
             AND psp.portal_visible = true
             AND portal_item_visible(psp.patient_id, 'order', psp.order_id::text)
           GROUP BY psp.id, psp.package_id, sp.name, spi.id, spi.description,
                    spi.included_quantity, spi.requires_patient_approval
           HAVING COALESCE(bool_or(spc.approval_status = 'pending'), false)
              OR (
                   COALESCE(spi.requires_patient_approval, false) = true
                   AND COALESCE(SUM(spc.overage_quantity) FILTER (
                       WHERE spc.approval_status = 'pending'
                   ), 0) > 0
                 )
           ORDER BY psp.assigned_at DESC
           LIMIT 10"#,
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load package next actions");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load next actions")
    })?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let package_id = row
                .try_get::<Uuid, _>("package_id")
                .unwrap_or_else(|_| Uuid::nil());
            let patient_service_package_id = row
                .try_get::<Uuid, _>("patient_service_package_id")
                .unwrap_or_else(|_| Uuid::nil());
            let package_item_id = row
                .try_get::<Option<Uuid>, _>("package_item_id")
                .unwrap_or_default()
                .map(|value| value.to_string())
                .unwrap_or_else(|| "none".to_string());
            let included = row
                .try_get::<Decimal, _>("included_quantity")
                .unwrap_or(Decimal::ZERO);
            let used = row
                .try_get::<Decimal, _>("used_quantity")
                .unwrap_or(Decimal::ZERO);
            let remaining = (included - used).max(Decimal::ZERO);
            let overage = row
                .try_get::<Decimal, _>("overage_quantity")
                .unwrap_or(Decimal::ZERO);
            json!({
                "id": format!("package_approval:{patient_service_package_id}:{package_id}:{package_item_id}"),
                "kind": "package_approval",
                "entity_type": "service_package",
                "entity_id": package_id,
                "title": row.try_get::<String, _>("package_name").unwrap_or_default(),
                "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                "status": "pending",
                "priority": "normal",
                "due_at": null,
                "action_label": "Contact care team",
                "action_url": "/chat",
                "metadata": {
                    "patient_service_package_id": patient_service_package_id,
                    "package_id": package_id,
                    "package_item_id": row.try_get::<Option<Uuid>, _>("package_item_id").unwrap_or_default(),
                    "package_name": row.try_get::<String, _>("package_name").unwrap_or_default(),
                    "included_quantity": included.round_commercial(2).normalize().to_string(),
                    "used_quantity": used.round_commercial(2).normalize().to_string(),
                    "remaining_quantity": remaining.round_commercial(2).normalize().to_string(),
                    "overage_quantity": overage.round_commercial(2).normalize().to_string(),
                    "requires_patient_approval": row.try_get::<bool, _>("requires_patient_approval").unwrap_or(false),
                    "pending_approval": row.try_get::<bool, _>("pending_approval").unwrap_or(false),
                },
            })
        })
        .collect())
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error").to_lowercase(),
            "message": message,
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, NaiveTime};

    use super::appointment_due_at;

    #[test]
    fn appointment_due_at_is_the_berlin_visit_time_as_an_instant() {
        let nine = NaiveTime::from_hms_opt(9, 0, 0);
        // 09:00 CEST is 07:00 UTC, so a browser in Kyiv or New York still
        // shows 09:00 German time.
        let summer = NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
        assert_eq!(
            appointment_due_at(summer, nine),
            "2026-09-28T07:00:00+00:00"
        );
        // 09:00 CET is 08:00 UTC.
        let winter = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert_eq!(
            appointment_due_at(winter, nine),
            "2026-12-01T08:00:00+00:00"
        );
        // Without a start time the visit is due on its calendar date.
        assert_eq!(appointment_due_at(summer, None), "2026-09-28");
    }
}
