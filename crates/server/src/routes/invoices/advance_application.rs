//! Paid advances applied to the final invoice of an order.
//!
//! An advance invoice is a request for prepayment; its cash settles the
//! order's final (settlement) invoice. When the final invoice is released —
//! or when an advance is paid after the final invoice was released — the
//! order's paid advances that are not applied yet are credited against the
//! final invoice automatically, oldest advance first and up to what the final
//! invoice still asks for. Each credit is an ordinary prepayment allocation
//! (the same rows, idempotency record and audit event as the manual
//! "apply prepayment" action, marked automatic), so it can be released and
//! re-applied by hand. Interim invoices keep the manual action.

use rust_decimal::Decimal;
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::decimal_to_string;
use crate::audit;
use crate::state::AppState;

/// One advance credited against a settlement invoice.
#[derive(Debug, Clone)]
pub(crate) struct AppliedAdvance {
    pub allocation_id: Uuid,
    pub request_id: Uuid,
    pub target_invoice_id: Uuid,
    pub advance_invoice_id: Uuid,
    pub advance_invoice_number: String,
    pub amount_gross: Decimal,
    pub patient_id: Uuid,
}

#[cfg(test)]
/// Amounts to take from each advance (oldest first) to cover `open` of the
/// target invoice: `(advance index, amount)` pairs.
pub(crate) fn plan_advance_application(
    open: Decimal,
    available: &[Decimal],
) -> Vec<(usize, Decimal)> {
    let mut left = open.max(Decimal::ZERO);
    let mut plan = Vec::new();
    for (index, amount) in available.iter().enumerate() {
        if left <= Decimal::ZERO {
            break;
        }
        let take = (*amount).min(left);
        if take > Decimal::ZERO {
            plan.push((index, take));
            left -= take;
        }
    }
    plan
}

/// Credits the order's paid, unapplied advances against a released final
/// invoice inside the caller's transaction. Returns nothing for other invoice
/// types, drafts, cancelled or settled invoices and orders without advances.
/// The caller recomputes the invoice status afterwards.
pub(crate) async fn apply_available_advances_tx(
    transaction: &mut Transaction<'_, Postgres>,
    target_invoice_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<AppliedAdvance>, sqlx::Error> {
    // The order's advance lock first, then the invoice rows (C-S2-2): the
    // callers took it already; taking it again is a no-op.
    let order_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT order_id FROM invoices WHERE id = $1")
            .bind(target_invoice_id)
            .fetch_optional(&mut **transaction)
            .await?
            .flatten();
    if let Some(order_id) = order_id {
        super::advance_rows::lock_order_advances(transaction, order_id).await?;
    }
    let Some(target) = sqlx::query(
        r#"SELECT order_id, patient_id, invoice_type, status, total_gross, credited_amount,
                  paid_amount, prepayment_applied_amount
           FROM invoices
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(target_invoice_id)
    .fetch_optional(&mut **transaction)
    .await?
    else {
        return Ok(Vec::new());
    };
    let Some(order_id) = target.try_get::<Option<Uuid>, _>("order_id")? else {
        return Ok(Vec::new());
    };
    let status = target.try_get::<String, _>("status")?;
    if target.try_get::<String, _>("invoice_type")? != "final"
        || matches!(status.as_str(), "draft" | "cancelled")
    {
        return Ok(Vec::new());
    }
    let patient_id = target.try_get::<Uuid, _>("patient_id")?;
    let open = target.try_get::<Decimal, _>("total_gross")?
        - target.try_get::<Decimal, _>("credited_amount")?
        - target.try_get::<Decimal, _>("paid_amount")?
        - target.try_get::<Decimal, _>("prepayment_applied_amount")?;
    if open <= Decimal::ZERO {
        return Ok(Vec::new());
    }

    // Only the advances this final invoice settles (the rule of the advance
    // settlement, `FINAL_SETTLES_ADVANCE`): same order and patient, released
    // before it, billed to the same recipient or confirmed by number at its
    // release (§ 14 Abs. 5 Satz 2 UStG, QA D-57), and of the same quote
    // unless the final settles the whole order. The payment of an advance
    // never lands on an earlier final invoice of another quote (QA D2-02).
    let advances_sql = format!(
        r#"SELECT advance.id, advance.invoice_number,
                  GREATEST(
                      LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                      - COALESCE((
                          SELECT SUM(allocation.amount_gross)
                          FROM invoice_prepayment_allocations allocation
                          WHERE allocation.advance_invoice_id = advance.id
                      ), 0),
                      0
                  ) AS available_amount
           FROM invoices final_invoice
           JOIN invoices advance ON {settles}
           WHERE final_invoice.id = $3
             AND advance.order_id = $1
             AND advance.patient_id = $2
             AND advance.paid_amount > 0
           ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id
           FOR UPDATE OF advance"#,
        settles = super::advance_settlement::FINAL_SETTLES_ADVANCE,
    );
    let advances = sqlx::query(sqlx::AssertSqlSafe::<&str>(&advances_sql))
        .bind(order_id)
        .bind(patient_id)
        .bind(target_invoice_id)
        .fetch_all(&mut **transaction)
        .await?;
    let mut applied = Vec::new();
    let mut left = open;
    for advance in &advances {
        if left <= Decimal::ZERO {
            break;
        }
        let available = advance.try_get::<Decimal, _>("available_amount")?;
        let max = available.min(left);
        if max <= Decimal::ZERO {
            continue;
        }
        let advance_invoice_id = advance.try_get::<Uuid, _>("id")?;
        // Per VAT category: never more than the final invoice bills in a
        // category (money QA 2026-11-15, S1-1); the rest stays advance
        // credit for the credit-note / refund path.
        let rows = super::advance_rows::plan_allocation(
            transaction,
            advance_invoice_id,
            target_invoice_id,
            max,
        )
        .await?;
        let amount = rows
            .as_ref()
            .map_or(max, |rows| rows.iter().map(|row| row.gross).sum());
        if amount <= Decimal::ZERO {
            continue;
        }
        let request_id = Uuid::new_v4();
        let allocation_id = super::advance_rows::insert_allocation(
            transaction,
            request_id,
            advance_invoice_id,
            target_invoice_id,
            amount,
            rows.as_deref(),
            actor_id,
        )
        .await?;
        left -= amount;
        applied.push(AppliedAdvance {
            allocation_id,
            request_id,
            target_invoice_id,
            advance_invoice_id,
            advance_invoice_number: advance.try_get("invoice_number")?,
            amount_gross: amount,
            patient_id,
        });
    }
    Ok(applied)
}

/// Released final invoices that settle an advance invoice and still ask for
/// money, in release order: where a newly paid advance is credited. The rule
/// is the one of the release (`FINAL_SETTLES_ADVANCE`): a final invoice
/// released before the advance, of another quote or of another recipient
/// (unless it confirmed this advance by number) never takes its money
/// (QA D2-02).
pub(crate) async fn open_final_invoices_for_advance_tx(
    transaction: &mut Transaction<'_, Postgres>,
    advance_invoice_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let sql = format!(
        r#"SELECT final_invoice.id
           FROM invoices advance
           JOIN invoices final_invoice ON {settles}
           WHERE advance.id = $1
             AND final_invoice.total_gross - final_invoice.credited_amount
                 - final_invoice.paid_amount - final_invoice.prepayment_applied_amount > 0
           ORDER BY final_invoice.release_sequence NULLS FIRST, final_invoice.issued_at,
                    final_invoice.id"#,
        settles = super::advance_settlement::FINAL_SETTLES_ADVANCE,
    );
    sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(advance_invoice_id)
        .fetch_all(&mut **transaction)
        .await
}

/// Unapplied paid advance cash each of `invoice_ids` would receive, allocated
/// oldest first across the open settlement invoices of each order and
/// invoice recipient (the rule of [`net_open_balances`] and of the automatic
/// application: money of one debtor never nets another debtor's invoice).
pub(crate) async fn advance_credit_shares(
    pool: &sqlx::PgPool,
    invoice_ids: &[Uuid],
) -> Result<std::collections::BTreeMap<Uuid, Decimal>, sqlx::Error> {
    if invoice_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let rows = sqlx::query(
        r#"WITH advance_pool AS (
               SELECT advance.order_id,
                      COALESCE(invoice_recipient_identity(advance.recipient_snapshot), '')
                          AS recipient,
                      SUM(GREATEST(
                          LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                          - COALESCE((
                              SELECT SUM(allocation.amount_gross)
                              FROM invoice_prepayment_allocations allocation
                              WHERE allocation.advance_invoice_id = advance.id
                          ), 0),
                          0
                      )) AS available
               FROM invoices advance
               WHERE advance.invoice_type = 'advance'
                 AND advance.status NOT IN ('draft', 'cancelled')
                 AND advance.order_id IN (
                     SELECT order_id FROM invoices WHERE id = ANY($1) AND order_id IS NOT NULL
                 )
               GROUP BY advance.order_id, 2
           ), open_invoice AS (
               SELECT invoice.id, invoice.order_id, pool.recipient,
                      GREATEST(invoice.total_gross - invoice.credited_amount
                               - invoice.paid_amount - invoice.prepayment_applied_amount, 0) AS due,
                      COALESCE(SUM(GREATEST(invoice.total_gross - invoice.credited_amount
                                            - invoice.paid_amount - invoice.prepayment_applied_amount, 0))
                          OVER (PARTITION BY invoice.order_id, pool.recipient
                                ORDER BY invoice.issued_at, invoice.id
                                ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING), 0) AS due_before
               FROM invoices invoice
               JOIN advance_pool pool
                 ON pool.order_id = invoice.order_id
                AND pool.recipient = COALESCE(invoice_recipient_identity(invoice.recipient_snapshot), '')
               WHERE invoice.invoice_type <> 'advance'
                 AND invoice.status NOT IN ('draft', 'cancelled')
           )
           SELECT open_invoice.id,
                  LEAST(open_invoice.due, GREATEST(pool.available - open_invoice.due_before, 0))
                      AS share
           FROM open_invoice
           JOIN advance_pool pool
             ON pool.order_id = open_invoice.order_id
            AND pool.recipient = open_invoice.recipient
           WHERE open_invoice.id = ANY($1)"#,
    )
    .bind(invoice_ids)
    .fetch_all(pool)
    .await?;
    let mut shares = std::collections::BTreeMap::new();
    for row in rows {
        let share = row.try_get::<Decimal, _>("share")?;
        if share > Decimal::ZERO {
            shares.insert(row.try_get::<Uuid, _>("id")?, share);
        }
    }
    Ok(shares)
}

/// After commit: audit and realtime events of automatically applied advances,
/// and the reimbursed-document follow-up of invoices they settled.
pub(crate) async fn follow_up_applied_advances(
    state: &AppState,
    auth: &crate::auth::middleware::AuthUser,
    trigger: &str,
    applied: &[AppliedAdvance],
) {
    if applied.is_empty() {
        return;
    }
    publish_applied_advances(state, auth.user_id, trigger, applied).await;
    let mut settled = applied
        .iter()
        .map(|advance| advance.target_invoice_id)
        .collect::<Vec<_>>();
    settled.sort();
    settled.dedup();
    for invoice_id in settled {
        match sqlx::query("SELECT status, paid_at FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(row)) if row.try_get::<String, _>("status").unwrap_or_default() == "paid" => {
                if let Some(paid_at) = row
                    .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at")
                    .unwrap_or_default()
                    && let Err(response) =
                        super::sync_reimbursed_financial_documents_for_paid_invoice(
                            state,
                            invoice_id,
                            auth.user_id,
                            paid_at,
                        )
                        .await
                {
                    tracing::error!(
                        %invoice_id,
                        status = %response.status(),
                        "advance applied but reimbursed document follow-up failed"
                    );
                    state.audit_sender.try_send(audit::domain_event(
                        "prepayment_follow_up_failed",
                        Some(auth.user_id),
                        "invoice",
                        Some(invoice_id),
                        json!({
                            "trigger": trigger,
                            "follow_up": "reimbursed_financial_documents",
                        }),
                    ));
                }
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, %invoice_id, "load settlement after applied advance");
            }
        }
    }
}

fn applied_advance_payload(advance: &AppliedAdvance, trigger: &str) -> serde_json::Value {
    json!({
        "allocation_id": advance.allocation_id,
        "request_id": advance.request_id,
        "advance_invoice_id": advance.advance_invoice_id,
        "advance_invoice_number": advance.advance_invoice_number,
        "amount_gross": decimal_to_string(advance.amount_gross),
        "patient_id": advance.patient_id,
        "automatic": true,
        "trigger": trigger,
    })
}

/// Audit rows of automatically applied advances, written in the transaction
/// that applied them.
pub(crate) async fn audit_applied_advances_tx(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
    trigger: &str,
    applied: &[AppliedAdvance],
) -> Result<(), sqlx::Error> {
    for advance in applied {
        audit::write_in_transaction(
            &mut *conn,
            &audit::domain_event(
                "apply_invoice_prepayment",
                Some(actor_id),
                "invoice",
                Some(advance.target_invoice_id),
                applied_advance_payload(advance, trigger),
            ),
        )
        .await?;
    }
    Ok(())
}

/// Realtime events of automatically applied advances, after commit (their
/// audit rows are written by [`audit_applied_advances_tx`]).
pub(crate) async fn publish_applied_advances(
    state: &AppState,
    actor_id: Uuid,
    trigger: &str,
    applied: &[AppliedAdvance],
) {
    for advance in applied {
        let payload = applied_advance_payload(advance, trigger);
        crate::realtime::publish_invoice_event(
            state,
            Some(actor_id),
            "invoice.prepayment_applied",
            advance.target_invoice_id,
            payload,
        )
        .await;
    }
}

/// One invoice as seen by a "still to pay" figure.
#[derive(Debug, Clone)]
pub(crate) struct OpenInvoice {
    pub order_id: Option<Uuid>,
    /// `invoice_recipient_identity` of the invoice: unapplied advances settle
    /// only invoices of the same recipient (the automatic application's rule).
    pub recipient: Option<String>,
    pub is_advance: bool,
    /// What the invoice itself still asks for.
    pub due: Decimal,
    /// Paid advance cash of an advance invoice not applied to any invoice yet.
    pub advance_available: Decimal,
    /// Oldest first: issue time, then id.
    pub issued_at: chrono::DateTime<chrono::Utc>,
    pub id: Uuid,
}

/// What an invoice still asks for once the patient's money already held is
/// counted: `advance_credit` from unapplied paid advances of the same order,
/// `to_pay` what remains.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NetDue {
    pub advance_credit: Decimal,
    pub to_pay: Decimal,
}

/// Nets open invoice balances against paid advances not yet applied: they
/// settle the same order's settlement invoices of the same recipient (oldest
/// first, as the automatic application would). A credit balance (an
/// overpayment, also of another order) is never netted here: it is only
/// named as available and applied by Billing's explicit credit transfer
/// (owner decision 2026-11-12). One rule for the order card, the invoice
/// list, the account statement, reminders and the portal.
pub(crate) fn net_open_balances(invoices: &[OpenInvoice]) -> Vec<NetDue> {
    let mut order = (0..invoices.len()).collect::<Vec<_>>();
    order.sort_by(|left, right| {
        (invoices[*left].issued_at, invoices[*left].id)
            .cmp(&(invoices[*right].issued_at, invoices[*right].id))
    });
    let mut result = vec![NetDue::default(); invoices.len()];
    let pool_key = |invoice: &OpenInvoice| {
        invoice
            .order_id
            .map(|order_id| (order_id, invoice.recipient.clone().unwrap_or_default()))
    };
    let mut advance_pools = std::collections::BTreeMap::<(Uuid, String), Decimal>::new();
    for invoice in invoices {
        if let (true, Some(key)) = (invoice.is_advance, pool_key(invoice)) {
            *advance_pools.entry(key).or_default() += invoice.advance_available.max(Decimal::ZERO);
        }
    }
    for index in &order {
        let invoice = &invoices[*index];
        let mut left = invoice.due.max(Decimal::ZERO);
        if !invoice.is_advance
            && let Some(pool) = pool_key(invoice).and_then(|key| advance_pools.get_mut(&key))
        {
            let take = (*pool).min(left);
            *pool -= take;
            left -= take;
            result[*index].advance_credit = take;
        }
        result[*index].to_pay = left;
    }
    result
}

/// What an issued invoice still asks for: its own open amount, less a paid
/// advance of the same order and recipient not applied yet
/// ([`net_open_balances`] over the patient's issued invoices of its
/// currency). The "to pay" of the account statement and the portal, and
/// therefore what a payment reminder demands (QA 2026-10-31). A credit
/// balance on another invoice is not counted (owner decision 2026-11-12):
/// see [`recipient_credit_available`]. `None` for a draft or cancelled
/// invoice.
pub(crate) async fn invoice_amount_to_pay(
    pool: &sqlx::PgPool,
    invoice_id: Uuid,
) -> Result<Option<Decimal>, sqlx::Error> {
    invoice_amount_to_pay_on(pool, invoice_id).await
}

/// Same as [`invoice_amount_to_pay`], on any executor (including a release
/// transaction).
pub(crate) async fn invoice_amount_to_pay_on<'e, E>(
    executor: E,
    invoice_id: Uuid,
) -> Result<Option<Decimal>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    Ok(invoice_amounts_to_pay_on(executor, &[invoice_id])
        .await?
        .remove(&invoice_id))
}

/// [`invoice_amount_to_pay`] of several invoices, each netted against its own
/// patient's invoices of its currency; drafts and cancelled invoices have no
/// entry.
pub(crate) async fn invoice_amounts_to_pay(
    pool: &sqlx::PgPool,
    invoice_ids: &[Uuid],
) -> Result<std::collections::BTreeMap<Uuid, Decimal>, sqlx::Error> {
    invoice_amounts_to_pay_on(pool, invoice_ids).await
}

async fn invoice_amounts_to_pay_on<'e, E>(
    executor: E,
    invoice_ids: &[Uuid],
) -> Result<std::collections::BTreeMap<Uuid, Decimal>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows = sqlx::query(
        r#"SELECT invoice.id, invoice.patient_id, invoice.currency, invoice.order_id,
                  invoice.invoice_type, invoice.issued_at,
                  invoice.total_gross, invoice.credited_amount, invoice.paid_amount,
                  invoice.prepayment_applied_amount,
                  invoice_recipient_identity(invoice.recipient_snapshot) AS recipient,
                  COALESCE((
                      SELECT SUM(allocation.amount_gross)
                      FROM invoice_prepayment_allocations allocation
                      WHERE allocation.advance_invoice_id = invoice.id
                  ), 0) AS allocated_from_advance
           FROM invoices invoice
           WHERE invoice.status NOT IN ('draft', 'cancelled')
             AND EXISTS (
                 SELECT 1 FROM invoices target
                 WHERE target.id = ANY($1)
                   AND (
                       (target.patient_id IS NOT NULL
                        AND target.patient_id = invoice.patient_id
                        AND target.currency = invoice.currency)
                       OR (target.patient_id IS NULL AND invoice.id = target.id)
                   )
             )"#,
    )
    .bind(invoice_ids)
    .fetch_all(executor)
    .await?;
    let mut debtors =
        std::collections::BTreeMap::<(Option<Uuid>, Option<Uuid>, String), Vec<OpenInvoice>>::new();
    for row in &rows {
        let total = row.try_get::<Decimal, _>("total_gross")?
            - row.try_get::<Decimal, _>("credited_amount")?;
        let paid = row.try_get::<Decimal, _>("paid_amount")?;
        let applied = row.try_get::<Decimal, _>("prepayment_applied_amount")?;
        let allocated = row.try_get::<Decimal, _>("allocated_from_advance")?;
        let is_advance = row.try_get::<String, _>("invoice_type")? == "advance";
        let id = row.try_get::<Uuid, _>("id")?;
        let patient_id = row.try_get::<Option<Uuid>, _>("patient_id")?;
        let key = match patient_id {
            Some(pid) => (Some(pid), None, row.try_get("currency")?),
            None => (None, Some(id), row.try_get("currency")?),
        };
        debtors.entry(key).or_default().push(OpenInvoice {
            order_id: row.try_get("order_id")?,
            recipient: row.try_get("recipient")?,
            is_advance,
            due: (total - paid - applied).max(Decimal::ZERO),
            advance_available: if is_advance {
                (paid.min(total) - allocated).max(Decimal::ZERO)
            } else {
                Decimal::ZERO
            },
            issued_at: row.try_get("issued_at")?,
            id,
        });
    }
    let mut amounts = std::collections::BTreeMap::new();
    for open in debtors.values() {
        for (invoice, net) in open.iter().zip(net_open_balances(open)) {
            if invoice_ids.contains(&invoice.id) {
                amounts.insert(invoice.id, net.to_pay);
            }
        }
    }
    Ok(amounts)
}

/// SQL of the credit balances (cash beyond what each invoice asks for) on the
/// other issued invoices of `$1`'s patient, currency and invoice recipient:
/// money Billing may move to `$1` with a credit transfer. Named on reminders
/// and in the invoice detail, never netted (owner decision 2026-11-12).
pub(crate) const RECIPIENT_CREDIT_AVAILABLE_SQL: &str = r#"SELECT COALESCE(SUM(GREATEST(
           other.paid_amount + other.prepayment_applied_amount
               - (other.total_gross - other.credited_amount),
           0)), 0)
       FROM invoices target
       JOIN invoices other
         ON other.patient_id IS NOT DISTINCT FROM target.patient_id
        AND other.currency = target.currency
        AND other.id <> target.id
        AND other.status NOT IN ('draft', 'cancelled')
        AND (
            (target.patient_id IS NOT NULL
             AND COALESCE(invoice_recipient_identity(other.recipient_snapshot), '')
                 = COALESCE(invoice_recipient_identity(target.recipient_snapshot), ''))
            OR (target.patient_id IS NULL
                AND NULLIF(btrim(COALESCE(invoice_recipient_identity(target.recipient_snapshot), '')), '') IS NOT NULL
                AND invoice_recipient_identity(other.recipient_snapshot)
                    = invoice_recipient_identity(target.recipient_snapshot))
        )
       WHERE target.id = $1"#;

/// See [`RECIPIENT_CREDIT_AVAILABLE_SQL`].
pub(crate) async fn recipient_credit_available(
    pool: &sqlx::PgPool,
    invoice_id: Uuid,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar::<_, Decimal>(RECIPIENT_CREDIT_AVAILABLE_SQL)
        .bind(invoice_id)
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(value: i64) -> Decimal {
        Decimal::from(value)
    }

    fn open(
        order: Option<u128>,
        is_advance: bool,
        due: i64,
        advance_available: i64,
        day: i64,
    ) -> OpenInvoice {
        OpenInvoice {
            order_id: order.map(Uuid::from_u128),
            recipient: Some("patient".to_string()),
            is_advance,
            due: dec(due),
            advance_available: dec(advance_available),
            issued_at: chrono::DateTime::<chrono::Utc>::from_timestamp(day * 86_400, 0).unwrap(),
            id: Uuid::from_u128(day as u128),
        }
    }

    /// Owner decision 2026-11-12: an unapplied advance still nets its own
    /// order, but an overpayment (here 50 on order 2) is no longer taken off
    /// another invoice: each invoice asks for its own open amount until
    /// Billing moves the credit explicitly. Before, the 300 read as 250.
    #[test]
    fn unapplied_advances_net_their_own_order_and_credit_is_never_netted() {
        let invoices = [
            // Paid advance of 700 on order 1, final invoice of 1152.20 still open.
            open(Some(1), true, 0, 700, 1),
            open(Some(1), false, 1152, 0, 3),
            // Order 2: an open interim invoice; an overpaid invoice of the same
            // order asks for nothing (its 50 credit is not netted).
            open(Some(2), false, 300, 0, 2),
            open(Some(2), false, 0, 0, 4),
        ];
        let net = net_open_balances(&invoices);
        assert_eq!(net[1].advance_credit, dec(700));
        assert_eq!(
            net[2].advance_credit,
            dec(0),
            "advances stay within their order"
        );
        assert_eq!(net[2].to_pay, dec(300), "its own open amount");
        assert_eq!(net[1].to_pay, dec(452));
        assert_eq!(
            net.iter().map(|item| item.to_pay).sum::<Decimal>(),
            dec(752)
        );
    }

    #[test]
    fn an_unapplied_advance_never_nets_the_invoice_of_another_recipient() {
        let mut mia_advance = open(Some(1), true, 69, 50, 1);
        mia_advance.recipient = Some("name:mia muster".to_string());
        let mut company_final = open(Some(1), false, 785, 0, 2);
        company_final.recipient = Some("name:beispiel gmbh".to_string());
        let mut mia_final = open(Some(1), false, 119, 0, 3);
        mia_final.recipient = Some("name:mia muster".to_string());
        let net = net_open_balances(&[mia_advance, company_final, mia_final]);
        assert_eq!(net[1].advance_credit, dec(0), "QA D-57");
        assert_eq!(net[1].to_pay, dec(785));
        assert_eq!(net[2].advance_credit, dec(50));
        assert_eq!(net[2].to_pay, dec(69));
    }

    #[test]
    fn advances_are_applied_oldest_first_up_to_the_open_balance() {
        assert_eq!(
            plan_advance_application(dec(1000), &[dec(700), dec(500)]),
            vec![(0, dec(700)), (1, dec(300))]
        );
        assert_eq!(
            plan_advance_application(dec(400), &[dec(700), dec(500)]),
            vec![(0, dec(400))]
        );
        assert_eq!(
            plan_advance_application(dec(1000), &[dec(0), dec(500)]),
            vec![(1, dec(500))]
        );
        assert!(plan_advance_application(dec(0), &[dec(700)]).is_empty());
    }
}
