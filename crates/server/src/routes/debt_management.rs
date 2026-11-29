use std::collections::BTreeMap;

use axum::{Json, http::StatusCode, response::IntoResponse};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::state::AppState;

/// The patient's open invoices with what each still asks for once the money
/// GMED holds for its debtor is counted: the rule of reminders, the statement
/// and the portal (`invoice_amount_to_pay`). An invoice a paid advance covers
/// is no debt; the panels showed the gross figure next to a reminder for the
/// net one (QA 2026-10-31, R3-11).
pub(crate) struct NetOpenInvoice {
    pub(crate) invoice_id: Uuid,
    pub(crate) order_id: Option<Uuid>,
    pub(crate) currency: String,
    pub(crate) overdue: bool,
    pub(crate) to_pay: Decimal,
}

pub(crate) async fn load_net_open_invoices(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<NetOpenInvoice>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT id, order_id, status, UPPER(currency) AS currency
           FROM invoices
           WHERE patient_id = $1
             AND status NOT IN ('draft', 'paid', 'cancelled')"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await?;
    let mut invoices = Vec::with_capacity(rows.len());
    for row in rows {
        let invoice_id: Uuid = row.try_get("id")?;
        let to_pay = crate::routes::invoices::advance_application::invoice_amount_to_pay(
            &state.db, invoice_id,
        )
        .await?
        .unwrap_or(Decimal::ZERO);
        invoices.push(NetOpenInvoice {
            invoice_id,
            order_id: row.try_get("order_id")?,
            currency: row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            overdue: row.try_get::<String, _>("status")? == "overdue",
            to_pay,
        });
    }
    Ok(invoices)
}

/// [`load_net_open_invoices`] for the invoices of several orders.
pub(crate) async fn load_net_open_order_invoices(
    state: &AppState,
    order_ids: &[Uuid],
) -> Result<Vec<NetOpenInvoice>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT id, order_id, status, UPPER(currency) AS currency
           FROM invoices
           WHERE order_id = ANY($1)
             AND status NOT IN ('draft', 'paid', 'cancelled')"#,
    )
    .bind(order_ids)
    .fetch_all(&state.db)
    .await?;
    let invoice_ids = rows
        .iter()
        .map(|row| row.try_get::<Uuid, _>("id"))
        .collect::<Result<Vec<_>, _>>()?;
    let to_pay = crate::routes::invoices::advance_application::invoice_amounts_to_pay(
        &state.db,
        &invoice_ids,
    )
    .await?;
    rows.into_iter()
        .map(|row| {
            let invoice_id: Uuid = row.try_get("id")?;
            Ok(NetOpenInvoice {
                invoice_id,
                order_id: row.try_get("order_id")?,
                currency: row
                    .try_get::<String, _>("currency")
                    .unwrap_or_else(|_| "EUR".to_string()),
                overdue: row.try_get::<String, _>("status")? == "overdue",
                to_pay: to_pay.get(&invoice_id).copied().unwrap_or(Decimal::ZERO),
            })
        })
        .collect()
}

/// Overdue invoices that still ask for money (all currencies) and the open
/// amount summed only within `currency` so mixed currencies are never added.
pub(crate) fn net_debt_figures_for_currency<'a>(
    invoices: impl Iterator<Item = &'a NetOpenInvoice>,
    currency: &str,
) -> (i64, Decimal) {
    let mut overdue = 0;
    let mut open = Decimal::ZERO;
    for invoice in invoices {
        if invoice.to_pay > Decimal::ZERO {
            overdue += i64::from(invoice.overdue);
            if invoice.currency.eq_ignore_ascii_case(currency) {
                open += invoice.to_pay;
            }
        }
    }
    (overdue, open)
}

pub(crate) struct OrderDebtManagementState {
    pub(crate) blocking: bool,
    pub(crate) blocking_reason: Option<String>,
    pub(crate) payload: Value,
}

pub(crate) struct PatientDebtManagementState {
    pub(crate) blocking: bool,
    pub(crate) blocking_reason: Option<String>,
    pub(crate) overdue_invoice_count: i64,
    pub(crate) outstanding_balance: Decimal,
    pub(crate) payload: Value,
}

pub(crate) fn is_valid_debt_management_status(value: &str) -> bool {
    matches!(
        value,
        "not_required"
            | "review_required"
            | "payment_plan"
            | "awaiting_payment"
            | "escalated"
            | "cleared"
    )
}

pub(crate) fn debt_status_is_open(value: &str) -> bool {
    matches!(
        value,
        "review_required" | "payment_plan" | "awaiting_payment" | "escalated"
    )
}

pub(crate) async fn ensure_order_debt_management_state(
    state: &AppState,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"INSERT INTO order_debt_management (order_id)
           VALUES ($1)
           ON CONFLICT (order_id) DO NOTHING"#,
    )
    .bind(order_id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "ensure order debt-management state");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load debt-management state",
        )
    })?;

    Ok(())
}

pub(crate) async fn load_order_debt_management_state(
    state: &AppState,
    order_id: Uuid,
    overdue_invoice_count: i64,
    outstanding_balance: Decimal,
) -> Result<OrderDebtManagementState, axum::response::Response> {
    ensure_order_debt_management_state(state, order_id).await?;

    let row = sqlx::query(
        r#"SELECT dm.status,
                  dm.note,
                  dm.owner_user_id,
                  owner_user.name AS owner_name,
                  dm.next_review_at,
                  dm.last_contact_at,
                  dm.resolution_note,
                  dm.resolved_at,
                  dm.resolved_by,
                  resolved_by_user.name AS resolved_by_name,
                  dm.created_at,
                  dm.updated_at
           FROM order_debt_management dm
           LEFT JOIN users owner_user ON owner_user.id = dm.owner_user_id
           LEFT JOIN users resolved_by_user ON resolved_by_user.id = dm.resolved_by
           WHERE dm.order_id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "load order debt-management state");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load debt-management state",
        )
    })?;

    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };

    let status: String = row
        .try_get("status")
        .unwrap_or_else(|_| "not_required".to_string());
    let effective_status = effective_status(&status, overdue_invoice_count);
    let blocking = false;
    let blocking_reason = build_blocking_reason(
        &effective_status,
        overdue_invoice_count,
        row.try_get("next_review_at").ok().flatten(),
    );

    Ok(OrderDebtManagementState {
        blocking,
        blocking_reason: None,
        payload: json!({
            "status": status,
            "effective_status": effective_status,
            "workflow_required": overdue_invoice_count > 0 || debt_status_is_open(&status),
            "blocking": blocking,
            "blocking_reason": null,
            "attention_reason": blocking_reason,
            "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
            "owner_user_id": row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default(),
            "owner_name": row.try_get::<Option<String>, _>("owner_name").unwrap_or_default(),
            "next_review_at": row.try_get::<Option<DateTime<Utc>>, _>("next_review_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "last_contact_at": row.try_get::<Option<DateTime<Utc>>, _>("last_contact_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "resolution_note": row.try_get::<Option<String>, _>("resolution_note").unwrap_or_default(),
            "resolved_at": row.try_get::<Option<DateTime<Utc>>, _>("resolved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "resolved_by": row.try_get::<Option<Uuid>, _>("resolved_by").unwrap_or_default(),
            "resolved_by_name": row.try_get::<Option<String>, _>("resolved_by_name").unwrap_or_default(),
            "overdue_invoice_count": overdue_invoice_count,
            "outstanding_balance": decimal_to_string(outstanding_balance),
            "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        }),
    })
}

pub(crate) async fn load_patient_debt_management_state(
    state: &AppState,
    patient_id: Uuid,
) -> Result<PatientDebtManagementState, axum::response::Response> {
    let finance_failed = |e: sqlx::Error| {
        tracing::error!(error = %e, patient_id = %patient_id, "load patient debt-management finance");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load debt-management state",
        )
    };
    let net_invoices = load_net_open_invoices(state, patient_id)
        .await
        .map_err(finance_failed)?;
    let external_receivable_rows = sqlx::query(
        r#"SELECT UPPER(external.currency) AS currency,
                  COALESCE(SUM(balance.released_remaining_receivable_gross), 0) AS amount
           FROM external_invoices external
           JOIN external_invoice_receivable_balances balance
             ON balance.external_invoice_id = external.id
           WHERE external.patient_id = $1
             AND balance.released_remaining_receivable_gross > 0
           GROUP BY UPPER(external.currency)"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(finance_failed)?;
    let mut outstanding_by_currency: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut overdue_invoice_count = 0_i64;
    for invoice in &net_invoices {
        if invoice.to_pay > Decimal::ZERO {
            overdue_invoice_count += i64::from(invoice.overdue);
            *outstanding_by_currency
                .entry(invoice.currency.clone())
                .or_insert(Decimal::ZERO) += invoice.to_pay;
        }
    }
    for row in external_receivable_rows {
        let currency = row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string());
        let amount = row.try_get::<Decimal, _>("amount").unwrap_or(Decimal::ZERO);
        if amount > Decimal::ZERO {
            *outstanding_by_currency
                .entry(currency)
                .or_insert(Decimal::ZERO) += amount;
        }
    }
    let primary_currency = if outstanding_by_currency.contains_key("EUR") {
        "EUR".to_string()
    } else {
        outstanding_by_currency
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| "EUR".to_string())
    };
    let outstanding_balance = outstanding_by_currency
        .get(&primary_currency)
        .copied()
        .unwrap_or(Decimal::ZERO);
    // Which invoices are overdue and to whom they went (a third-party payer's
    // invoice counts too): the re-check panel names them instead of saying
    // "no overdue debt" next to a count (QA D2-08). Debt never blocks.
    let overdue_invoices = sqlx::query(
        r#"SELECT id, invoice_number, due_date, UPPER(currency) AS currency,
                  recipient_snapshot ->> 'name' AS recipient_name,
                  COALESCE((recipient_snapshot ->> 'kind') = 'patient', true) AS billed_to_patient
           FROM invoices
           WHERE patient_id = $1
             AND status = 'overdue'
             AND id = ANY($2)
           ORDER BY due_date NULLS LAST, invoice_number
           LIMIT 10"#,
    )
    .bind(patient_id)
    .bind(
        net_invoices
            .iter()
            .filter(|invoice| invoice.to_pay > Decimal::ZERO)
            .map(|invoice| invoice.invoice_id)
            .collect::<Vec<_>>(),
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load overdue invoices for debt-management");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load debt-management state",
        )
    })?
    .into_iter()
    .map(|row| {
        json!({
            "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            "due_date": row.try_get::<Option<chrono::NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "recipient_name": row.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
            "billed_to_patient": row.try_get::<bool, _>("billed_to_patient").unwrap_or(true),
            "balance_due": decimal_to_string(
                row.try_get::<Uuid, _>("id")
                    .ok()
                    .and_then(|id| net_invoices.iter().find(|invoice| invoice.invoice_id == id))
                    .map_or(Decimal::ZERO, |invoice| invoice.to_pay),
            ),
        })
    })
    .collect::<Vec<_>>();

    let latest = sqlx::query(
        r#"SELECT dm.order_id,
                  o.order_number,
                  UPPER(o.currency) AS order_currency,
                  dm.status,
                  dm.note,
                  dm.owner_user_id,
                  owner_user.name AS owner_name,
                  dm.next_review_at,
                  dm.last_contact_at,
                  dm.resolution_note,
                  dm.resolved_at,
                  dm.resolved_by,
                  resolved_by_user.name AS resolved_by_name,
                  dm.updated_at,
                  COALESCE((
                        SELECT SUM(balance.released_remaining_receivable_gross)
                        FROM external_invoices external
                        JOIN external_invoice_receivable_balances balance
                          ON balance.external_invoice_id = external.id
                        WHERE external.order_id = dm.order_id
                          AND UPPER(external.currency) = UPPER(o.currency)
                  ), 0) AS order_external_receivable
           FROM order_debt_management dm
           JOIN orders o ON o.id = dm.order_id
           LEFT JOIN users owner_user ON owner_user.id = dm.owner_user_id
           LEFT JOIN users resolved_by_user ON resolved_by_user.id = dm.resolved_by
           WHERE o.patient_id = $1
             AND (
                    dm.status <> 'not_required'
                    OR EXISTS (
                        SELECT 1
                        FROM invoices i
                        WHERE i.order_id = dm.order_id
                          AND i.status = 'overdue'
                          AND i.total_gross - COALESCE(i.credited_amount, 0) > COALESCE(i.paid_amount, 0)
                                                + COALESCE(i.prepayment_applied_amount, 0)
                    )
                 )
           ORDER BY dm.updated_at DESC, o.created_at DESC
           LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load patient debt-management latest workflow");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load debt-management state",
        )
    })?;

    let latest_payload = latest.as_ref().map(|row| {
        let status: String = row
            .try_get("status")
            .unwrap_or_else(|_| "not_required".to_string());
        let order_id = row.try_get::<Uuid, _>("order_id").ok();
        let order_currency = row
            .try_get::<String, _>("order_currency")
            .unwrap_or_else(|_| "EUR".to_string());
        let (order_overdue_invoice_count, order_open_invoices) = net_debt_figures_for_currency(
            net_invoices
                .iter()
                .filter(|invoice| invoice.order_id == order_id),
            &order_currency,
        );
        let order_outstanding_balance = order_open_invoices
            + row
                .try_get::<Decimal, _>("order_external_receivable")
                .unwrap_or(Decimal::ZERO);
        let effective_status = effective_status(&status, order_overdue_invoice_count);

        json!({
            "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
            "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
            "currency": order_currency,
            "status": status,
            "effective_status": effective_status,
            "blocking": false,
            "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
            "owner_user_id": row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default(),
            "owner_name": row.try_get::<Option<String>, _>("owner_name").unwrap_or_default(),
            "next_review_at": row.try_get::<Option<DateTime<Utc>>, _>("next_review_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "last_contact_at": row.try_get::<Option<DateTime<Utc>>, _>("last_contact_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "resolution_note": row.try_get::<Option<String>, _>("resolution_note").unwrap_or_default(),
            "resolved_at": row.try_get::<Option<DateTime<Utc>>, _>("resolved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "resolved_by": row.try_get::<Option<Uuid>, _>("resolved_by").unwrap_or_default(),
            "resolved_by_name": row.try_get::<Option<String>, _>("resolved_by_name").unwrap_or_default(),
            "updated_at": row.try_get::<Option<DateTime<Utc>>, _>("updated_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "overdue_invoice_count": order_overdue_invoice_count,
            "outstanding_balance": decimal_to_string(order_outstanding_balance),
        })
    });

    let latest_effective_status = latest.as_ref().map(|row| {
        let status: String = row
            .try_get("status")
            .unwrap_or_else(|_| "not_required".to_string());
        let order_id = row.try_get::<Uuid, _>("order_id").ok();
        let order_currency = row
            .try_get::<String, _>("order_currency")
            .unwrap_or_else(|_| "EUR".to_string());
        let (order_overdue_invoice_count, _) = net_debt_figures_for_currency(
            net_invoices
                .iter()
                .filter(|invoice| invoice.order_id == order_id),
            &order_currency,
        );
        effective_status(&status, order_overdue_invoice_count)
    });

    let blocking = false;
    let blocking_reason = if overdue_invoice_count > 0 {
        Some(format!(
            "{overdue_invoice_count} overdue invoice(s) require payment follow-up"
        ))
    } else if let Some(status) = latest_effective_status {
        build_blocking_reason(&status, 0, None)
    } else {
        None
    };
    let outstanding_by_currency_payload = outstanding_by_currency
        .iter()
        .map(|(currency, amount)| (currency.clone(), json!(decimal_to_string(*amount))))
        .collect::<serde_json::Map<String, Value>>();

    Ok(PatientDebtManagementState {
        blocking,
        blocking_reason: None,
        overdue_invoice_count,
        outstanding_balance,
        payload: json!({
            "blocking": blocking,
            "blocking_reason": null,
            "attention_reason": blocking_reason,
            "overdue_invoice_count": overdue_invoice_count,
            "overdue_invoices": overdue_invoices,
            "currency": primary_currency,
            "outstanding_balance": decimal_to_string(outstanding_balance),
            "outstanding_by_currency": outstanding_by_currency_payload,
            "latest_workflow": latest_payload,
        }),
    })
}

pub(crate) fn effective_status(status: &str, overdue_invoice_count: i64) -> String {
    if overdue_invoice_count > 0 && matches!(status, "not_required" | "cleared") {
        "review_required".to_string()
    } else {
        status.to_string()
    }
}

pub(crate) fn build_blocking_reason(
    status: &str,
    overdue_invoice_count: i64,
    next_review_at: Option<DateTime<Utc>>,
) -> Option<String> {
    if overdue_invoice_count == 0 && !debt_status_is_open(status) {
        return None;
    }

    let base = match status {
        "payment_plan" => {
            if overdue_invoice_count > 0 {
                format!("{overdue_invoice_count} overdue invoice(s) are in payment-plan handling")
            } else {
                "Debt-management payment plan is still open".to_string()
            }
        }
        "awaiting_payment" => {
            if overdue_invoice_count > 0 {
                format!(
                    "{overdue_invoice_count} overdue invoice(s) are awaiting payment confirmation"
                )
            } else {
                "Debt-management is still awaiting payment confirmation".to_string()
            }
        }
        "escalated" => {
            if overdue_invoice_count > 0 {
                format!(
                    "{overdue_invoice_count} overdue invoice(s) are in escalated debt-management"
                )
            } else {
                "Debt-management escalation is still open".to_string()
            }
        }
        _ => {
            if overdue_invoice_count > 0 {
                format!("{overdue_invoice_count} overdue invoice(s) require debt-management review")
            } else {
                "Debt-management review is still open".to_string()
            }
        }
    };

    Some(match next_review_at {
        Some(value) => format!("{base}; next review {}", value.to_rfc3339()),
        None => base,
    })
}

fn decimal_to_string(value: Decimal) -> String {
    crate::money::money_string(value)
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}
