//! `POST /quotes/{quote_id}/final-preview`: what a final invoice with the
//! given lines would bill and how the order's advances would be set off at
//! its release (owner 2026-11-17), before anything is created.
//!
//! The lines are built by the code that creates the invoice
//! (`build_selected_invoice_snapshot` and the services outside the quote).
//! The set-off follows `advance_application::apply_available_advances_tx`:
//! the issued advances of the order the final invoice settles, oldest first,
//! each per VAT category within what its payments hold
//! (`advance_rows::advance_available_rows`) and what the final invoice still
//! bills in the category (`advance_rows::plan_allocation_rows`). An unpaid
//! advance deducts nothing. Interim invoices of the quote are listed: their
//! quantities are not billed again. The recipient check of the release
//! (another recipient needs a confirmation by number) is not previewed.

use axum::{
    Json,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::advance_rows;
use super::document::{VatBreakdownRow, advance_vat_rows};
use super::{
    CreateInvoiceLineSelection, build_selected_invoice_snapshot, can_create_invoices,
    closed_quote_invoice_message, decimal_to_string, ensure_patient_access, err, final_delivery,
    load_quote_invoice_context,
};
use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[derive(Deserialize)]
pub(super) struct FinalPreviewRequest {
    line_items: Option<Vec<CreateInvoiceLineSelection>>,
    #[serde(default)]
    order_services: Vec<final_delivery::OrderServiceSelection>,
}

fn rows_json(rows: &[VatBreakdownRow]) -> Value {
    Value::Array(
        rows.iter()
            .map(|row| {
                json!({
                    "kind": advance_rows::kind_key(row.kind),
                    "vat_rate": decimal_to_string(row.rate),
                    "net": decimal_to_string(row.net),
                    "vat": decimal_to_string(row.vat),
                    "gross": decimal_to_string(row.gross),
                })
            })
            .collect(),
    )
}

pub(super) async fn preview_final_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    body: super::JsonBody<FinalPreviewRequest>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to preview the final invoice";
    if !can_create_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match super::read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let ctx = match load_quote_invoice_context(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_patient_access(&state, &auth, ctx.patient_id).await {
        return response;
    }
    if let Some(message) = closed_quote_invoice_message(&ctx.quote_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let mut snapshot =
        match build_selected_invoice_snapshot(&state, &ctx, "final", body.line_items.as_deref())
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    if let Err(response) = final_delivery::append_order_service_lines(
        &mut snapshot,
        &ctx,
        "final",
        &body.order_services,
    ) {
        return response;
    }

    let mut conn = match state.db.acquire().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %quote_id, "preview final invoice");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %quote_id, "preview final invoice");
        err(StatusCode::INTERNAL_SERVER_ERROR, FAILED)
    };
    let advances = match sqlx::query(
        r#"SELECT advance.id, advance.invoice_number, advance.total_gross,
                  advance.credited_amount, advance.paid_amount,
                  GREATEST(
                      LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                      - COALESCE((
                          SELECT SUM(allocation.amount_gross)
                          FROM invoice_prepayment_allocations allocation
                          WHERE allocation.advance_invoice_id = advance.id
                      ), 0),
                      0
                  ) AS available_amount
           FROM invoices advance
           WHERE advance.order_id = $1
             AND advance.patient_id = $2
             AND advance.invoice_type = 'advance'
             AND advance.status NOT IN ('draft', 'cancelled')
             AND (
                 advance.quote_id IS NULL
                 OR advance.quote_id = $3
                 OR EXISTS (
                     SELECT 1 FROM orders settled_order
                     WHERE settled_order.id = advance.order_id
                       AND settled_order.status = 'cancelled'
                 )
                 OR EXISTS (
                     SELECT 1 FROM quotes advance_quote
                     WHERE advance_quote.id = advance.quote_id
                       AND advance_quote.status IN ('superseded', 'rejected', 'expired')
                 )
             )
           ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#,
    )
    .bind(ctx.order_id)
    .bind(ctx.patient_id)
    .bind(ctx.quote_id)
    .fetch_all(&mut *conn)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(error),
    };

    let mut set_off_advances = Vec::with_capacity(advances.len());
    for advance in &advances {
        let advance_id = advance.try_get::<Uuid, _>("id").unwrap_or_default();
        let available_gross = advance
            .try_get::<Decimal, _>("available_amount")
            .unwrap_or(Decimal::ZERO);
        let categorised = match advance_rows::settlement_rows(&mut conn, advance_id).await {
            Ok(value) => value.is_some(),
            Err(error) => return failed(error),
        };
        let available_rows = if categorised && available_gross > Decimal::ZERO {
            match advance_rows::advance_available_rows(&mut conn, advance_id).await {
                Ok(value) => Some(value),
                Err(error) => return failed(error),
            }
        } else if categorised {
            Some(Vec::new())
        } else {
            None
        };
        set_off_advances.push(advance_rows::SetOffAdvance {
            available_rows,
            available_gross,
            rest_allowed: true,
        });
    }
    // The release's own plan: deductions per VAT category, then the paid
    // rests no category takes set off as payments (owner 2026-11-17).
    let plans = advance_rows::plan_final_set_off(
        &advance_vat_rows(&snapshot.line_items, &[]),
        snapshot.total_gross,
        &set_off_advances,
    );
    let mut deducted_total = Decimal::ZERO;
    let mut rest_total = Decimal::ZERO;
    let mut advance_items = Vec::with_capacity(advances.len());
    for (advance, plan) in advances.iter().zip(&plans) {
        let advance_id = advance.try_get::<Uuid, _>("id").unwrap_or_default();
        let paid = advance
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO);
        let available = advance
            .try_get::<Decimal, _>("available_amount")
            .unwrap_or(Decimal::ZERO);
        let (rows, amount) = (&plan.rows, plan.deduction);
        deducted_total += amount;
        rest_total += plan.rest_applied;
        advance_items.push(json!({
            "invoice_id": advance_id,
            "invoice_number": advance.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            "total_gross": decimal_to_string(
                advance.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)
                    - advance.try_get::<Decimal, _>("credited_amount").unwrap_or(Decimal::ZERO),
            ),
            "paid_gross": decimal_to_string(paid),
            "available_gross": decimal_to_string(available),
            "deduction_gross": decimal_to_string(amount),
            "deduction_rows": rows_json(rows),
            "rest_applied_gross": decimal_to_string(plan.rest_applied),
        }));
    }

    // The Leistungszeitraum the issued invoice prints for these lines (the
    // dialog proposes exactly this; verify2-A S2-4).
    let service_period = match super::document_terms::default_service_period(
        &mut conn,
        "final",
        Some(ctx.order_id),
        &snapshot.line_items,
    )
    .await
    {
        Ok(period) => period,
        Err(error) => return failed(error),
    };

    let interims = match sqlx::query(
        r#"SELECT id, invoice_number, total_gross - credited_amount AS total_gross,
                  status::text AS status
           FROM invoices
           -- Interims of the order, also of a superseded quote (QA3 A S2-1).
           WHERE order_id = $1
             AND quote_id IS NOT NULL
             AND invoice_type = 'interim'
             AND status NOT IN ('draft', 'cancelled')
           ORDER BY release_sequence NULLS FIRST, issued_at, id"#,
    )
    .bind(ctx.order_id)
    .fetch_all(&mut *conn)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(error),
    };

    Json(json!({
        "total_net": decimal_to_string(snapshot.total_net),
        "total_vat": decimal_to_string(snapshot.total_vat),
        "total_gross": decimal_to_string(snapshot.total_gross),
        "rows": rows_json(&advance_vat_rows(&snapshot.line_items, &[])),
        "advances": advance_items,
        "deducted_gross": decimal_to_string(deducted_total),
        "rest_applied_gross": decimal_to_string(rest_total),
        "due_gross": decimal_to_string(snapshot.total_gross - deducted_total - rest_total),
        "service_period": service_period.map(|(from, to)| json!({
            "from": from.to_string(),
            "to": to.to_string(),
        })),
        "interim_invoices": interims.iter().map(|row| json!({
            "invoice_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            "total_gross": decimal_to_string(row.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
        })).collect::<Vec<_>>(),
    }))
    .into_response()
}

/// The advance deductions a draft final invoice will get at its release, by
/// the plan of the release (`advance_rows::plan_final_set_off`), for the
/// draft's preview PDF: the preview states what the issued document will
/// state (QA3 D S3-3). Empty for any other invoice.
pub(super) async fn planned_draft_deductions(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
) -> Result<
    (
        Vec<super::document::DeductedAdvance>,
        Vec<super::document::SetOffAdvanceRest>,
    ),
    sqlx::Error,
> {
    let Some(draft) = sqlx::query(
        r#"SELECT order_id, patient_id, quote_id, line_items, total_gross
           FROM invoices
           WHERE id = $1 AND status = 'draft' AND invoice_type = 'final'
             AND order_id IS NOT NULL"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok((Vec::new(), Vec::new()));
    };
    let line_items = draft.try_get::<Value, _>("line_items")?;
    let total_gross = draft.try_get::<Decimal, _>("total_gross")?;
    let advances = sqlx::query(
        r#"SELECT advance.id, advance.invoice_number, advance.issued_at,
                  (invoice_recipient_identity(advance.recipient_snapshot)
                      IS NOT DISTINCT FROM invoice_recipient_identity(
                          COALESCE(
                              draft.recipient_snapshot,
                              invoice_recipient_resolve(
                                  draft.patient_id, draft.payer_patient_id,
                                  draft.payer_patient_relation_id,
                                  draft.payer_contact_name, draft.payer_contact_email,
                                  draft.payer_address_street, draft.payer_address_zip,
                                  draft.payer_address_city, draft.payer_address_country,
                                  draft.payer_address_supplement
                              )
                          )
                      )
                  ) AS same_recipient,
                  advance.recipient_snapshot ->> 'name' AS advance_recipient_name,
                  advance.payer_role AS advance_payer_role,
                  COALESCE(
                      draft.recipient_snapshot,
                      invoice_recipient_resolve(
                          draft.patient_id, draft.payer_patient_id,
                          draft.payer_patient_relation_id,
                          draft.payer_contact_name, draft.payer_contact_email,
                          draft.payer_address_street, draft.payer_address_zip,
                          draft.payer_address_city, draft.payer_address_country,
                          draft.payer_address_supplement
                      )
                  ) ->> 'name' AS draft_recipient_name,
                  draft.payer_role AS draft_payer_role,
                  GREATEST(
                      LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                      - COALESCE((
                          SELECT SUM(allocation.amount_gross)
                          FROM invoice_prepayment_allocations allocation
                          WHERE allocation.advance_invoice_id = advance.id
                      ), 0),
                      0
                  ) AS available_amount
           FROM invoices draft
           JOIN invoices advance
             ON advance.order_id = draft.order_id
            AND advance.patient_id = draft.patient_id
            AND upper(advance.currency) = upper(draft.currency)
            AND advance.invoice_type = 'advance'
            AND advance.status NOT IN ('draft', 'cancelled')
           WHERE draft.id = $1
             -- The release's filter (`preview_final_invoice`).
             AND (
                 advance.quote_id IS NULL
                 OR advance.quote_id = draft.quote_id
                 OR EXISTS (SELECT 1 FROM orders settled_order
                            WHERE settled_order.id = advance.order_id
                              AND settled_order.status = 'cancelled')
                 OR EXISTS (SELECT 1 FROM quotes advance_quote
                            WHERE advance_quote.id = advance.quote_id
                              AND advance_quote.status IN ('superseded', 'rejected', 'expired'))
             )
           ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#,
    )
    .bind(invoice_id)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter(|advance| {
        let text = |column: &str| {
            advance
                .try_get::<Option<String>, _>(column)
                .unwrap_or_default()
        };
        advance
            .try_get::<Option<bool>, _>("same_recipient")
            .unwrap_or_default()
            .unwrap_or(false)
            || super::payer::advance_names_same_person(
                text("advance_recipient_name").as_deref(),
                text("advance_payer_role").as_deref(),
                text("draft_recipient_name").as_deref().unwrap_or_default(),
                text("draft_payer_role").as_deref(),
            )
    })
    .collect::<Vec<_>>();
    let mut set_off = Vec::with_capacity(advances.len());
    for advance in &advances {
        let advance_id = advance.try_get::<Uuid, _>("id")?;
        let available_gross = advance
            .try_get::<Decimal, _>("available_amount")
            .unwrap_or(Decimal::ZERO);
        let categorised = advance_rows::settlement_rows(&mut *conn, advance_id)
            .await?
            .is_some();
        let available_rows = if categorised && available_gross > Decimal::ZERO {
            Some(advance_rows::advance_available_rows(&mut *conn, advance_id).await?)
        } else if categorised {
            Some(Vec::new())
        } else {
            None
        };
        set_off.push(advance_rows::SetOffAdvance {
            available_rows,
            available_gross,
            rest_allowed: true,
        });
    }
    let plans = advance_rows::plan_final_set_off(
        &advance_vat_rows(&line_items, &[]),
        total_gross,
        &set_off,
    );
    let mut deducted = Vec::new();
    let mut rests = Vec::new();
    for (advance, plan) in advances.iter().zip(&plans) {
        if plan.rest_applied > Decimal::ZERO {
            rests.push(super::document::SetOffAdvanceRest {
                invoice_number: advance
                    .try_get::<Option<String>, _>("invoice_number")?
                    .unwrap_or_default(),
                amount: plan.rest_applied,
            });
        }
        let rows = plan
            .rows
            .iter()
            .filter(|row| !row.gross.is_zero() || !row.vat.is_zero())
            .cloned()
            .collect::<Vec<_>>();
        if rows.is_empty() {
            continue;
        }
        deducted.push(super::document::DeductedAdvance {
            invoice_number: advance
                .try_get::<Option<String>, _>("invoice_number")?
                .unwrap_or_default(),
            issue_date: super::invoice_document_date(
                advance.try_get::<chrono::DateTime<chrono::Utc>, _>("issued_at")?,
            ),
            rows,
        });
    }
    Ok((deducted, rests))
}
