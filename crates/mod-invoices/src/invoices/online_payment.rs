use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::{
    InvoicePaymentContext, PaymentReceipt, RecordedPayment, advance_application, advance_rows,
    decimal_to_string, err, patient_notices, payer, record_invoice_payment_tx,
    run_paid_invoice_follow_up,
};
use gmed_domain::role::Role;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;

const THIRD_PARTY_PAYER_SQL: &str = r#"COALESCE((i.recipient_snapshot ->> 'is_payer')::boolean, false)
    AND (CASE WHEN i.payer_patient_id IS NOT NULL
                   OR i.payer_patient_relation_id IS NOT NULL
                   OR NULLIF(btrim(i.payer_contact_name), '') IS NOT NULL
              THEN i.payer_role ELSE o.payer_role END)
        IS NOT DISTINCT FROM 'cost_bearer'"#;

pub(crate) async fn invoices_payable_by_viewer(
    state: &AppState,
    viewer_user_id: Uuid,
    patient_id: Uuid,
    invoice_ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    if invoice_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT i.id
           FROM invoices i
           LEFT JOIN orders o ON o.id = i.order_id
           WHERE i.id = ANY($2)
             AND i.patient_id = $3
             AND i.released_at IS NOT NULL
             AND i.portal_visible = true
             AND NOT i.hide_amounts_from_patient
             AND i.status NOT IN ('draft', 'cancelled', 'paid')
             AND NOT ({third_party})
             AND NOT ({other_representative})"#,
        third_party = THIRD_PARTY_PAYER_SQL,
        other_representative = payer::other_representative_payer_sql("i", "$1"),
    )))
    .bind(viewer_user_id)
    .bind(invoice_ids)
    .bind(patient_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| row.get::<Uuid, _>("id"))
        .collect())
}

pub(crate) async fn require_payable_by_patient<D: crate::payments::PaymentsDeps>(
    state: &AppState,
    auth: &AuthUser,
    invoice_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    auth.require_any_role(&[Role::Patient])?;
    let patient_id = deps.resolve_self_patient_id(state, auth).await?;
    let visible = sqlx::query_scalar::<_, bool>(
        r#"SELECT true FROM invoices
           WHERE id = $1 AND patient_id = $2
             AND released_at IS NOT NULL AND portal_visible = true"#,
    )
    .bind(invoice_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %invoice_id, "load invoice for online payment");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .unwrap_or(false);
    if !visible {
        return Err(err(StatusCode::NOT_FOUND, "Invoice not found"));
    }
    let payable = invoices_payable_by_viewer(state, auth.user_id, patient_id, &[invoice_id])
        .await
        .map_err(|error| {
            tracing::error!(%error, %invoice_id, "check invoice payer for online payment");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    if payable.is_empty() {
        return Err(gmed_server_core::mail::coded(
            StatusCode::CONFLICT,
            "invoice_not_payable_by_you",
            "This invoice is not yours to pay online",
        ));
    }
    Ok(())
}

pub(crate) struct OnlineReceipt<'a> {
    pub mollie_payment_row_id: Uuid,
    pub amount_gross: Decimal,
    pub reference: &'a str,
    pub paid_at: DateTime<Utc>,
    pub amount_refunded: Decimal,
    pub amount_charged_back: Decimal,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BookingResult {
    Booked(Uuid),
    AlreadyBooked,
    InvoiceClosed,
}

pub(crate) async fn book_mollie_payment(
    state: &AppState,
    receipt: &OnlineReceipt<'_>,
) -> Result<BookingResult, axum::response::Response> {
    let failed = |error: sqlx::Error, step: &str| {
        tracing::error!(%error, step, payment = %receipt.mollie_payment_row_id, "book mollie payment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record payment",
        )
    };
    let mut transaction = state.db.begin().await.map_err(|e| failed(e, "begin"))?;
    let Some(online) = sqlx::query(
        r#"SELECT payment.invoice_id, payment.payment_transaction_id, payment.created_by,
                  invoice.order_id, invoice.created_by AS invoice_created_by
           FROM mollie_payments payment
           JOIN invoices invoice ON invoice.id = payment.invoice_id
           WHERE payment.id = $1
           FOR UPDATE OF payment"#,
    )
    .bind(receipt.mollie_payment_row_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|e| failed(e, "lock mollie payment"))?
    else {
        return Ok(BookingResult::AlreadyBooked);
    };
    if online
        .get::<Option<Uuid>, _>("payment_transaction_id")
        .is_some()
    {
        transaction
            .commit()
            .await
            .map_err(|e| failed(e, "commit"))?;
        return Ok(BookingResult::AlreadyBooked);
    }
    let invoice_id: Uuid = online.get("invoice_id");
    let actor_id: Uuid = online
        .get::<Option<Uuid>, _>("created_by")
        .unwrap_or_else(|| online.get("invoice_created_by"));
    if let Some(order_id) = online.get::<Option<Uuid>, _>("order_id") {
        advance_rows::lock_order_advances(&mut transaction, order_id)
            .await
            .map_err(|e| failed(e, "lock order advances"))?;
    }
    let row = sqlx::query(
        r#"SELECT invoice.id, invoice.order_id, invoice.patient_id,
                  invoice.invoice_number, invoice.status, invoice.invoice_type,
                  invoice.total_vat, invoice.total_gross, invoice.credited_amount,
                  invoice.prepayment_applied_amount, invoice.line_items,
                  invoice.currency
           FROM invoices invoice
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|e| failed(e, "lock invoice"))?;
    let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row.get("order_id"),
        patient_id,
        invoice_number: row
            .get::<Option<String>, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.get("status"),
        total_vat: row.get("total_vat"),
        total_gross: row.get("total_gross"),
        credited_amount: row.get("credited_amount"),
        prepayment_applied_amount: row.get("prepayment_applied_amount"),
        currency: row.get("currency"),
        line_items: row
            .get::<Option<Value>, _>("line_items")
            .unwrap_or_else(|| json!([])),
    };
    let received_on: NaiveDate = gmed_doc_engine::app_time::local(receipt.paid_at).date_naive();
    let recorded = record_invoice_payment_tx(
        &mut transaction,
        &context,
        &row.get::<String, _>("invoice_type"),
        &PaymentReceipt {
            request_id: receipt.mollie_payment_row_id,
            amount_gross: receipt.amount_gross,
            payment_method: "mollie",
            payment_reference: Some(receipt.reference.to_string()),
            received_on,
            note: online
                .get::<Option<Uuid>, _>("created_by")
                .is_none()
                .then(|| "Online-Zahlung über Mollie (Zahlungslink ohne Anmeldung)".to_string()),
            accept_overpayment: true,
            payer_name: None,
            category_split: None,
            financial_account_id: None,
        },
        actor_id,
    )
    .await;
    let RecordedPayment {
        payment_id,
        overpayment_gross,
        applied_advances,
    } = match recorded {
        Ok(recorded) => recorded,
        Err(response) if response.status() == StatusCode::CONFLICT => {
            drop(transaction);
            crate::payments::mollie_payments::mark_booking_problem(
                state,
                receipt.mollie_payment_row_id,
                invoice_id,
                receipt.reference,
                "invoice_closed",
                Some("paid"),
            )
            .await;
            return Ok(BookingResult::InvoiceClosed);
        }
        Err(response) => return Err(response),
    };
    sqlx::query(
        r#"UPDATE mollie_payments
           SET status = 'paid', payment_transaction_id = $2, paid_at = $3,
               booking_problem = NULL, amount_refunded = $4, amount_charged_back = $5,
               last_synced_at = now(), updated_at = now()
           WHERE id = $1"#,
    )
    .bind(receipt.mollie_payment_row_id)
    .bind(payment_id)
    .bind(receipt.paid_at)
    .bind(receipt.amount_refunded)
    .bind(receipt.amount_charged_back)
    .execute(&mut *transaction)
    .await
    .map_err(|e| failed(e, "link mollie payment"))?;
    transaction
        .commit()
        .await
        .map_err(|e| failed(e, "commit"))?;

    let auth = AuthUser {
        selected_patient_id: None,
        user_id: actor_id,
        role: Role::Ceo,
        family_id: Uuid::nil(),
        access_token_jti: Uuid::nil(),
        access_token_expires_at: Utc::now(),
    };
    run_paid_invoice_follow_up(state, &auth, invoice_id, payment_id).await;
    advance_application::follow_up_applied_advances(
        state,
        &auth,
        "advance_paid",
        &applied_advances,
    )
    .await;
    gmed_server_core::realtime::publish_invoice_event(
        state,
        None,
        "invoice.payment_recorded",
        invoice_id,
        json!({
            "payment_transaction_id": payment_id,
            "amount_gross": decimal_to_string(receipt.amount_gross),
            "overpayment_gross": decimal_to_string(overpayment_gross),
            "patient_id": patient_id,
            "payment_method": "mollie",
        }),
    )
    .await;
    if patient_id.is_some() {
        patient_notices::notify_patient(
            state,
            invoice_id,
            patient_notices::PatientInvoiceNotice::PaymentRecorded {
                amount_gross: receipt.amount_gross,
            },
        )
        .await;
    }
    Ok(BookingResult::Booked(payment_id))
}

pub(crate) async fn mark_online_payment(
    state: &AppState,
    viewer_user_id: Uuid,
    patient_id: Uuid,
    invoices: &mut [Value],
) {
    let ids: Vec<Uuid> = invoices
        .iter()
        .filter_map(|invoice| invoice.get("id").and_then(Value::as_str))
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect();
    let mut available = std::collections::BTreeSet::new();
    let connected = matches!(
        crate::payments::mollie_connection::current(state).await,
        Ok(Some(_))
    ) && state.mail_config.console_url.is_some();
    if connected && !ids.is_empty() {
        match invoices_payable_by_viewer(state, viewer_user_id, patient_id, &ids).await {
            Ok(payable) if !payable.is_empty() => {
                match advance_application::invoice_amounts_to_pay(&state.db, &payable).await {
                    Ok(amounts) => {
                        available.extend(
                            amounts
                                .into_iter()
                                .filter(|(_, amount)| {
                                    gmed_shared::money::round_cents(*amount) > Decimal::ZERO
                                })
                                .map(|(id, _)| id),
                        );
                    }
                    Err(error) => tracing::warn!(%error, "amounts to pay for online payment"),
                }
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "invoices payable online"),
        }
    }
    for invoice in invoices.iter_mut() {
        let id = invoice
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok());
        invoice["online_payment_available"] = json!(id.is_some_and(|id| available.contains(&id)));
    }
}
