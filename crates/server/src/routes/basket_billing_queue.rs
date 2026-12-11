//! Billing work list of order baskets with services not yet invoiced (owner
//! 2026-12-03).
//!
//! The basket of an order («Корзина», 2026-12-01) collects what was actually
//! delivered: basket items, approved interpreter-report lines, completed
//! visits and GMED's paid outlays (Kostenübernahme). `GET
//! /basket-billing-queue` lists, one row per order, the basket items the
//! patient is billed for that no active invoice bills yet, with their count,
//! the service and outlay sums and the first and last day, so Billing sees
//! which orders wait for an invoice without opening every order. Concierge
//! services keep their own queue (`/concierge-billing-queue`). Read only:
//! Billing, CEO and CEO assistant see every patient, a patient manager only
//! the patients assigned to them. Cancelled orders are settled on
//! termination and stay out.

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use super::orders::basket::{
    LINE_BILLED_QUANTITY_SQL, LINE_BILLED_SQL, line_amounts, open_quantity,
};
use crate::{auth::middleware::AuthUser, money, money::CommercialRounding, state::AppState};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

/// Most orders one answer carries; `truncated` says when there are more.
const QUEUE_LIMIT: usize = 500;

pub fn router() -> Router<AppState> {
    Router::new().route("/basket-billing-queue", get(list_open_baskets))
}

#[derive(Deserialize)]
struct BasketBillingQueueQuery {
    patient_id: Option<Uuid>,
}

fn err(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

/// Which rows a role reads: `Some(false)` every patient, `Some(true)` only
/// patients assigned to the caller, `None` no access.
fn assigned_patients_only(role: Role) -> Option<bool> {
    match role {
        Role::Ceo | Role::CeoAssistant | Role::Billing => Some(false),
        Role::PatientManager => Some(true),
        _ => None,
    }
}

#[derive(Default)]
struct OpenBasket {
    order_id: Uuid,
    order_number: String,
    order_status: String,
    patient_id: Uuid,
    patient_pid: Option<String>,
    patient_name: String,
    currency: String,
    items: usize,
    outlay_items: usize,
    services_gross: Decimal,
    outlays_gross: Decimal,
    first_day: Option<NaiveDate>,
    last_day: Option<NaiveDate>,
}

async fn list_open_baskets(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<BasketBillingQueueQuery>,
) -> Response {
    let Some(assigned_only) = assigned_patients_only(auth.role) else {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    };
    if let Err(response) = auth.require_capability(Capability::InvoicesView) {
        return response;
    }

    // The same open items the order's «Корзина» offers for an invoice:
    // delivered or approved, not waived, billed to the patient and on no
    // active invoice (draft included), or the rest of an estimate line an
    // interim billed in part.
    // Explicit patient deny rules apply before grouping and the limit
    // (security review F-148).
    let not_denied = match crate::routes::patients::patient_not_denied_sql(
        &state,
        &auth,
        "linked_order.patient_id",
    )
    .await
    {
        Ok(sql) => sql,
        Err(response) => return response,
    };
    let sql = format!(
        r#"SELECT line.order_id, linked_order.order_number, linked_order.status AS order_status,
                  linked_order.patient_id, patient.patient_id AS patient_pid,
                  trim(concat_ws(' ', patient.first_name, patient.last_name)) AS patient_name,
                  UPPER(line.currency) AS currency,
                  line.quantity, line.unit_price_snapshot AS unit_price,
                  line.vat_rate_snapshot AS vat_rate, line.discount_percent,
                  line.is_cost_passthrough,
                  {billed} AS on_invoice, {billed_quantity} AS billed_quantity,
                  COALESCE(line.service_date, (line.delivered_at AT TIME ZONE 'Europe/Berlin')::date) AS first_day,
                  COALESCE(line.service_date_to, line.service_date,
                           (line.delivered_at AT TIME ZONE 'Europe/Berlin')::date) AS last_day
           FROM order_leistungen line
           JOIN orders linked_order ON linked_order.id = line.order_id
           JOIN patients patient ON patient.id = linked_order.patient_id
           WHERE line.status IN ('delivered', 'approved')
             AND line.billing_waived_at IS NULL
             AND COALESCE(line.patient_billable, true)
             AND linked_order.status <> 'cancelled'
             AND (NOT {billed}
                  OR ({billed_quantity} > 0 AND {billed_quantity} < line.quantity))
             AND ($1::uuid IS NULL OR linked_order.patient_id = $1::uuid)
             AND (NOT $2 OR EXISTS (
                 SELECT 1
                 FROM patient_assignments assignment
                 WHERE assignment.patient_id = linked_order.patient_id
                   AND assignment.user_id = $3
                   AND assignment.revoked_at IS NULL
             ))
             AND {not_denied}
           ORDER BY line.order_id"#,
        billed = LINE_BILLED_SQL,
        billed_quantity = LINE_BILLED_QUANTITY_SQL,
    );
    let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(query.patient_id)
        .bind(assigned_only)
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "load basket billing queue");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load basket billing queue",
            );
        }
    };

    let mut baskets: HashMap<Uuid, OpenBasket> = HashMap::new();
    for row in rows {
        let order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
        let basket = baskets.entry(order_id).or_insert_with(|| OpenBasket {
            order_id,
            order_number: row.try_get("order_number").unwrap_or_default(),
            order_status: row.try_get("order_status").unwrap_or_default(),
            patient_id: row.try_get("patient_id").unwrap_or_default(),
            patient_pid: row.try_get("patient_pid").unwrap_or_default(),
            patient_name: row.try_get("patient_name").unwrap_or_default(),
            currency: row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            ..OpenBasket::default()
        });
        let pass_through = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false);
        let amounts = line_amounts(
            open_quantity(
                row.try_get::<Decimal, _>("quantity").unwrap_or_default(),
                row.try_get::<bool, _>("on_invoice").unwrap_or(false),
                row.try_get::<Decimal, _>("billed_quantity")
                    .unwrap_or_default(),
            ),
            row.try_get::<Decimal, _>("unit_price").unwrap_or_default(),
            row.try_get::<Decimal, _>("vat_rate").unwrap_or_default(),
            row.try_get::<Decimal, _>("discount_percent")
                .unwrap_or_default(),
            pass_through,
        );
        basket.items += 1;
        if pass_through {
            basket.outlay_items += 1;
            basket.outlays_gross += amounts.gross;
        } else {
            basket.services_gross += amounts.gross;
        }
        if let Some(day) = row
            .try_get::<Option<NaiveDate>, _>("first_day")
            .unwrap_or_default()
        {
            basket.first_day = Some(basket.first_day.map_or(day, |current| current.min(day)));
        }
        if let Some(day) = row
            .try_get::<Option<NaiveDate>, _>("last_day")
            .unwrap_or_default()
        {
            basket.last_day = Some(basket.last_day.map_or(day, |current| current.max(day)));
        }
    }

    // Longest waiting first: the oldest open day leads.
    let mut baskets = baskets.into_values().collect::<Vec<_>>();
    baskets.sort_by(|left, right| {
        left.first_day
            .cmp(&right.first_day)
            .then_with(|| left.order_number.cmp(&right.order_number))
    });
    let truncated = baskets.len() > QUEUE_LIMIT;
    let items = baskets
        .iter()
        .take(QUEUE_LIMIT)
        .map(|basket| {
            let services = basket.services_gross.round_cents();
            let outlays = basket.outlays_gross.round_cents();
            json!({
                "order_id": basket.order_id,
                "order_number": basket.order_number,
                "order_status": basket.order_status,
                "patient_id": basket.patient_id,
                "patient_pid": basket.patient_pid,
                "patient_name": basket.patient_name,
                "currency": basket.currency,
                "open_items": basket.items,
                "outlay_items": basket.outlay_items,
                "services_gross": money::money_string(services),
                "outlays_gross": money::money_string(outlays),
                "total_gross": money::money_string(services + outlays),
                "first_day": basket.first_day.map(|day| day.to_string()),
                "last_day": basket.last_day.map(|day| day.to_string()),
            })
        })
        .collect::<Vec<_>>();

    let total = items.len();
    Json(json!({
        "items": items,
        "total": total,
        "truncated": truncated,
    }))
    .into_response()
}
