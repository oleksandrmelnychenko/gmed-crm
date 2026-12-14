use axum::{
    Json,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
use uuid::Uuid;

use super::advance_rows;
use super::document::{
    DeductedAdvance, VatBreakdownRow, advance_vat_rows, deducted_advance_rows,
    load_deducted_advances,
};
use super::{
    CreditNoteIssue, InvoicePaymentContext, InvoicesDeps, IssuedCreditNote,
    can_manage_invoice_finance, coded_err, credit_notes, decimal_to_string, ensure_patient_access,
    err, load_invoice_detail, load_invoice_for_credit_note, plan_credit_note_tx,
    recompute_invoice_settlement_status, store_credit_note_tx, write_invoice_audit_tx,
};
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;

macro_rules! final_quote_covers_advance {
    () => {
        r#"(
        final_invoice.quote_id IS NULL
        OR advance.quote_id IS NULL
        OR advance.quote_id = final_invoice.quote_id
        OR EXISTS (
            SELECT 1 FROM orders settled_order
            WHERE settled_order.id = final_invoice.order_id
              AND settled_order.status = 'cancelled'
        )
        OR EXISTS (
            SELECT 1 FROM quotes advance_quote
            WHERE advance_quote.id = advance.quote_id
              AND advance_quote.status IN ('superseded', 'rejected', 'expired')
        )
    )"#
    };
}

pub(crate) const FINAL_SETTLES_ADVANCE: &str = concat!(
    r#"
    final_invoice.order_id = advance.order_id
    AND final_invoice.patient_id = advance.patient_id
    AND final_invoice.invoice_type = 'final'
    AND final_invoice.status NOT IN ('draft', 'cancelled')
    AND advance.invoice_type = 'advance'
    AND advance.status NOT IN ('draft', 'cancelled')
    AND CASE
            WHEN advance.release_sequence IS NOT NULL
                 AND final_invoice.release_sequence IS NOT NULL
                THEN advance.release_sequence < final_invoice.release_sequence
            ELSE advance.issued_at <= final_invoice.issued_at
        END
    AND (
        invoice_recipient_identity(advance.recipient_snapshot)
            IS NOT DISTINCT FROM invoice_recipient_identity(final_invoice.recipient_snapshot)
        OR COALESCE(
               final_invoice.recipient_snapshot -> 'confirmations'
                   -> 'advance_recipient_mismatch' -> 'advance_invoice_numbers',
               '[]'::jsonb
           ) ? advance.invoice_number
    )
    AND "#,
    final_quote_covers_advance!()
);

pub(crate) const FINAL_QUOTE_COVERS_ADVANCE: &str = final_quote_covers_advance!();

pub(crate) fn advance_rest(total_gross: Decimal, credited: Decimal, allocated: Decimal) -> Decimal {
    (total_gross - credited - allocated).max(Decimal::ZERO)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AdvanceRest {
    Unpaid,
    Unused,
}

impl AdvanceRest {
    pub fn amount(
        self,
        total_gross: Decimal,
        credited: Decimal,
        paid: Decimal,
        allocated: Decimal,
    ) -> Decimal {
        match self {
            Self::Unpaid => advance_rest(total_gross, credited, paid.max(allocated)),
            Self::Unused => advance_rest(total_gross, credited, allocated),
        }
    }
}

pub(crate) struct SettlingFinal {
    pub id: Uuid,
    pub invoice_number: String,
    pub balance_due: Decimal,
}

pub(crate) async fn settling_final_invoice(
    conn: &mut PgConnection,
    advance_invoice_id: Uuid,
) -> Result<Option<SettlingFinal>, sqlx::Error> {
    let sql = format!(
        r#"SELECT final_invoice.id, final_invoice.invoice_number,
                  GREATEST(final_invoice.total_gross - final_invoice.credited_amount
                           - final_invoice.paid_amount - final_invoice.prepayment_applied_amount,
                           0) AS balance_due
           FROM invoices advance
           JOIN invoices final_invoice ON {FINAL_SETTLES_ADVANCE}
           WHERE advance.id = $1
           ORDER BY final_invoice.release_sequence NULLS FIRST, final_invoice.issued_at,
                    final_invoice.id
           LIMIT 1"#
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(advance_invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    Ok(Some(SettlingFinal {
        id: row.try_get("id")?,
        invoice_number: row
            .try_get::<Option<String>, _>("invoice_number")?
            .unwrap_or_default(),
        balance_due: row.try_get("balance_due")?,
    }))
}

async fn allocated_from_advance(
    conn: &mut PgConnection,
    advance_invoice_id: Uuid,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(amount_gross), 0)
           FROM invoice_prepayment_allocations
           WHERE advance_invoice_id = $1"#,
    )
    .bind(advance_invoice_id)
    .fetch_one(conn)
    .await
}

async fn allocated_into(
    conn: &mut PgConnection,
    advance_invoice_id: Uuid,
    target_invoice_id: Uuid,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(amount_gross), 0)
           FROM invoice_prepayment_allocations
           WHERE advance_invoice_id = $1 AND target_invoice_id = $2"#,
    )
    .bind(advance_invoice_id)
    .bind(target_invoice_id)
    .fetch_one(conn)
    .await
}

pub(crate) async fn advance_settlement_json(
    conn: &mut PgConnection,
    advance_invoice_id: Uuid,
    total_gross: Decimal,
    credited: Decimal,
    paid: Decimal,
) -> Result<Value, sqlx::Error> {
    let Some(settling) = settling_final_invoice(conn, advance_invoice_id).await? else {
        return Ok(Value::Null);
    };
    let allocated = allocated_from_advance(conn, advance_invoice_id).await?;
    let into_final = allocated_into(conn, advance_invoice_id, settling.id).await?;
    Ok(json!({
        "final_invoice_id": settling.id,
        "final_invoice_number": settling.invoice_number,
        "final_balance_due": decimal_to_string(settling.balance_due),
        "applied_amount": decimal_to_string(into_final),
        "other_applied_amount": decimal_to_string(allocated - into_final),
        "open_rest": decimal_to_string(
            AdvanceRest::Unused.amount(total_gross, credited, paid, allocated)
        ),
        "unpaid_rest": decimal_to_string(
            AdvanceRest::Unpaid.amount(total_gross, credited, paid, allocated)
        ),
    }))
}

fn failed_response(error: sqlx::Error, invoice_id: Uuid, step: &str) -> axum::response::Response {
    tracing::error!(%error, %invoice_id, step, "advance settlement");
    err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to create credit note",
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn close_advance_rest_tx<D: InvoicesDeps>(
    transaction: &mut Transaction<'_, Postgres>,
    advance_invoice_id: Uuid,
    final_invoice_number: &str,
    actor_id: Uuid,
    scope: AdvanceRest,
    final_release_invoice_id: Option<Uuid>,
    freed_by_credit_note: Option<&str>,
    deps: &D,
) -> Result<Option<IssuedCreditNote>, axum::response::Response> {
    let Some((context, _)) = load_invoice_for_credit_note(transaction, advance_invoice_id, true)
        .await
        .map_err(|error| failed_response(error, advance_invoice_id, "lock advance"))?
    else {
        return Ok(None);
    };
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return Ok(None);
    }
    let paid = sqlx::query_scalar::<_, Decimal>("SELECT paid_amount FROM invoices WHERE id = $1")
        .bind(advance_invoice_id)
        .fetch_one(&mut **transaction)
        .await
        .map_err(|error| failed_response(error, advance_invoice_id, "advance cash"))?;
    let allocated = allocated_from_advance(transaction, advance_invoice_id)
        .await
        .map_err(|error| failed_response(error, advance_invoice_id, "advance allocations"))?;
    let rest = scope.amount(
        context.total_gross,
        context.credited_amount,
        paid,
        allocated,
    );
    if rest <= Decimal::ZERO {
        return Ok(None);
    }
    let existing = credit_notes::load_active_credits(transaction, advance_invoice_id)
        .await
        .map_err(|error| failed_response(error, advance_invoice_id, "advance credits"))?;
    let creditable = credit_notes::creditable_lines_for_invoice(
        &context.line_items,
        &existing,
        context.total_gross,
    );
    let by_category = category_rest(transaction, advance_invoice_id, scope)
        .await
        .map_err(|error| failed_response(error, advance_invoice_id, "advance rest by category"))?
        .filter(|rows| rows.iter().map(|row| row.gross).sum::<Decimal>() == rest)
        .and_then(|rows| category_rest_selection(&creditable, &rows));
    let Some(selection) =
        by_category.or_else(|| credit_notes::proportional_selection(&creditable, rest))
    else {
        tracing::warn!(
            invoice_id = %advance_invoice_id,
            rest = %rest,
            "advance rest left open: no line of the advance can take the credit"
        );
        return Ok(None);
    };
    let request_selection = selection.to_json();
    let reason = match freed_by_credit_note.map(str::trim) {
        Some(credit_note_number) if !credit_note_number.is_empty() => format!(
            "Restbetrag der Anzahlungsrechnung {} – freigegeben durch die Gutschrift {} zur Rechnung {}",
            context.invoice_number.trim(),
            credit_note_number,
            final_invoice_number.trim()
        ),
        _ => format!(
            "Restbetrag der Anzahlungsrechnung {} – abgerechnet mit der Schlussrechnung {}",
            context.invoice_number.trim(),
            final_invoice_number.trim()
        ),
    };
    let issue = CreditNoteIssue {
        selection: &selection,
        request_selection: &request_selection,
        reason: &reason,
        issued_on: gmed_doc_engine::app_time::today(),
        portal_visible: true,
        request_id: Uuid::new_v4(),
        user_id: actor_id,
        source_order_leistung_id: None,
        final_release_invoice_id,
    };
    let plan = plan_credit_note_tx(transaction, &context, issue.selection).await?;
    let issued = store_credit_note_tx(
        transaction,
        &context,
        &issue,
        &plan,
        &[],
        json!({
            "advance_rest": true,
            "settled_by_invoice_number": final_invoice_number,
        }),
        deps,
    )
    .await?;
    Ok(Some(issued))
}

async fn category_rest(
    conn: &mut PgConnection,
    advance_id: Uuid,
    scope: AdvanceRest,
) -> Result<Option<Vec<super::document::VatBreakdownRow>>, sqlx::Error> {
    if super::advance_rows::settlement_rows(conn, advance_id)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let (rows, paid) = super::advance_rows::advance_paid(conn, advance_id).await?;
    let mut allocated = Vec::new();
    for allocation in super::advance_rows::allocation_rows(conn, advance_id, true).await? {
        super::advance_rows::add_rows(&mut allocated, &allocation.rows);
    }
    let used = rows
        .iter()
        .map(|row| {
            let key = super::advance_rows::category_of(row);
            let sum = |items: &[super::document::VatBreakdownRow]| {
                items
                    .iter()
                    .filter(|item| super::advance_rows::category_of(item) == key)
                    .fold((Decimal::ZERO, Decimal::ZERO), |(gross, vat), item| {
                        (gross + item.gross, vat + item.vat)
                    })
            };
            let (allocated_gross, allocated_vat) = sum(&allocated);
            let (paid_gross, paid_vat) = sum(&paid);
            let (gross, vat) = match scope {
                AdvanceRest::Unpaid if paid_gross > allocated_gross => (paid_gross, paid_vat),
                _ => (allocated_gross, allocated_vat),
            };
            super::document::VatBreakdownRow {
                kind: key.0,
                rate: key.1,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect::<Vec<_>>();
    let mut rest = super::advance_rows::subtract_rows(&rows, &used);
    rest.retain(|row| row.gross > Decimal::ZERO);
    Ok(Some(rest))
}

fn category_rest_selection(
    creditable: &[credit_notes::CreditableLine],
    rest: &[super::document::VatBreakdownRow],
) -> Option<credit_notes::CreditSelection> {
    let mut selected = Vec::new();
    for row in rest {
        let key = super::advance_rows::category_of(row);
        let lines = creditable
            .iter()
            .filter(|line| {
                super::advance_rows::category_for(line.is_cost_passthrough, line.vat_rate) == key
            })
            .cloned()
            .collect::<Vec<_>>();
        match credit_notes::proportional_selection(&lines, row.gross)? {
            credit_notes::CreditSelection::Lines(items) => selected.extend(items),
            _ => return None,
        }
    }
    (!selected.is_empty()).then_some(credit_notes::CreditSelection::Lines(selected))
}

pub(super) async fn close_settled_advances_tx<D: InvoicesDeps>(
    transaction: &mut Transaction<'_, Postgres>,
    final_invoice_id: Uuid,
    actor_id: Uuid,
    deps: &D,
) -> Result<Vec<IssuedCreditNote>, axum::response::Response> {
    let sql = format!(
        r#"SELECT advance.id, final_invoice.invoice_number
           FROM invoices final_invoice
           JOIN invoices advance ON {FINAL_SETTLES_ADVANCE}
           WHERE final_invoice.id = $1
           ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(final_invoice_id)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| failed_response(error, final_invoice_id, "settled advances"))?;
    let mut issued: Vec<IssuedCreditNote> = Vec::new();
    for row in rows {
        let advance_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let final_number = row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default();
        match close_advance_rest_tx(
            transaction,
            advance_id,
            &final_number,
            actor_id,
            AdvanceRest::Unpaid,
            Some(final_invoice_id),
            None,
            deps,
        )
        .await
        {
            Ok(Some(credit)) => issued.push(credit),
            Ok(None) => {}
            Err(response) => {
                for credit in &mut issued {
                    credit.discard_document(deps).await;
                }
                return Err(response);
            }
        }
    }
    Ok(issued)
}

pub(crate) struct AppliedAdvanceRest {
    pub advance_invoice_id: Uuid,
    pub advance_invoice_number: String,
    pub credit_transfer_id: Uuid,
    pub amount_gross: Decimal,
    pub payload: Value,
}

#[derive(Default)]
pub(super) struct ReleaseRests {
    pub credit_notes: Vec<IssuedCreditNote>,
    pub transfers: Vec<AppliedAdvanceRest>,
}

impl ReleaseRests {
    pub async fn discard_documents<D: InvoicesDeps>(&mut self, deps: &D) {
        for credit in &mut self.credit_notes {
            credit.discard_document(deps).await;
        }
    }

    pub fn audit_json(&self) -> Value {
        json!({
            "advance_rest_credit_notes": self
                .credit_notes
                .iter()
                .map(IssuedCreditNote::summary_json)
                .collect::<Vec<_>>(),
            "advance_rest_transfers": self.transfers.iter().map(|transfer| json!({
                "credit_transfer_id": transfer.credit_transfer_id,
                "advance_invoice_id": transfer.advance_invoice_id,
                "advance_invoice_number": transfer.advance_invoice_number,
                "amount_gross": decimal_to_string(transfer.amount_gross),
            })).collect::<Vec<_>>(),
        })
    }
}

pub(super) async fn apply_advance_rests_tx<D: InvoicesDeps>(
    transaction: &mut Transaction<'_, Postgres>,
    final_invoice_id: Uuid,
    actor_id: Uuid,
    freed_by_credit_note: Option<&str>,
    deps: &D,
) -> Result<ReleaseRests, axum::response::Response> {
    let mut done = ReleaseRests::default();
    let sql = format!(
        r#"SELECT advance.id, advance.invoice_number AS advance_invoice_number,
                  final_invoice.invoice_number AS final_invoice_number,
                  (invoice_recipient_identity(advance.recipient_snapshot)
                      IS NOT DISTINCT FROM invoice_recipient_identity(final_invoice.recipient_snapshot))
                      AS same_recipient,
                  advance.recipient_snapshot ->> 'name' AS advance_recipient_name,
                  advance.payer_role AS advance_payer_role,
                  final_invoice.recipient_snapshot ->> 'name' AS final_recipient_name,
                  final_invoice.payer_role AS final_payer_role,
                  upper(advance.currency) = upper(final_invoice.currency) AS same_currency,
                  GREATEST(
                      LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                      - COALESCE((
                          SELECT SUM(allocation.amount_gross)
                          FROM invoice_prepayment_allocations allocation
                          WHERE allocation.advance_invoice_id = advance.id
                      ), 0),
                      0
                  ) AS unused_paid
           FROM invoices final_invoice
           JOIN invoices advance ON {FINAL_SETTLES_ADVANCE}
           WHERE final_invoice.id = $1
           ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#
    );
    let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(final_invoice_id)
        .fetch_all(&mut **transaction)
        .await
    {
        Ok(rows) => rows,
        Err(error) => return Err(failed_response(error, final_invoice_id, "advance rests")),
    };
    for row in rows {
        let text = |column: &str| row.try_get::<Option<String>, _>(column).unwrap_or_default();
        let same_person = row
            .try_get::<Option<bool>, _>("same_recipient")
            .unwrap_or_default()
            .unwrap_or(false)
            || super::payer::advance_names_same_person(
                text("advance_recipient_name").as_deref(),
                text("advance_payer_role").as_deref(),
                text("final_recipient_name").as_deref().unwrap_or_default(),
                text("final_payer_role").as_deref(),
            );
        let unused_paid = row
            .try_get::<Decimal, _>("unused_paid")
            .unwrap_or(Decimal::ZERO);
        if !same_person
            || !row
                .try_get::<Option<bool>, _>("same_currency")
                .unwrap_or_default()
                .unwrap_or(false)
            || unused_paid <= Decimal::ZERO
        {
            continue;
        }
        let advance_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let final_number = text("final_invoice_number").unwrap_or_default();
        let final_open =
            match super::credit_transfers::load_locked_invoice(transaction, final_invoice_id).await
            {
                Ok(Some(value)) => value,
                Ok(None) => break,
                Err(error) => {
                    done.discard_documents(deps).await;
                    return Err(failed_response(error, final_invoice_id, "lock final"));
                }
            };
        if final_open.balance_due() <= Decimal::ZERO {
            break;
        }
        match close_advance_rest_tx(
            transaction,
            advance_id,
            &final_number,
            actor_id,
            AdvanceRest::Unused,
            Some(final_invoice_id),
            freed_by_credit_note,
            deps,
        )
        .await
        {
            Ok(Some(credit)) => done.credit_notes.push(credit),
            Ok(None) => {}
            Err(response) => {
                done.discard_documents(deps).await;
                return Err(response);
            }
        }
        let advance =
            match super::credit_transfers::load_locked_invoice(transaction, advance_id).await {
                Ok(Some(value)) => value,
                Ok(None) => continue,
                Err(error) => {
                    done.discard_documents(deps).await;
                    return Err(failed_response(error, advance_id, "lock advance rest"));
                }
            };
        let amount = advance
            .refundable_credit()
            .min(final_open.balance_due())
            .min(unused_paid);
        if amount <= Decimal::ZERO {
            continue;
        }
        let request = super::credit_transfers::TransferRequest {
            request_id: Uuid::new_v4(),
            amount_gross: amount,
            transferred_on: gmed_doc_engine::app_time::today(),
            note: Some(format!(
                "Restbetrag der Anzahlungsrechnung {} – verrechnet mit der Schlussrechnung {}",
                advance.context.invoice_number.trim(),
                final_number.trim()
            )),
            actor_id,
            final_release_invoice_id: Some(final_invoice_id),
        };
        match super::credit_transfers::transfer_credit_tx(
            transaction,
            &request,
            &advance,
            &final_open,
        )
        .await
        {
            Ok(legs) => done.transfers.push(AppliedAdvanceRest {
                advance_invoice_id: advance_id,
                advance_invoice_number: advance.context.invoice_number.clone(),
                credit_transfer_id: legs.transfer_id,
                amount_gross: amount,
                payload: legs.payload,
            }),
            Err(response) => {
                done.discard_documents(deps).await;
                return Err(response);
            }
        }
    }
    Ok(done)
}

pub(crate) async fn release_rest_transfers_gross(
    conn: &mut PgConnection,
    final_invoice_id: Uuid,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(transfer.amount_gross), 0)
           FROM invoice_credit_transfers transfer
           WHERE transfer.final_release_invoice_id = $1
             AND transfer.target_invoice_id = $1
             AND NOT EXISTS (
                 SELECT 1 FROM invoice_payment_transactions reversal
                 WHERE reversal.reverses_transaction_id = transfer.target_payment_transaction_id
                   AND reversal.transaction_type = 'reversal'
             )"#,
    )
    .bind(final_invoice_id)
    .fetch_one(conn)
    .await
}

pub(super) async fn reverse_release_transfers_tx(
    transaction: &mut Transaction<'_, Postgres>,
    final_invoice_id: Uuid,
    reason: &str,
    actor_id: Uuid,
    only_created_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Vec<Value>, axum::response::Response> {
    let ids = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT transfer.id
           FROM invoice_credit_transfers transfer
           WHERE transfer.final_release_invoice_id = $1
             AND transfer.target_invoice_id = $1
             AND NOT EXISTS (
                 SELECT 1 FROM invoice_payment_transactions reversal
                 WHERE reversal.reverses_transaction_id = transfer.target_payment_transaction_id
                   AND reversal.transaction_type = 'reversal'
             )
             AND ($2::TIMESTAMPTZ IS NULL OR transfer.created_at = $2)
           ORDER BY transfer.created_at DESC, transfer.id DESC"#,
    )
    .bind(final_invoice_id)
    .bind(only_created_at)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| failed_response(error, final_invoice_id, "release transfers"))?;
    let mut payloads = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(transfer) = super::credit_transfers::load_stored_transfer(transaction, id)
            .await
            .map_err(|error| failed_response(error, final_invoice_id, "load release transfer"))?
        else {
            continue;
        };
        payloads.push(
            super::credit_transfers::reverse_credit_transfer_tx(
                transaction,
                &transfer,
                reason,
                gmed_doc_engine::app_time::today().max(transfer.transferred_on),
                actor_id,
            )
            .await?,
        );
    }
    Ok(payloads)
}

pub(crate) struct ReversedReleaseCredit {
    pub advance_invoice_id: Uuid,
    pub credit_note_id: Uuid,
    pub reversal_id: Uuid,
    pub patient_id: Uuid,
    pub amount_gross: Decimal,
    blob: Option<super::stored_documents::PendingBlob>,
}

impl ReversedReleaseCredit {
    pub async fn discard_document<D: InvoicesDeps>(&mut self, deps: &D) {
        if let Some(blob) = self.blob.take() {
            blob.discard(deps).await;
        }
    }

    pub fn audit_json(&self) -> Value {
        json!({
            "advance_invoice_id": self.advance_invoice_id,
            "credit_note_transaction_id": self.credit_note_id,
            "reversal_transaction_id": self.reversal_id,
            "amount_gross": decimal_to_string(self.amount_gross),
        })
    }
}

pub(super) async fn reverse_release_credit_notes_tx<D: InvoicesDeps>(
    transaction: &mut Transaction<'_, Postgres>,
    final_invoice_id: Uuid,
    reason: &str,
    actor_id: Uuid,
    only_created_at: Option<chrono::DateTime<chrono::Utc>>,
    deps: &D,
) -> Result<Vec<ReversedReleaseCredit>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT credit.id, credit.invoice_id, advance.patient_id
           FROM invoice_credit_note_transactions credit
           JOIN invoices advance ON advance.id = credit.invoice_id
           WHERE credit.final_release_invoice_id = $1
             AND credit.transaction_type = 'credit_note'
             AND NOT EXISTS (
                 SELECT 1 FROM invoice_credit_note_transactions reversal
                 WHERE reversal.reverses_transaction_id = credit.id
                   AND reversal.transaction_type = 'reversal'
             )
             AND ($2::TIMESTAMPTZ IS NULL OR credit.created_at = $2)
           ORDER BY credit.created_at DESC, credit.document_number DESC"#,
    )
    .bind(final_invoice_id)
    .bind(only_created_at)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| failed_response(error, final_invoice_id, "release credit notes"))?;
    let mut reversed: Vec<ReversedReleaseCredit> = Vec::with_capacity(rows.len());
    for row in rows {
        let credit_note_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let advance_id = row.try_get::<Uuid, _>("invoice_id").unwrap_or_default();
        let patient_id = row.try_get::<Uuid, _>("patient_id").unwrap_or_default();
        match super::reverse_credit_note_tx(
            transaction,
            advance_id,
            credit_note_id,
            reason,
            gmed_doc_engine::app_time::today(),
            actor_id,
            Some(patient_id),
            deps,
        )
        .await
        {
            Ok(value) => reversed.push(ReversedReleaseCredit {
                advance_invoice_id: advance_id,
                credit_note_id,
                reversal_id: value.reversal_id,
                patient_id,
                amount_gross: value.amount_gross,
                blob: value.document.blob,
            }),
            Err(response) => {
                for item in &mut reversed {
                    item.discard_document(deps).await;
                }
                return Err(response);
            }
        }
    }
    Ok(reversed)
}

#[derive(Debug, Default, Clone)]
pub(crate) struct CreditRoom {
    pub released_prepayments: Vec<(Uuid, Decimal)>,
    pub reversed_supplier_costs: Vec<(Uuid, Decimal)>,
    pub reversed_allocation_ids: Vec<Uuid>,
    pub(super) released_advances: Vec<DeductedAdvance>,
}

impl CreditRoom {
    pub fn released_advance_ids(&self) -> Vec<Uuid> {
        let mut ids = self
            .released_prepayments
            .iter()
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn audit_json(&self) -> Value {
        json!({
            "released_prepayments": self.released_prepayments.iter().map(|(id, amount)| json!({
                "advance_invoice_id": id,
                "amount_gross": decimal_to_string(*amount),
            })).collect::<Vec<_>>(),
            "released_advances": super::storno::deducted_advances_to_json(&self.released_advances),
            "reversed_supplier_cost_allocations": self.reversed_supplier_costs.iter().map(|(id, amount)| json!({
                "external_invoice_id": id,
                "amount_gross": decimal_to_string(*amount),
            })).collect::<Vec<_>>(),
        })
    }
}

pub(super) async fn credit_room_needed(
    conn: &mut PgConnection,
    context: &InvoicePaymentContext,
    plan: &credit_notes::CreditNotePlan,
) -> Result<(Decimal, Decimal), sqlx::Error> {
    let remaining = context.total_gross - context.credited_amount - plan.gross;
    let external = active_supplier_cost_allocations(conn, context.invoice_id).await?;
    let mut released = Decimal::ZERO;
    if context.prepayment_applied_amount > Decimal::ZERO {
        if let Some(billed) = rows_after_credit(conn, context, plan_as_credit(plan)).await? {
            let allocations = target_allocations(conn, context.invoice_id, false).await?;
            let kept = kept_allocation_rows(
                &billed,
                &allocations
                    .iter()
                    .map(|allocation| (allocation.stored, allocation.rows.clone()))
                    .collect::<Vec<_>>(),
            );
            for (allocation, kept) in allocations.iter().zip(kept) {
                if let Some(kept) = kept {
                    released +=
                        allocation.amount - kept.iter().map(|row| row.gross).sum::<Decimal>();
                }
            }
        }
        released += (context.prepayment_applied_amount - released - remaining.max(Decimal::ZERO))
            .max(Decimal::ZERO);
    }
    Ok((released, (external - remaining).max(Decimal::ZERO)))
}

async fn active_supplier_cost_allocations(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN external_invoices external ON external.id = allocation.external_invoice_id
           WHERE allocation.patient_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND external.status <> 'cancelled'"#,
    )
    .bind(invoice_id)
    .fetch_one(conn)
    .await
}

pub(super) async fn make_room_for_credit_tx(
    transaction: &mut Transaction<'_, Postgres>,
    context: &InvoicePaymentContext,
    plan: &credit_notes::CreditNotePlan,
    actor_id: Uuid,
) -> Result<CreditRoom, axum::response::Response> {
    let invoice_id = context.invoice_id;
    let failed = |error: sqlx::Error, step: &str| failed_response(error, invoice_id, step);
    let remaining = context.total_gross - context.credited_amount - plan.gross;
    let mut room = CreditRoom::default();

    let used_from_advance = allocated_from_advance(transaction, invoice_id)
        .await
        .map_err(|error| failed(error, "advance allocations"))?;
    if used_from_advance > Decimal::ZERO && remaining < used_from_advance {
        return Err(coded_err(
            StatusCode::CONFLICT,
            "credit_note_below_applied_advance",
            "The advance is credited into a final invoice; release that amount on the final invoice before crediting the advance",
            json!({
                "applied_gross": decimal_to_string(used_from_advance),
                "creditable_gross": decimal_to_string(
                    (context.total_gross - context.credited_amount - used_from_advance)
                        .max(Decimal::ZERO)
                ),
            }),
        ));
    }

    if context.prepayment_applied_amount > Decimal::ZERO {
        release_prepayments_for_credit(transaction, context, plan, remaining, actor_id, &mut room)
            .await?;
    }

    let allocations = sqlx::query(
        r#"SELECT allocation.id, allocation.external_invoice_id, allocation.amount_gross
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN external_invoices external ON external.id = allocation.external_invoice_id
           WHERE allocation.patient_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND external.status <> 'cancelled'
           ORDER BY allocation.created_at DESC, allocation.id DESC
           FOR UPDATE OF allocation"#,
    )
    .bind(invoice_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| failed(error, "lock supplier cost allocations"))?;
    let takes = supplier_cost_takes(
        &allocations
            .iter()
            .map(|allocation| {
                (
                    allocation
                        .try_get::<Uuid, _>("external_invoice_id")
                        .unwrap_or_default(),
                    allocation
                        .try_get::<Decimal, _>("amount_gross")
                        .unwrap_or(Decimal::ZERO),
                )
            })
            .collect::<Vec<_>>(),
        &credited_supplier_costs(&context.line_items, &plan.lines),
        remaining,
    );
    if takes.iter().any(|take| *take > Decimal::ZERO) {
        let note = format!(
            "Rechnungskorrektur (Gutschrift) zu {}",
            context.invoice_number.trim()
        );
        for (allocation, take) in allocations.iter().zip(takes) {
            if take <= Decimal::ZERO {
                continue;
            }
            let allocation_id = allocation.try_get::<Uuid, _>("id").unwrap_or_default();
            let external_id = allocation
                .try_get::<Uuid, _>("external_invoice_id")
                .unwrap_or_default();
            let amount = allocation
                .try_get::<Decimal, _>("amount_gross")
                .unwrap_or(Decimal::ZERO);
            sqlx::query(
                r#"UPDATE external_invoice_patient_invoice_allocations
                   SET reversed_at = now(), reversed_by = $2, reversal_note = $3,
                       reversed_released_gross = $4
                   WHERE id = $1 AND reversed_at IS NULL"#,
            )
            .bind(allocation_id)
            .bind(actor_id)
            .bind(&note)
            .bind(take)
            .execute(&mut **transaction)
            .await
            .map_err(|error| failed(error, "reverse supplier cost allocation"))?;
            let keep = amount - take;
            if keep > Decimal::ZERO {
                sqlx::query(
                    r#"INSERT INTO external_invoice_patient_invoice_allocations (
                            external_invoice_id, patient_invoice_id, amount_gross, created_by
                       ) VALUES ($1, $2, $3, $4)"#,
                )
                .bind(external_id)
                .bind(invoice_id)
                .bind(keep)
                .bind(actor_id)
                .execute(&mut **transaction)
                .await
                .map_err(|error| failed(error, "re-allocate supplier cost"))?;
            }
            audit::write_in_transaction(
                transaction,
                &audit::domain_event(
                    "reverse_external_invoice_receivable_allocation",
                    Some(actor_id),
                    "external_invoice",
                    Some(external_id),
                    json!({
                        "allocation_id": allocation_id,
                        "patient_invoice_id": invoice_id,
                        "amount_gross": decimal_to_string(take),
                        "kept_gross": decimal_to_string(keep),
                        "note": note,
                        "automatic": true,
                        "trigger": "credit_note",
                    }),
                ),
            )
            .await
            .map_err(|error| failed(error, "audit supplier cost reversal"))?;
            room.reversed_allocation_ids.push(allocation_id);
            room.reversed_supplier_costs.push((external_id, take));
        }
    }
    Ok(room)
}

pub(super) async fn link_reversed_allocations_to_credit_note_tx(
    transaction: &mut Transaction<'_, Postgres>,
    allocation_ids: &[Uuid],
    credit_note_id: Uuid,
) -> Result<(), sqlx::Error> {
    if allocation_ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        r#"UPDATE external_invoice_patient_invoice_allocations
           SET reversed_by_credit_note_id = $2
           WHERE id = ANY($1)
             AND reversed_at IS NOT NULL"#,
    )
    .bind(allocation_ids)
    .bind(credit_note_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

struct TargetAllocation {
    id: Uuid,
    advance_id: Uuid,
    amount: Decimal,
    stored: bool,
    rows: Vec<VatBreakdownRow>,
}

async fn target_allocations(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    lock: bool,
) -> Result<Vec<TargetAllocation>, sqlx::Error> {
    let sql = if lock {
        "SELECT id, advance_invoice_id, amount_gross, vat_rows
         FROM invoice_prepayment_allocations
         WHERE target_invoice_id = $1
         ORDER BY created_at, id
         FOR UPDATE"
    } else {
        "SELECT id, advance_invoice_id, amount_gross, vat_rows
         FROM invoice_prepayment_allocations
         WHERE target_invoice_id = $1
         ORDER BY created_at, id"
    };
    let rows = sqlx::query(sql)
        .bind(invoice_id)
        .fetch_all(&mut *conn)
        .await?;
    let mut allocations = Vec::with_capacity(rows.len());
    for row in rows {
        let advance_id = row.try_get::<Uuid, _>("advance_invoice_id")?;
        let amount = row.try_get::<Decimal, _>("amount_gross")?;
        let stored = row
            .try_get::<Option<Value>, _>("vat_rows")?
            .and_then(|value| advance_rows::rows_from_json(&value));
        let (stored, rows) = match stored {
            Some(rows) => (true, rows),
            None => (
                false,
                deducted_advance_rows(&advance_rows::advance_rows(conn, advance_id).await?, amount),
            ),
        };
        allocations.push(TargetAllocation {
            id: row.try_get("id")?,
            advance_id,
            amount,
            stored,
            rows,
        });
    }
    Ok(allocations)
}

async fn rows_after_credit(
    conn: &mut PgConnection,
    context: &InvoicePaymentContext,
    credit: credit_notes::ExistingCredit,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    if !credit_notes::line_snapshot_carries_total(&context.line_items, context.total_gross) {
        return Ok(None);
    }
    let mut credits = credit_notes::load_active_credits(conn, context.invoice_id).await?;
    credits.push(credit);
    Ok(Some(advance_vat_rows(&context.line_items, &credits)))
}

fn plan_as_credit(plan: &credit_notes::CreditNotePlan) -> credit_notes::ExistingCredit {
    credit_notes::ExistingCredit {
        vat: plan.vat,
        gross: plan.gross,
        lines: (!plan.lines.is_empty()).then(|| plan.lines.clone()),
    }
}

fn rows_less(base: &[VatBreakdownRow], minus: &[VatBreakdownRow]) -> Vec<VatBreakdownRow> {
    base.iter()
        .filter_map(|row| {
            let key = advance_rows::category_of(row);
            let (gross, vat) = minus
                .iter()
                .filter(|item| advance_rows::category_of(item) == key)
                .fold((row.gross, row.vat), |(gross, vat), item| {
                    (gross - item.gross, vat - item.vat)
                });
            (!gross.is_zero() || !vat.is_zero()).then_some(VatBreakdownRow {
                kind: key.0,
                rate: key.1,
                net: gross - vat,
                vat,
                gross,
            })
        })
        .collect()
}

fn kept_allocation_rows(
    billed: &[VatBreakdownRow],
    allocations: &[(bool, Vec<VatBreakdownRow>)],
) -> Vec<Option<Vec<VatBreakdownRow>>> {
    let mut left = billed.to_vec();
    allocations
        .iter()
        .map(|(stored, rows)| {
            let kept = if *stored {
                let gross = rows.iter().map(|row| row.gross).sum::<Decimal>();
                advance_rows::plan_allocation_rows(rows, &left, gross)
            } else {
                rows.clone()
            };
            left = advance_rows::subtract_rows(&left, &kept);
            (*stored && !rows_less(rows, &kept).is_empty()).then_some(kept)
        })
        .collect()
}

fn released_advances(
    before: &[DeductedAdvance],
    after: &[DeductedAdvance],
) -> Vec<DeductedAdvance> {
    before
        .iter()
        .filter_map(|advance| {
            let kept = after
                .iter()
                .find(|item| {
                    item.invoice_number == advance.invoice_number
                        && item.issue_date == advance.issue_date
                })
                .map(|item| item.rows.as_slice())
                .unwrap_or_default();
            let mut rows = rows_less(&advance.rows, kept);
            rows.retain(|row| row.gross > Decimal::ZERO);
            (!rows.is_empty()).then(|| DeductedAdvance {
                invoice_number: advance.invoice_number.clone(),
                issue_date: advance.issue_date,
                rows,
            })
        })
        .collect()
}

async fn release_prepayments_for_credit(
    transaction: &mut Transaction<'_, Postgres>,
    context: &InvoicePaymentContext,
    plan: &credit_notes::CreditNotePlan,
    remaining: Decimal,
    actor_id: Uuid,
    room: &mut CreditRoom,
) -> Result<(), axum::response::Response> {
    let invoice_id = context.invoice_id;
    let failed = |error: sqlx::Error, step: &str| failed_response(error, invoice_id, step);
    let before = load_deducted_advances(transaction, invoice_id)
        .await
        .map_err(|error| failed(error, "deducted advances"))?;
    let mut release_context_set = false;

    if let Some(billed) = rows_after_credit(transaction, context, plan_as_credit(plan))
        .await
        .map_err(|error| failed(error, "invoice rows after credit"))?
    {
        let allocations = target_allocations(transaction, invoice_id, true)
            .await
            .map_err(|error| failed(error, "lock prepayment allocations"))?;
        let kept = kept_allocation_rows(
            &billed,
            &allocations
                .iter()
                .map(|allocation| (allocation.stored, allocation.rows.clone()))
                .collect::<Vec<_>>(),
        );
        let changes = allocations
            .iter()
            .zip(kept)
            .filter_map(|(allocation, kept)| kept.map(|kept| (allocation, kept)))
            .collect::<Vec<_>>();
        if !changes.is_empty() {
            set_release_context(transaction, actor_id)
                .await
                .map_err(|error| failed(error, "release actor"))?;
            release_context_set = true;
            for (allocation, _) in &changes {
                sqlx::query("DELETE FROM invoice_prepayment_allocations WHERE id = $1")
                    .bind(allocation.id)
                    .execute(&mut **transaction)
                    .await
                    .map_err(|error| failed(error, "release prepayment allocation"))?;
            }
            for (allocation, kept) in &changes {
                let keep = kept.iter().map(|row| row.gross).sum::<Decimal>();
                if keep > Decimal::ZERO {
                    advance_rows::insert_allocation(
                        transaction,
                        Uuid::new_v4(),
                        allocation.advance_id,
                        invoice_id,
                        keep,
                        Some(kept),
                        actor_id,
                    )
                    .await
                    .map_err(|error| failed(error, "re-apply prepayment"))?;
                }
                let take = allocation.amount - keep;
                write_invoice_audit_tx(
                    transaction,
                    actor_id,
                    "release_invoice_prepayment",
                    invoice_id,
                    json!({
                        "allocation_id": allocation.id,
                        "advance_invoice_id": allocation.advance_id,
                        "amount_gross": decimal_to_string(take),
                        "kept_gross": decimal_to_string(keep),
                        "released_vat_rows": advance_rows::rows_to_json(&rows_less(&allocation.rows, kept)),
                        "kept_vat_rows": advance_rows::rows_to_json(kept),
                        "by_vat_category": true,
                        "patient_id": context.patient_id,
                        "automatic": true,
                        "trigger": "credit_note",
                    }),
                )
                .await
                .map_err(|error| failed(error, "audit prepayment release"))?;
                room.released_prepayments
                    .push((allocation.advance_id, take));
            }
        }
    }

    let applied = sqlx::query_scalar::<_, Decimal>(
        "SELECT COALESCE(SUM(amount_gross), 0) FROM invoice_prepayment_allocations
         WHERE target_invoice_id = $1",
    )
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| failed(error, "applied prepayment"))?;
    let mut left = applied - remaining.max(Decimal::ZERO);
    if left > Decimal::ZERO {
        if !release_context_set {
            set_release_context(transaction, actor_id)
                .await
                .map_err(|error| failed(error, "release actor"))?;
        }
        let allocations = target_allocations(transaction, invoice_id, true)
            .await
            .map_err(|error| failed(error, "lock prepayment allocations"))?;
        for allocation in allocations.iter().rev() {
            if left <= Decimal::ZERO {
                break;
            }
            let take = allocation.amount.min(left);
            sqlx::query("DELETE FROM invoice_prepayment_allocations WHERE id = $1")
                .bind(allocation.id)
                .execute(&mut **transaction)
                .await
                .map_err(|error| failed(error, "release prepayment allocation"))?;
            let keep = allocation.amount - take;
            if keep > Decimal::ZERO {
                let kept_rows = allocation
                    .stored
                    .then(|| deducted_advance_rows(&allocation.rows, keep));
                advance_rows::insert_allocation(
                    transaction,
                    Uuid::new_v4(),
                    allocation.advance_id,
                    invoice_id,
                    keep,
                    kept_rows.as_deref(),
                    actor_id,
                )
                .await
                .map_err(|error| failed(error, "re-apply prepayment"))?;
            }
            write_invoice_audit_tx(
                transaction,
                actor_id,
                "release_invoice_prepayment",
                invoice_id,
                json!({
                    "allocation_id": allocation.id,
                    "advance_invoice_id": allocation.advance_id,
                    "amount_gross": decimal_to_string(take),
                    "kept_gross": decimal_to_string(keep),
                    "patient_id": context.patient_id,
                    "automatic": true,
                    "trigger": "credit_note",
                }),
            )
            .await
            .map_err(|error| failed(error, "audit prepayment release"))?;
            room.released_prepayments
                .push((allocation.advance_id, take));
            left -= take;
        }
    }

    if !room.released_prepayments.is_empty() {
        recompute_invoice_settlement_status(transaction, invoice_id)
            .await
            .map_err(|error| failed(error, "recompute after prepayment release"))?;
        let after = load_deducted_advances(transaction, invoice_id)
            .await
            .map_err(|error| failed(error, "deducted advances after release"))?;
        room.released_advances = released_advances(&before, &after);
    }
    Ok(())
}

async fn set_release_context(
    transaction: &mut Transaction<'_, Postgres>,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT set_config('gmed.accounting_actor_id', $1, true),
                set_config('gmed.prepayment_release_context', 'correction', true)",
    )
    .bind(actor_id.to_string())
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

fn credited_supplier_costs(
    line_items: &Value,
    credited: &[credit_notes::CreditNoteLine],
) -> Vec<(Uuid, Decimal)> {
    let items = line_items.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut costs = Vec::<(Uuid, Decimal)>::new();
    for line in credited {
        let Some(external_id) = items
            .get(line.invoice_line_index)
            .and_then(|item| item.get("source_external_invoice_id"))
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok())
        else {
            continue;
        };
        match costs.iter_mut().find(|(id, _)| *id == external_id) {
            Some((_, gross)) => *gross += line.gross,
            None => costs.push((external_id, line.gross)),
        }
    }
    costs
}

fn supplier_cost_takes(
    allocations: &[(Uuid, Decimal)],
    credited: &[(Uuid, Decimal)],
    remaining_total: Decimal,
) -> Vec<Decimal> {
    let mut takes = vec![Decimal::ZERO; allocations.len()];
    for (external_id, gross) in credited {
        let mut left = *gross;
        for ((allocation_external, amount), take) in allocations.iter().zip(takes.iter_mut()) {
            if allocation_external == external_id {
                let part = (*amount - *take).min(left);
                *take += part;
                left -= part;
            }
        }
    }
    let allocated = allocations
        .iter()
        .map(|(_, amount)| *amount)
        .sum::<Decimal>();
    let mut left = allocated - takes.iter().sum::<Decimal>() - remaining_total.max(Decimal::ZERO);
    for ((_, amount), take) in allocations.iter().zip(takes.iter_mut()) {
        if left <= Decimal::ZERO {
            break;
        }
        let part = (*amount - *take).min(left);
        *take += part;
        left -= part;
    }
    takes
}

pub(super) async fn close_advance_rest<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let (patient_id, order_id) = match sqlx::query(
        "SELECT patient_id, order_id FROM invoices WHERE id = $1 AND invoice_type = 'advance'",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => (
            row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            row.try_get::<Option<Uuid>, _>("order_id")
                .unwrap_or_default(),
        ),
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => return failed_response(error, invoice_id, "load advance"),
    };
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return response;
    }
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => return failed_response(error, invoice_id, "begin"),
    };
    if let Some(order_id) = order_id
        && let Err(error) = advance_rows::lock_order_advances(&mut transaction, order_id).await
    {
        return failed_response(error, invoice_id, "lock order advances");
    }
    let settling = match settling_final_invoice(&mut transaction, invoice_id).await {
        Ok(Some(value)) => value,
        Ok(None) => {
            return coded_err(
                StatusCode::CONFLICT,
                "advance_not_settled_by_final_invoice",
                "No released final invoice settles this advance invoice yet",
                json!({}),
            );
        }
        Err(error) => return failed_response(error, invoice_id, "settling final"),
    };
    let mut issued = match close_advance_rest_tx(
        &mut transaction,
        invoice_id,
        &settling.invoice_number,
        auth.user_id,
        AdvanceRest::Unused,
        None,
        None,
        &deps,
    )
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => {
            return coded_err(
                StatusCode::CONFLICT,
                "advance_rest_already_closed",
                "The advance invoice has no open rest",
                json!({}),
            );
        }
        Err(response) => return response,
    };
    if let Err(error) = transaction.commit().await {
        issued.discard_document(&deps).await;
        return failed_response(error, invoice_id, "commit");
    }
    issued.publish(&state, auth.user_id).await;
    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => (
            StatusCode::CREATED,
            Json(json!({
                "credit_note_transaction_id": issued.id,
                "document_number": issued.document_number,
                "amount_gross": decimal_to_string(issued.gross),
                "invoice": invoice,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invoices::document::VatGroupKind;

    fn row(kind: VatGroupKind, rate: &str, vat: &str, gross: &str) -> VatBreakdownRow {
        let (vat, gross) = (
            vat.parse::<Decimal>().unwrap(),
            gross.parse::<Decimal>().unwrap(),
        );
        VatBreakdownRow {
            kind,
            rate: rate.parse().unwrap(),
            net: gross - vat,
            vat,
            gross,
        }
    }

    #[test]
    fn a_credit_note_removing_a_category_releases_its_deduction() {
        let billed = vec![row(VatGroupKind::ZeroRated, "0", "0", "1000")];
        let allocation = vec![
            row(VatGroupKind::Taxed, "19", "36.33", "227.53"),
            row(VatGroupKind::ZeroRated, "0", "0", "272.47"),
        ];
        let kept = kept_allocation_rows(&billed, &[(true, allocation.clone())]);
        let kept = kept[0].clone().expect("changed");
        assert_eq!(kept, vec![row(VatGroupKind::ZeroRated, "0", "0", "272.47")]);
        assert_eq!(
            rows_less(&allocation, &kept),
            vec![row(VatGroupKind::Taxed, "19", "36.33", "227.53")]
        );
    }

    #[test]
    fn the_newest_allocation_gives_way_within_a_category() {
        let billed = vec![row(VatGroupKind::Taxed, "19", "19.00", "119.00")];
        let older = vec![row(VatGroupKind::Taxed, "19", "15.97", "100.00")];
        let newer = vec![row(VatGroupKind::Taxed, "19", "15.97", "100.00")];
        let kept = kept_allocation_rows(&billed, &[(true, older), (true, newer)]);
        assert!(kept[0].is_none(), "the older allocation fits");
        let newer_kept = kept[1].clone().expect("changed");
        assert_eq!(newer_kept[0].gross, Decimal::new(1900, 2));
        assert!(newer_kept[0].vat <= Decimal::new(303, 2), "{newer_kept:?}");
        let kept = kept_allocation_rows(
            &[row(VatGroupKind::Taxed, "19", "38.00", "238.00")],
            &[(
                true,
                vec![row(VatGroupKind::Taxed, "19", "15.97", "100.00")],
            )],
        );
        assert!(kept[0].is_none());
    }

    #[test]
    fn released_advances_are_the_difference_per_advance() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
        let advance = |number: &str, rows| DeductedAdvance {
            invoice_number: number.to_string(),
            issue_date: date,
            rows,
        };
        let before = vec![
            advance(
                "A-1",
                vec![
                    row(VatGroupKind::Taxed, "19", "36.33", "227.53"),
                    row(VatGroupKind::ZeroRated, "0", "0", "272.47"),
                ],
            ),
            advance("A-2", vec![row(VatGroupKind::ZeroRated, "0", "0", "100")]),
        ];
        let after = vec![
            advance(
                "A-1",
                vec![row(VatGroupKind::ZeroRated, "0", "0", "272.47")],
            ),
            advance("A-2", vec![row(VatGroupKind::ZeroRated, "0", "0", "100")]),
        ];
        assert_eq!(
            released_advances(&before, &after),
            vec![advance(
                "A-1",
                vec![row(VatGroupKind::Taxed, "19", "36.33", "227.53")]
            )]
        );
        assert_eq!(released_advances(&before, &[]), before);
    }

    #[test]
    fn the_rest_of_an_advance_is_what_no_settlement_invoice_uses() {
        let dec = |value: i64| Decimal::from(value);
        assert_eq!(advance_rest(dec(1000), dec(0), dec(600)), dec(400));
        assert_eq!(
            AdvanceRest::Unpaid.amount(dec(1000), dec(0), dec(600), dec(600)),
            dec(400)
        );
        let kept = Decimal::new(28560, 2);
        assert_eq!(
            AdvanceRest::Unused.amount(dec(300), dec(0), dec(300), kept),
            Decimal::new(1440, 2)
        );
        assert_eq!(
            AdvanceRest::Unpaid.amount(dec(300), dec(0), dec(300), kept),
            dec(0)
        );
        assert_eq!(
            AdvanceRest::Unpaid.amount(dec(700), dec(0), dec(700), dec(29)),
            dec(0)
        );
        assert_eq!(advance_rest(dec(300), dec(100), dec(200)), dec(0));
        assert_eq!(advance_rest(dec(300), dec(150), dec(200)), dec(0));
    }

    #[test]
    fn a_credited_supplier_line_unbills_its_cost_and_the_total_caps_the_rest() {
        let dec = |value: i64| Decimal::from(value);
        let hotel = Uuid::from_u128(1);
        let clinic = Uuid::from_u128(2);
        assert_eq!(
            supplier_cost_takes(&[(hotel, dec(100))], &[(hotel, dec(100))], dec(500)),
            vec![dec(100)]
        );
        assert_eq!(
            supplier_cost_takes(
                &[(clinic, dec(50)), (hotel, dec(80))],
                &[(hotel, dec(100))],
                dec(500)
            ),
            vec![dec(0), dec(80)]
        );
        assert_eq!(
            supplier_cost_takes(&[(clinic, dec(20)), (hotel, dec(100))], &[], dec(30)),
            vec![dec(20), dec(70)]
        );
        assert_eq!(
            supplier_cost_takes(
                &[(clinic, dec(50)), (hotel, dec(100))],
                &[(hotel, dec(100))],
                dec(20)
            ),
            vec![dec(30), dec(100)]
        );
    }

    #[test]
    fn only_lines_naming_a_supplier_invoice_count_as_credited_costs() {
        let hotel = Uuid::from_u128(1);
        let lines = json!([
            { "description": "Service" },
            { "description": "Hotel", "source_external_invoice_id": hotel.to_string() },
        ]);
        let credited = |index: usize, gross: i64| credit_notes::CreditNoteLine {
            invoice_line_index: index,
            description: String::new(),
            quantity: None,
            unit_price: None,
            vat_rate: Decimal::ZERO,
            is_cost_passthrough: false,
            discount_percent: Decimal::ZERO,
            net: Decimal::from(gross),
            vat: Decimal::ZERO,
            gross: Decimal::from(gross),
        };
        assert_eq!(
            credited_supplier_costs(&lines, &[credited(0, 500), credited(1, 40)]),
            vec![(hotel, Decimal::from(40))]
        );
    }
}
