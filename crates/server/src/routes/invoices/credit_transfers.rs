//! Moving a patient's credit balance to another invoice.
//!
//! A credit balance arises when the patient paid more than an invoice asks
//! for after credit notes and applied advances (an overpayment, or a credit
//! note issued after payment). Billing either refunds it (the refund journal)
//! or moves it to another open invoice of the same patient, currency and
//! invoice recipient person (never another person's, 2026-11-12). A
//! move is a `credit_transfer` refund leg on the source invoice and a
//! `credit_transfer` payment leg on the target, written in one transaction
//! and linked in `invoice_credit_transfers`, so every balance, status, ledger
//! and accounting consumer sees ordinary journal rows. The legs are reversed
//! together only.

use axum::{
    Json,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::{
    InvoicePaymentContext, JsonBody, MoneyInput, can_manage_invoice_finance, coded_err,
    decimal_to_string, ensure_invoice_access, err, insert_invoice_payment_accounting_entries,
    insert_invoice_refund_accounting_entries, invoice_balance_due, load_invoice_detail,
    normalize_optional, parse_optional_date, read_json_body, recompute_invoice_settlement_status,
    run_paid_invoice_follow_up, write_invoice_audit_tx,
};
use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::state::AppState;

pub(crate) const CREDIT_TRANSFER_METHOD: &str = "credit_transfer";

#[derive(Deserialize)]
pub(crate) struct CreateCreditTransferRequest {
    request_id: Uuid,
    target_invoice_id: Uuid,
    amount_gross: MoneyInput,
    transferred_on: Option<String>,
    note: Option<String>,
    // `confirm_recipient_mismatch` is gone: credit never moves to another
    // person's invoice (owner decision 2026-11-12); serde ignores the field.
}

#[derive(Deserialize)]
pub(crate) struct ReverseCreditTransferRequest {
    reason: String,
    reversed_on: Option<String>,
}

/// Payment context and balances of an invoice locked by the caller.
pub(crate) struct LockedInvoice {
    pub context: InvoicePaymentContext,
    pub invoice_type: String,
    pub status: String,
    pub paid_amount: Decimal,
}

impl LockedInvoice {
    /// What the patient still owes on the invoice.
    pub fn balance_due(&self) -> Decimal {
        invoice_balance_due(
            &self.status,
            self.context.total_gross,
            self.context.credited_amount,
            self.paid_amount,
            self.context.prepayment_applied_amount,
        )
    }

    /// Cash beyond what the invoice asks for: the patient's credit balance.
    pub fn refundable_credit(&self) -> Decimal {
        (self.paid_amount
            - (self.context.total_gross
                - self.context.credited_amount
                - self.context.prepayment_applied_amount)
                .max(Decimal::ZERO))
        .max(Decimal::ZERO)
    }
}

/// Loads the payment context of an invoice the caller has locked.
pub(crate) async fn load_locked_invoice(
    transaction: &mut Transaction<'_, Postgres>,
    invoice_id: Uuid,
) -> Result<Option<LockedInvoice>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.invoice_type, invoice.status, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.paid_amount, invoice.line_items, invoice.currency
           FROM invoices invoice
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut **transaction)
    .await?
    else {
        return Ok(None);
    };
    let status = row.try_get::<String, _>("status")?;
    let invoice_type = row.try_get::<String, _>("invoice_type")?;
    Ok(Some(LockedInvoice {
        context: InvoicePaymentContext {
            invoice_id,
            order_id: row.try_get("order_id")?,
            patient_id: row.try_get("patient_id")?,
            invoice_number: row
                .try_get::<Option<String>, _>("invoice_number")?
                .unwrap_or_default(),
            invoice_status: status.clone(),
            total_vat: row.try_get("total_vat")?,
            total_gross: row.try_get("total_gross")?,
            credited_amount: row.try_get("credited_amount")?,
            prepayment_applied_amount: row.try_get("prepayment_applied_amount")?,
            currency: row.try_get("currency")?,
            line_items: row
                .try_get::<Value, _>("line_items")
                .unwrap_or_else(|_| json!([])),
        },
        invoice_type,
        status,
        paid_amount: row.try_get("paid_amount")?,
    }))
}

/// Transfers in and out of an invoice, newest first.
pub(crate) async fn load_invoice_credit_transfers(
    state: &AppState,
    invoice_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT transfer.id, transfer.source_invoice_id, transfer.target_invoice_id,
                  transfer.amount_gross, transfer.currency, transfer.transferred_on,
                  transfer.note, transfer.created_at, transfer.final_release_invoice_id,
                  source.invoice_number AS source_invoice_number,
                  target.invoice_number AS target_invoice_number,
                  creator.name AS created_by_name,
                  EXISTS (
                      SELECT 1 FROM invoice_payment_transactions reversal
                      WHERE reversal.reverses_transaction_id = transfer.target_payment_transaction_id
                        AND reversal.transaction_type = 'reversal'
                  ) AS is_reversed
           FROM invoice_credit_transfers transfer
           JOIN invoices source ON source.id = transfer.source_invoice_id
           JOIN invoices target ON target.id = transfer.target_invoice_id
           JOIN users creator ON creator.id = transfer.created_by
           WHERE transfer.source_invoice_id = $1 OR transfer.target_invoice_id = $1
           ORDER BY transfer.transferred_on DESC, transfer.created_at DESC, transfer.id DESC"#,
    )
    .bind(invoice_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let source_id = row.try_get::<Uuid, _>("source_invoice_id").unwrap_or_default();
            let outgoing = source_id == invoice_id;
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "direction": if outgoing { "out" } else { "in" },
                "source_invoice_id": source_id,
                "source_invoice_number": row.try_get::<String, _>("source_invoice_number").unwrap_or_default(),
                "target_invoice_id": row.try_get::<Uuid, _>("target_invoice_id").unwrap_or_default(),
                "target_invoice_number": row.try_get::<String, _>("target_invoice_number").unwrap_or_default(),
                "amount_gross": decimal_to_string(row.try_get::<Decimal, _>("amount_gross").unwrap_or(Decimal::ZERO)),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
                "transferred_on": row.try_get::<NaiveDate, _>("transferred_on").map(|value| value.to_string()).unwrap_or_default(),
                "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
                "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "is_reversed": row.try_get::<bool, _>("is_reversed").unwrap_or(false),
                "final_release_invoice_id": row.try_get::<Option<Uuid>, _>("final_release_invoice_id").unwrap_or_default(),
            })
        })
        .collect())
}

/// The recipient (JSON) of the invoice aliased `alias`: the snapshot taken at
/// release, else the recipient its payer fields resolve to.
fn recipient_value(alias: &str) -> String {
    format!(
        "COALESCE({alias}.recipient_snapshot, invoice_recipient_resolve(
            {alias}.patient_id, {alias}.payer_patient_id, {alias}.payer_patient_relation_id,
            {alias}.payer_contact_name, {alias}.payer_contact_email,
            {alias}.payer_address_street, {alias}.payer_address_zip, {alias}.payer_address_city,
            {alias}.payer_address_country, {alias}.payer_address_supplement,
            {alias}.recipient_provider_id, {alias}.recipient_provider_doctor_id,
            {alias}.recipient_entity_type, {alias}.recipient_entity_id,
            {alias}.payer_vat_id, {alias}.payer_tax_number, {alias}.payer_buyer_reference))"
    )
}

/// Open invoices of the same patient (or same counterparty recipient), currency
/// and invoice recipient person a credit balance can settle, each with its
/// recipient. Invoices of another recipient are left out: credit never moves
/// to another person (owner decision 2026-11-12).
pub(crate) async fn load_credit_transfer_targets(
    state: &AppState,
    invoice_id: Uuid,
    patient_id: Option<Uuid>,
    currency: &str,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT invoice.id, invoice.invoice_number, invoice.invoice_type, invoice.status,
                  invoice.issued_at, invoice.total_gross, invoice.credited_amount,
                  invoice.paid_amount, invoice.prepayment_applied_amount,
                  orders.order_number,
                  ({recipient}) ->> 'name' AS recipient_name,
                  CASE
                      WHEN invoice.patient_id IS NULL THEN
                          NULLIF(btrim(COALESCE(invoice_recipient_identity(invoice.recipient_snapshot), '')), '') IS NOT NULL
                          AND invoice_recipient_identity(invoice.recipient_snapshot)
                              = (
                                  SELECT invoice_recipient_identity(source.recipient_snapshot)
                                  FROM invoices source
                                  WHERE source.id = $2
                              )
                      ELSE
                          invoice_recipient_identity(invoice.recipient_snapshot)
                              IS NOT DISTINCT FROM (
                                  SELECT invoice_recipient_identity(source.recipient_snapshot)
                                  FROM invoices source
                                  WHERE source.id = $2
                              )
                  END AS same_recipient,
                  invoice.payer_role AS payer_role,
                  (SELECT ({source_recipient}) ->> 'name'
                   FROM invoices source WHERE source.id = $2) AS source_recipient_name,
                  (SELECT source.payer_role
                   FROM invoices source WHERE source.id = $2) AS source_payer_role
           FROM invoices invoice
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE invoice.patient_id IS NOT DISTINCT FROM $1
             AND invoice.id <> $2
             AND UPPER(invoice.currency) = UPPER($3)
             AND invoice.status NOT IN ('draft', 'cancelled')
             AND invoice.total_gross - invoice.credited_amount
                 - invoice.paid_amount - invoice.prepayment_applied_amount > 0
           ORDER BY invoice.issued_at, invoice.id"#,
        recipient = recipient_value("invoice"),
        source_recipient = recipient_value("source"),
    )))
    .bind(patient_id)
    .bind(invoice_id)
    .bind(currency)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let status = row.try_get::<String, _>("status").unwrap_or_default();
            let balance = invoice_balance_due(
                &status,
                row.try_get("total_gross").unwrap_or(Decimal::ZERO),
                row.try_get("credited_amount").unwrap_or(Decimal::ZERO),
                row.try_get("paid_amount").unwrap_or(Decimal::ZERO),
                row.try_get("prepayment_applied_amount")
                    .unwrap_or(Decimal::ZERO),
            );
            let recipient_name = row
                .try_get::<Option<String>, _>("recipient_name")
                .unwrap_or_default();
            let source_recipient_name = row
                .try_get::<Option<String>, _>("source_recipient_name")
                .unwrap_or_default();
            let source_payer_role = row
                .try_get::<Option<String>, _>("source_payer_role")
                .unwrap_or_default();
            let payer_role = row
                .try_get::<Option<String>, _>("payer_role")
                .unwrap_or_default();
            // The same person at another address is the same recipient, as at
            // the release of a final invoice (QA D R-02).
            let same_recipient = row.try_get::<bool, _>("same_recipient").unwrap_or(false)
                || super::payer::advance_names_same_person(
                    source_recipient_name.as_deref(),
                    source_payer_role.as_deref(),
                    recipient_name.as_deref().unwrap_or_default(),
                    payer_role.as_deref(),
                );
            json!({
                "invoice_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
                "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                "balance_due": decimal_to_string(balance),
                "recipient_name": recipient_name,
                "same_recipient": same_recipient,
            })
        })
        // Another person's invoice is no target (owner decision 2026-11-12).
        .filter(|target| target["same_recipient"] == true)
        .collect())
}

fn transfer_date(value: Option<&str>) -> Result<NaiveDate, &'static str> {
    match parse_optional_date(value) {
        Ok(Some(date)) if date <= crate::app_time::today() => Ok(date),
        Ok(None) => Ok(crate::app_time::today()),
        _ => Err("Invalid transfer date"),
    }
}

/// Locks both invoices' order advances (in deterministic order) and then both
/// invoices in id order so concurrent transfers and advance applications cannot
/// deadlock.
async fn lock_pair(
    transaction: &mut Transaction<'_, Postgres>,
    first: Uuid,
    second: Uuid,
) -> Result<(), sqlx::Error> {
    let order_ids = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT DISTINCT order_id
           FROM invoices
           WHERE (id = $1 OR id = $2) AND order_id IS NOT NULL
           ORDER BY order_id"#,
    )
    .bind(first)
    .bind(second)
    .fetch_all(&mut **transaction)
    .await?;
    for order_id in order_ids {
        super::advance_rows::lock_order_advances(transaction, order_id).await?;
    }
    sqlx::query("SELECT id FROM invoices WHERE id = $1 OR id = $2 ORDER BY id FOR UPDATE")
        .bind(first)
        .bind(second)
        .execute(&mut **transaction)
        .await
        .map(|_| ())
}

pub(crate) async fn create_credit_transfer(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateCreditTransferRequest>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to transfer credit";
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(raw_amount_gross) = body.amount_gross.parse_decimal() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid transfer amount");
    };
    if raw_amount_gross != raw_amount_gross.round_cents() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Transfer amount must have at most two decimal places",
        );
    }
    let amount_gross = raw_amount_gross.round_cents();
    if amount_gross <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Transfer amount must be greater than zero",
        );
    }
    if body.target_invoice_id == invoice_id {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Credit can only be moved to another invoice",
        );
    }
    let transferred_on = match transfer_date(body.transferred_on.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let note = normalize_optional(body.note.as_deref());

    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load credit transfer access");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Err(response) = ensure_invoice_access(&state, &auth, patient_id).await {
        return response;
    }

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "begin credit transfer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Err(error) = lock_pair(&mut transaction, invoice_id, body.target_invoice_id).await {
        tracing::error!(%error, %invoice_id, "lock credit transfer invoices");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    match sqlx::query(
        r#"SELECT id, target_invoice_id, amount_gross
           FROM invoice_credit_transfers
           WHERE source_invoice_id = $1 AND request_id = $2"#,
    )
    .bind(invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(existing)) => {
            let same = existing
                .try_get::<Uuid, _>("target_invoice_id")
                .is_ok_and(|value| value == body.target_invoice_id)
                && existing
                    .try_get::<Decimal, _>("amount_gross")
                    .is_ok_and(|value| value == amount_gross);
            if !same {
                return err(
                    StatusCode::CONFLICT,
                    "request_id was already used for another credit transfer",
                );
            }
            let transfer_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
            drop(transaction);
            return match load_invoice_detail(&state, invoice_id, &auth).await {
                Ok(Some(invoice)) => Json(json!({
                    "credit_transfer_id": transfer_id,
                    "invoice": invoice,
                    "idempotent_replay": true,
                }))
                .into_response(),
                Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                Err(response) => response,
            };
        }
        Ok(None) => {}
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load credit transfer idempotency key");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }

    let (source, target) = match (
        load_locked_invoice(&mut transaction, invoice_id).await,
        load_locked_invoice(&mut transaction, body.target_invoice_id).await,
    ) {
        (Ok(Some(source)), Ok(Some(target))) => (source, target),
        (Ok(_), Ok(_)) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        (Err(error), _) | (_, Err(error)) => {
            tracing::error!(%error, %invoice_id, "load credit transfer invoices");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if source.context.patient_id != target.context.patient_id
        || !source
            .context
            .currency
            .eq_ignore_ascii_case(&target.context.currency)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Credit can only be moved between invoices of the same patient and currency",
        );
    }
    if [&source.status, &target.status]
        .iter()
        .any(|status| matches!(status.as_str(), "draft" | "cancelled"))
    {
        return err(
            StatusCode::CONFLICT,
            "Credit transfers require released invoices",
        );
    }
    // Credit belongs to whoever paid it: it moves only between invoices of the
    // same patient and the same invoice recipient person, also when its
    // invoice belongs to a cancelled order (owner decision 2026-11-12, QA
    // L12; before, billing could confirm a move to another recipient).
    let recipients = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT CASE
                      WHEN source.patient_id IS NULL THEN
                          NULLIF(btrim(COALESCE(invoice_recipient_identity(source.recipient_snapshot), '')), '') IS NOT NULL
                          AND invoice_recipient_identity(source.recipient_snapshot)
                              = invoice_recipient_identity(target.recipient_snapshot)
                      ELSE
                          invoice_recipient_identity(source.recipient_snapshot)
                              IS NOT DISTINCT FROM invoice_recipient_identity(target.recipient_snapshot)
                  END AS same_recipient,
                  ({source}) ->> 'name' AS source_recipient_name,
                  ({target}) ->> 'name' AS target_recipient_name,
                  source.payer_role AS source_payer_role,
                  target.payer_role AS target_payer_role
           FROM invoices source, invoices target
           WHERE source.id = $1 AND target.id = $2"#,
        source = recipient_value("source"),
        target = recipient_value("target"),
    )))
    .bind(invoice_id)
    .bind(body.target_invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "compare credit transfer recipients");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    // The patient and the patient's own name at another invoice address are
    // one recipient, as at the release of a final invoice (QA D R-02).
    // Counterparty invoices require exact matching recipient identity.
    let same_recipient = recipients
        .try_get::<bool, _>("same_recipient")
        .unwrap_or(false)
        || (source.context.patient_id.is_some()
            && super::payer::advance_names_same_person(
                recipients
                    .try_get::<Option<String>, _>("source_recipient_name")
                    .unwrap_or_default()
                    .as_deref(),
                recipients
                    .try_get::<Option<String>, _>("source_payer_role")
                    .unwrap_or_default()
                    .as_deref(),
                recipients
                    .try_get::<Option<String>, _>("target_recipient_name")
                    .unwrap_or_default()
                    .as_deref()
                    .unwrap_or_default(),
                recipients
                    .try_get::<Option<String>, _>("target_payer_role")
                    .unwrap_or_default()
                    .as_deref(),
            ));
    if !same_recipient {
        // Both recipients, so the refusal names whose credit it is (QA D3-04).
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "credit_transfer_other_person",
            "Credit can only be moved to an invoice of the same patient and the same invoice recipient",
            json!({
                "source_invoice_number": source.context.invoice_number,
                "source_recipient_name": recipients
                    .try_get::<Option<String>, _>("source_recipient_name")
                    .unwrap_or_default(),
                "target_invoice_number": target.context.invoice_number,
                "target_recipient_name": recipients
                    .try_get::<Option<String>, _>("target_recipient_name")
                    .unwrap_or_default(),
                "amount_gross": decimal_to_string(amount_gross),
                "currency": source.context.currency.to_uppercase(),
            }),
        );
    }
    if amount_gross > source.refundable_credit() {
        return err(
            StatusCode::CONFLICT,
            "Transfer exceeds the credit balance of the invoice",
        );
    }
    if amount_gross > target.balance_due() {
        return err(
            StatusCode::CONFLICT,
            "Transfer exceeds the open balance of the target invoice",
        );
    }

    let legs = match transfer_credit_tx(
        &mut transaction,
        &TransferRequest {
            request_id: body.request_id,
            amount_gross,
            transferred_on,
            note: note.clone(),
            actor_id: auth.user_id,
            final_release_invoice_id: None,
        },
        &source,
        &target,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (transfer_id, payment_id, payload, applied_advances) = (
        legs.transfer_id,
        legs.payment_id,
        legs.payload,
        legs.applied_advances,
    );
    if let Err(error) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &error,
            )
        {
            return response;
        }
        tracing::error!(%error, %invoice_id, "commit credit transfer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    run_paid_invoice_follow_up(&state, &auth, body.target_invoice_id, payment_id).await;
    super::advance_application::follow_up_applied_advances(
        &state,
        &auth,
        "credit_transferred_in",
        &applied_advances,
    )
    .await;
    for (id, event) in [
        (invoice_id, "invoice.credit_transferred_out"),
        (body.target_invoice_id, "invoice.credit_transferred_in"),
    ] {
        crate::realtime::publish_invoice_event(
            &state,
            Some(auth.user_id),
            event,
            id,
            payload.clone(),
        )
        .await;
    }

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => (
            StatusCode::CREATED,
            Json(json!({
                "credit_transfer_id": transfer_id,
                "invoice": invoice,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

pub(crate) async fn reverse_credit_transfer(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((invoice_id, transfer_id)): Path<(Uuid, Uuid)>,
    body: JsonBody<ReverseCreditTransferRequest>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to reverse credit transfer";
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Some(reason) = normalize_optional(Some(body.reason.as_str())) else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal reason is required",
        );
    };
    let reversed_on = match transfer_date(body.reversed_on.as_deref()) {
        Ok(value) => value,
        Err(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid reversal date"),
    };
    let mut conn = match state.db.acquire().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %transfer_id, "load credit transfer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let transfer_row = match load_stored_transfer(&mut conn, transfer_id).await {
        Ok(Some(row)) if row.source_id == invoice_id || row.target_id == invoice_id => row,
        Ok(_) => return err(StatusCode::NOT_FOUND, "Credit transfer not found"),
        Err(error) => {
            tracing::error!(%error, %transfer_id, "load credit transfer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    drop(conn);
    if let Err(response) = ensure_invoice_access(&state, &auth, transfer_row.patient_id).await {
        return response;
    }
    let (source_id, target_id) = (transfer_row.source_id, transfer_row.target_id);
    if reversed_on < transfer_row.transferred_on {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal date cannot precede the transfer",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %transfer_id, "begin credit transfer reversal");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let reversed = match reverse_credit_transfer_tx(
        &mut transaction,
        &transfer_row,
        &reason,
        reversed_on,
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let payload = reversed;
    if let Err(error) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &error,
            )
        {
            return response;
        }
        tracing::error!(%error, %transfer_id, "commit credit transfer reversal");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    for id in [source_id, target_id] {
        crate::realtime::publish_invoice_event(
            &state,
            Some(auth.user_id),
            "invoice.credit_transfer_reversed",
            id,
            payload.clone(),
        )
        .await;
    }

    match load_invoice_detail(&state, invoice_id, &auth).await {
        Ok(Some(invoice)) => Json(json!({
            "credit_transfer_id": transfer_id,
            "invoice": invoice,
        }))
        .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

/// A credit transfer to write: amount, day and who moves it.
pub(crate) struct TransferRequest {
    pub request_id: Uuid,
    pub amount_gross: Decimal,
    pub transferred_on: NaiveDate,
    pub note: Option<String>,
    pub actor_id: Uuid,
    /// The final invoice whose release moves an advance's unused rest onto
    /// itself (owner 2026-11-17); its Storno reverses the transfer.
    pub final_release_invoice_id: Option<Uuid>,
}

/// The rows a credit transfer wrote.
pub(crate) struct TransferLegs {
    pub transfer_id: Uuid,
    pub payment_id: Uuid,
    pub payload: Value,
    pub applied_advances: Vec<super::advance_application::AppliedAdvance>,
}

/// Writes both legs of a credit transfer from `source` to `target` (locked
/// by the caller, checks done), books them, links them and audits both
/// invoices, inside the caller's transaction.
pub(crate) async fn transfer_credit_tx(
    transaction: &mut Transaction<'_, Postgres>,
    request: &TransferRequest,
    source: &LockedInvoice,
    target: &LockedInvoice,
) -> Result<TransferLegs, axum::response::Response> {
    const FAILED: &str = "Failed to transfer credit";
    let refund_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_refund_transactions (
                invoice_id, transaction_type, request_id, amount_gross,
                payment_method, payment_reference, refunded_on, reason, note, created_by
           ) VALUES ($1, 'refund', $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id"#,
    )
    .bind(source.context.invoice_id)
    .bind(request.request_id)
    .bind(request.amount_gross)
    .bind(CREDIT_TRANSFER_METHOD)
    .bind(&target.context.invoice_number)
    .bind(request.transferred_on)
    .bind(format!(
        "Credit applied to invoice {}",
        target.context.invoice_number
    ))
    .bind(request.note.clone())
    .bind(request.actor_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(value) => value,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            tracing::warn!(error = %db_error, invoice_id = %source.context.invoice_id, "credit transfer refund leg refused");
            return Err(err(
                StatusCode::CONFLICT,
                "The credit balance changed or the date precedes the latest movement; reload and try again",
            ));
        }
        Err(error) => {
            tracing::error!(%error, invoice_id = %source.context.invoice_id, "insert credit transfer refund leg");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    };
    if let Err(error) = insert_invoice_refund_accounting_entries(
        transaction,
        &source.context,
        refund_id,
        "refund",
        request.amount_gross,
        CREDIT_TRANSFER_METHOD,
        Some(target.context.invoice_number.as_str()),
        request.transferred_on,
        request.actor_id,
    )
    .await
    {
        tracing::error!(%error, invoice_id = %source.context.invoice_id, "book credit transfer refund leg");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
    }
    let payment_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, request_id, amount_gross, payment_method,
                payment_reference, received_on, note, created_by
           ) VALUES ($1, 'payment', $2, $3, $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(target.context.invoice_id)
    .bind(request.request_id)
    .bind(request.amount_gross)
    .bind(CREDIT_TRANSFER_METHOD)
    .bind(&source.context.invoice_number)
    .bind(request.transferred_on)
    .bind(format!(
        "Credit from invoice {}",
        source.context.invoice_number
    ))
    .bind(request.actor_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(value) => value,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return Err(err(
                StatusCode::CONFLICT,
                "The target invoice changed; reload and try again",
            ));
        }
        Err(error) => {
            tracing::error!(%error, invoice_id = %source.context.invoice_id, "insert credit transfer payment leg");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    };
    if let Err(error) = insert_invoice_payment_accounting_entries(
        transaction,
        &target.context,
        payment_id,
        "payment",
        request.amount_gross,
        CREDIT_TRANSFER_METHOD,
        Some(source.context.invoice_number.as_str()),
        request.transferred_on,
        request.actor_id,
    )
    .await
    {
        tracing::error!(%error, invoice_id = %source.context.invoice_id, "book credit transfer payment leg");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
    }
    let transfer_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_credit_transfers (
                request_id, source_invoice_id, target_invoice_id, amount_gross, currency,
                transferred_on, source_refund_transaction_id, target_payment_transaction_id,
                note, created_by, final_release_invoice_id
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
           RETURNING id"#,
    )
    .bind(request.request_id)
    .bind(source.context.invoice_id)
    .bind(target.context.invoice_id)
    .bind(request.amount_gross)
    .bind(source.context.currency.to_uppercase())
    .bind(request.transferred_on)
    .bind(refund_id)
    .bind(payment_id)
    .bind(request.note.clone())
    .bind(request.actor_id)
    .bind(request.final_release_invoice_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, invoice_id = %source.context.invoice_id, "insert credit transfer");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    };
    for id in [source.context.invoice_id, target.context.invoice_id] {
        if let Err(error) = recompute_invoice_settlement_status(transaction, id).await {
            tracing::error!(%error, invoice_id = %id, "recompute invoice after credit transfer");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    }
    let applied_advances = if target.invoice_type == "advance" {
        match super::apply_advances_to_open_final_invoices(
            transaction,
            target.context.invoice_id,
            request.actor_id,
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(%error, invoice_id = %target.context.invoice_id, "apply advance after credit transfer");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
            }
        }
    } else {
        Vec::new()
    };
    let payload = json!({
        "credit_transfer_id": transfer_id,
        "request_id": request.request_id,
        "source_invoice_id": source.context.invoice_id,
        "source_invoice_number": source.context.invoice_number,
        "target_invoice_id": target.context.invoice_id,
        "target_invoice_number": target.context.invoice_number,
        "refund_transaction_id": refund_id,
        "payment_transaction_id": payment_id,
        "amount_gross": decimal_to_string(request.amount_gross),
        "currency": source.context.currency,
        "transferred_on": request.transferred_on.to_string(),
        "patient_id": source.context.patient_id,
    });
    // Both legs are audited in the transfer's transaction.
    for (id, action) in [
        (source.context.invoice_id, "credit_transferred_out"),
        (target.context.invoice_id, "credit_transferred_in"),
    ] {
        if let Err(error) =
            write_invoice_audit_tx(transaction, request.actor_id, action, id, payload.clone()).await
        {
            tracing::error!(%error, invoice_id = %source.context.invoice_id, "audit credit transfer");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    }
    if let Err(error) = super::advance_application::audit_applied_advances_tx(
        transaction,
        request.actor_id,
        "credit_transferred_in",
        &applied_advances,
    )
    .await
    {
        tracing::error!(%error, invoice_id = %target.context.invoice_id, "audit applied advances after credit transfer");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
    }
    Ok(TransferLegs {
        transfer_id,
        payment_id,
        payload,
        applied_advances,
    })
}

/// A credit transfer as stored, for its reversal.
pub(crate) struct StoredTransfer {
    pub id: Uuid,
    pub source_id: Uuid,
    pub target_id: Uuid,
    pub amount_gross: Decimal,
    pub transferred_on: NaiveDate,
    pub refund_id: Uuid,
    pub payment_id: Uuid,
    pub patient_id: Option<Uuid>,
}

pub(crate) async fn load_stored_transfer(
    conn: &mut sqlx::PgConnection,
    transfer_id: Uuid,
) -> Result<Option<StoredTransfer>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT transfer.id, transfer.source_invoice_id, transfer.target_invoice_id,
                  transfer.amount_gross, transfer.transferred_on,
                  transfer.source_refund_transaction_id,
                  transfer.target_payment_transaction_id, source.patient_id
           FROM invoice_credit_transfers transfer
           JOIN invoices source ON source.id = transfer.source_invoice_id
           WHERE transfer.id = $1"#,
    )
    .bind(transfer_id)
    .fetch_optional(conn)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(StoredTransfer {
        id: row.try_get("id")?,
        source_id: row.try_get("source_invoice_id")?,
        target_id: row.try_get("target_invoice_id")?,
        amount_gross: row.try_get("amount_gross")?,
        transferred_on: row.try_get("transferred_on")?,
        refund_id: row.try_get("source_refund_transaction_id")?,
        payment_id: row.try_get("target_payment_transaction_id")?,
        patient_id: row.try_get("patient_id")?,
    }))
}

/// Reverses both legs of a credit transfer inside the caller's transaction:
/// locks both invoices, refuses when the moved credit is no longer on the
/// target, books, recomputes and audits. Returns the audit payload.
pub(crate) async fn reverse_credit_transfer_tx(
    transaction: &mut Transaction<'_, Postgres>,
    transfer: &StoredTransfer,
    reason: &str,
    reversed_on: NaiveDate,
    actor_id: Uuid,
) -> Result<Value, axum::response::Response> {
    const FAILED: &str = "Failed to reverse credit transfer";
    if let Err(error) = lock_pair(transaction, transfer.source_id, transfer.target_id).await {
        tracing::error!(%error, transfer_id = %transfer.id, "lock credit transfer reversal");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
    }
    match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM invoice_payment_transactions
               WHERE reverses_transaction_id = $1 AND transaction_type = 'reversal'
           )"#,
    )
    .bind(transfer.payment_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(false) => {}
        Ok(true) => {
            return Err(err(
                StatusCode::CONFLICT,
                "Credit transfer was already reversed",
            ));
        }
        Err(error) => {
            tracing::error!(%error, transfer_id = %transfer.id, "check credit transfer reversal");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    }
    let (source, target) = match (
        load_locked_invoice(transaction, transfer.source_id).await,
        load_locked_invoice(transaction, transfer.target_id).await,
    ) {
        (Ok(Some(source)), Ok(Some(target))) => (source, target),
        (Ok(_), Ok(_)) => return Err(err(StatusCode::NOT_FOUND, "Invoice not found")),
        (Err(error), _) | (_, Err(error)) => {
            tracing::error!(%error, transfer_id = %transfer.id, "load credit transfer reversal invoices");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    };
    if [&source.status, &target.status]
        .iter()
        .any(|status| matches!(status.as_str(), "draft" | "cancelled"))
    {
        return Err(err(
            StatusCode::CONFLICT,
            "Credit transfer reversals require active released invoices",
        ));
    }
    // The moved credit must still be on the target: refunds or advances drawn
    // from it have to be reversed first.
    let target_capacity = match sqlx::query(
        r#"SELECT
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_payment_transactions WHERE invoice_id = $1
               ), 0) AS cash_received,
               COALESCE((
                   SELECT SUM(CASE WHEN transaction_type = 'refund' THEN amount_gross ELSE -amount_gross END)
                   FROM invoice_refund_transactions WHERE invoice_id = $1
               ), 0) AS cash_refunded,
               COALESCE((
                   SELECT SUM(amount_gross) FROM invoice_prepayment_allocations
                   WHERE advance_invoice_id = $1
               ), 0) AS allocated_advance"#,
    )
    .bind(transfer.target_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(%error, transfer_id = %transfer.id, "load credit transfer reversal capacity");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    };
    let decimal = |column: &str| {
        target_capacity
            .try_get::<Decimal, _>(column)
            .unwrap_or(Decimal::ZERO)
    };
    if decimal("cash_received") - transfer.amount_gross
        < decimal("cash_refunded") + decimal("allocated_advance")
    {
        return Err(err(
            StatusCode::CONFLICT,
            "Refunds and applied advances of the target invoice must be reversed first",
        ));
    }

    let note = format!("Credit transfer reversed: {reason}");
    let payment_reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_payment_transactions (
                invoice_id, transaction_type, reverses_transaction_id, amount_gross,
                payment_method, payment_reference, received_on, note, created_by
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(transfer.target_id)
    .bind(transfer.payment_id)
    .bind(transfer.amount_gross)
    .bind(CREDIT_TRANSFER_METHOD)
    .bind(&source.context.invoice_number)
    .bind(reversed_on)
    .bind(&note)
    .bind(actor_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(value) => value,
        Err(sqlx::Error::Database(db_error))
            if matches!(db_error.code().as_deref(), Some("23505" | "P0001")) =>
        {
            return Err(err(
                StatusCode::CONFLICT,
                "The moved credit is no longer on the target invoice",
            ));
        }
        Err(error) => {
            tracing::error!(%error, transfer_id = %transfer.id, "insert credit transfer payment reversal");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    };
    if let Err(error) = insert_invoice_payment_accounting_entries(
        transaction,
        &target.context,
        payment_reversal_id,
        "reversal",
        transfer.amount_gross,
        CREDIT_TRANSFER_METHOD,
        Some(source.context.invoice_number.as_str()),
        reversed_on,
        actor_id,
    )
    .await
    {
        tracing::error!(%error, transfer_id = %transfer.id, "book credit transfer payment reversal");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
    }
    let refund_reversal_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_refund_transactions (
                invoice_id, transaction_type, reverses_transaction_id, amount_gross,
                payment_method, payment_reference, refunded_on, reason, note, created_by
           ) VALUES ($1, 'reversal', $2, $3, $4, $5, $6, $7, $7, $8)
           RETURNING id"#,
    )
    .bind(transfer.source_id)
    .bind(transfer.refund_id)
    .bind(transfer.amount_gross)
    .bind(CREDIT_TRANSFER_METHOD)
    .bind(&target.context.invoice_number)
    .bind(reversed_on)
    .bind(&note)
    .bind(actor_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(value) => value,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            return Err(err(
                StatusCode::CONFLICT,
                "Credit transfer was already reversed",
            ));
        }
        Err(error) => {
            tracing::error!(%error, transfer_id = %transfer.id, "insert credit transfer refund reversal");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    };
    if let Err(error) = insert_invoice_refund_accounting_entries(
        transaction,
        &source.context,
        refund_reversal_id,
        "reversal",
        transfer.amount_gross,
        CREDIT_TRANSFER_METHOD,
        Some(target.context.invoice_number.as_str()),
        reversed_on,
        actor_id,
    )
    .await
    {
        tracing::error!(%error, transfer_id = %transfer.id, "book credit transfer refund reversal");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
    }
    for id in [transfer.source_id, transfer.target_id] {
        if let Err(error) = recompute_invoice_settlement_status(transaction, id).await {
            tracing::error!(%error, invoice_id = %id, "recompute invoice after credit transfer reversal");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    }
    let payload = json!({
        "credit_transfer_id": transfer.id,
        "source_invoice_id": transfer.source_id,
        "target_invoice_id": transfer.target_id,
        "payment_reversal_transaction_id": payment_reversal_id,
        "refund_reversal_transaction_id": refund_reversal_id,
        "amount_gross": decimal_to_string(transfer.amount_gross),
        "reason": reason,
        "reversed_on": reversed_on.to_string(),
        "patient_id": transfer.patient_id,
    });
    for id in [transfer.source_id, transfer.target_id] {
        if let Err(error) = write_invoice_audit_tx(
            transaction,
            actor_id,
            "credit_transfer_reversed",
            id,
            payload.clone(),
        )
        .await
        {
            tracing::error!(%error, transfer_id = %transfer.id, "audit credit transfer reversal");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, FAILED));
        }
    }
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locked(status: &str, total: i64, credited: i64, paid: i64, applied: i64) -> LockedInvoice {
        LockedInvoice {
            context: InvoicePaymentContext {
                invoice_id: Uuid::nil(),
                order_id: None,
                patient_id: Some(Uuid::nil()),
                invoice_number: "INV-1".to_string(),
                invoice_status: status.to_string(),
                total_vat: Decimal::ZERO,
                total_gross: Decimal::from(total),
                credited_amount: Decimal::from(credited),
                prepayment_applied_amount: Decimal::from(applied),
                currency: "EUR".to_string(),
                line_items: json!([]),
            },
            invoice_type: "final".to_string(),
            status: status.to_string(),
            paid_amount: Decimal::from(paid),
        }
    }

    #[test]
    fn credit_balance_is_cash_beyond_what_the_invoice_still_asks_for() {
        // 1000 invoiced, 700 advance applied, 400 paid: 100 overpaid.
        let overpaid = locked("paid", 1000, 0, 400, 700);
        assert_eq!(overpaid.refundable_credit(), Decimal::from(100));
        assert_eq!(overpaid.balance_due(), Decimal::ZERO);
        // A credit note after full payment leaves its amount as credit.
        let credited = locked("paid", 1000, 300, 1000, 0);
        assert_eq!(credited.refundable_credit(), Decimal::from(300));
        let open = locked("partially_paid", 1000, 0, 250, 0);
        assert_eq!(open.refundable_credit(), Decimal::ZERO);
        assert_eq!(open.balance_due(), Decimal::from(750));
    }
}
