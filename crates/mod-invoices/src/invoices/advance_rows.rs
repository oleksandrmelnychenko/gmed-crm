use gmed_billing_core::advance_rows as core;
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use super::document::{VatBreakdownRow, VatGroupKind};

pub(super) use gmed_billing_core::advance_rows::{freeze_advance_payment, lock_order_advances};

pub(super) type Category = (VatGroupKind, Decimal);

fn to_core_kind(kind: VatGroupKind) -> core::VatGroupKind {
    match kind {
        VatGroupKind::Taxed => core::VatGroupKind::Taxed,
        VatGroupKind::ZeroRated => core::VatGroupKind::ZeroRated,
        VatGroupKind::Passthrough => core::VatGroupKind::Passthrough,
    }
}

fn from_core_kind(kind: core::VatGroupKind) -> VatGroupKind {
    match kind {
        core::VatGroupKind::Taxed => VatGroupKind::Taxed,
        core::VatGroupKind::ZeroRated => VatGroupKind::ZeroRated,
        core::VatGroupKind::Passthrough => VatGroupKind::Passthrough,
    }
}

fn to_core_row(row: &VatBreakdownRow) -> core::VatBreakdownRow {
    core::VatBreakdownRow {
        kind: to_core_kind(row.kind),
        rate: row.rate,
        net: row.net,
        vat: row.vat,
        gross: row.gross,
    }
}

fn from_core_row(row: core::VatBreakdownRow) -> VatBreakdownRow {
    VatBreakdownRow {
        kind: from_core_kind(row.kind),
        rate: row.rate,
        net: row.net,
        vat: row.vat,
        gross: row.gross,
    }
}

fn to_core_rows(rows: &[VatBreakdownRow]) -> Vec<core::VatBreakdownRow> {
    rows.iter().map(to_core_row).collect()
}

fn from_core_rows(rows: Vec<core::VatBreakdownRow>) -> Vec<VatBreakdownRow> {
    rows.into_iter().map(from_core_row).collect()
}

pub(super) fn category_of(row: &VatBreakdownRow) -> Category {
    let (kind, rate) = core::category_of(&to_core_row(row));
    (from_core_kind(kind), rate)
}

#[allow(dead_code)]
pub(super) fn category(kind: VatGroupKind, rate: Decimal) -> Category {
    let (kind, rate) = core::category(to_core_kind(kind), rate);
    (from_core_kind(kind), rate)
}

pub(super) fn category_for(is_cost_passthrough: bool, vat_rate: Decimal) -> Category {
    let (kind, rate) = core::category_for(is_cost_passthrough, vat_rate);
    (from_core_kind(kind), rate)
}

pub(super) fn kind_key(kind: VatGroupKind) -> &'static str {
    core::kind_key(to_core_kind(kind))
}

pub(super) fn rows_to_json(rows: &[VatBreakdownRow]) -> Value {
    core::rows_to_json(&to_core_rows(rows))
}

pub(super) fn rows_from_json(value: &Value) -> Option<Vec<VatBreakdownRow>> {
    core::rows_from_json(value).map(from_core_rows)
}

pub(super) fn add_rows(into: &mut Vec<VatBreakdownRow>, rows: &[VatBreakdownRow]) {
    let mut target = to_core_rows(into);
    core::add_rows(&mut target, &to_core_rows(rows));
    *into = from_core_rows(target);
}

pub(super) fn subtract_rows(
    base: &[VatBreakdownRow],
    minus: &[VatBreakdownRow],
) -> Vec<VatBreakdownRow> {
    from_core_rows(core::subtract_rows(
        &to_core_rows(base),
        &to_core_rows(minus),
    ))
}

#[allow(dead_code)]
pub(super) fn advance_paid_rows(
    advance_rows: &[VatBreakdownRow],
    manual_splits: &[Vec<VatBreakdownRow>],
    cash: Decimal,
) -> Vec<VatBreakdownRow> {
    let splits = manual_splits
        .iter()
        .map(|rows| to_core_rows(rows.as_slice()))
        .collect::<Vec<_>>();
    from_core_rows(core::advance_paid_rows(
        &to_core_rows(advance_rows),
        &splits,
        cash,
    ))
}

pub(super) fn plan_allocation_rows(
    available: &[VatBreakdownRow],
    target_open: &[VatBreakdownRow],
    max: Decimal,
) -> Vec<VatBreakdownRow> {
    from_core_rows(core::plan_allocation_rows(
        &to_core_rows(available),
        &to_core_rows(target_open),
        max,
    ))
}

pub(super) struct SetOffAdvance {
    pub available_rows: Option<Vec<VatBreakdownRow>>,
    pub available_gross: Decimal,
    pub rest_allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlannedSetOff {
    pub rows: Vec<VatBreakdownRow>,
    pub deduction: Decimal,
    pub rest_applied: Decimal,
}

pub(super) fn plan_final_set_off(
    target_rows: &[VatBreakdownRow],
    total: Decimal,
    advances: &[SetOffAdvance],
) -> Vec<PlannedSetOff> {
    let core_advances = advances
        .iter()
        .map(|advance| core::SetOffAdvance {
            available_rows: advance.available_rows.as_deref().map(to_core_rows),
            available_gross: advance.available_gross,
            rest_allowed: advance.rest_allowed,
        })
        .collect::<Vec<_>>();
    core::plan_final_set_off(&to_core_rows(target_rows), total, &core_advances)
        .into_iter()
        .map(|plan| PlannedSetOff {
            rows: from_core_rows(plan.rows),
            deduction: plan.deduction,
            rest_applied: plan.rest_applied,
        })
        .collect()
}

pub(super) fn validate_payment_split(
    advance_rows: &[VatBreakdownRow],
    paid_before: &[VatBreakdownRow],
    amount: Decimal,
    parts: &[(Category, Decimal)],
) -> Result<Vec<VatBreakdownRow>, &'static str> {
    let core_parts = parts
        .iter()
        .map(|((kind, rate), gross)| ((to_core_kind(*kind), *rate), *gross))
        .collect::<Vec<_>>();
    core::validate_payment_split(
        &to_core_rows(advance_rows),
        &to_core_rows(paid_before),
        amount,
        &core_parts,
    )
    .map(from_core_rows)
}

pub(super) fn advance_cash_targets(
    paid: &[VatBreakdownRow],
    retained_gross: Decimal,
) -> [(&'static str, Decimal, Decimal); 3] {
    core::advance_cash_targets(&to_core_rows(paid), retained_gross)
}

#[allow(dead_code)]
pub(super) fn pro_rata_payment_rows(
    advance_rows: &[VatBreakdownRow],
    paid_before: &[VatBreakdownRow],
    amount: Decimal,
) -> Vec<VatBreakdownRow> {
    from_core_rows(core::pro_rata_payment_rows(
        &to_core_rows(advance_rows),
        &to_core_rows(paid_before),
        amount,
    ))
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(super) struct AdvancePayment {
    pub id: Uuid,
    pub amount: Decimal,
    pub created_by: Uuid,
    pub rows: Option<Vec<VatBreakdownRow>>,
}

#[allow(dead_code)]
pub(super) fn paid_rows(
    advance_rows: &[VatBreakdownRow],
    payments: &[AdvancePayment],
    cash: Decimal,
) -> Vec<VatBreakdownRow> {
    let core_payments = payments
        .iter()
        .map(|payment| core::AdvancePayment {
            id: payment.id,
            amount: payment.amount,
            created_by: payment.created_by,
            rows: payment.rows.as_deref().map(to_core_rows),
        })
        .collect::<Vec<_>>();
    from_core_rows(core::paid_rows(
        &to_core_rows(advance_rows),
        &core_payments,
        cash,
    ))
}

#[allow(dead_code)]
pub(super) fn legacy_payment_rows(
    advance_rows: &[VatBreakdownRow],
    payments: &[AdvancePayment],
    cash: Decimal,
) -> Vec<(Uuid, Vec<VatBreakdownRow>)> {
    let core_payments = payments
        .iter()
        .map(|payment| core::AdvancePayment {
            id: payment.id,
            amount: payment.amount,
            created_by: payment.created_by,
            rows: payment.rows.as_deref().map(to_core_rows),
        })
        .collect::<Vec<_>>();
    core::legacy_payment_rows(&to_core_rows(advance_rows), &core_payments, cash)
        .into_iter()
        .map(|(id, rows)| (id, from_core_rows(rows)))
        .collect()
}

pub(super) async fn advance_rows(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<Vec<VatBreakdownRow>, sqlx::Error> {
    core::advance_rows(conn, advance_id)
        .await
        .map(from_core_rows)
}

pub(super) async fn settlement_rows(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    core::settlement_rows(conn, invoice_id)
        .await
        .map(|rows| rows.map(from_core_rows))
}

#[derive(Clone, Debug)]
pub(super) struct AllocationRows {
    pub advance_invoice_id: Uuid,
    pub rows: Vec<VatBreakdownRow>,
}

pub(super) async fn allocation_rows(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    by_advance: bool,
) -> Result<Vec<AllocationRows>, sqlx::Error> {
    core::allocation_rows(conn, invoice_id, by_advance)
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|row| AllocationRows {
                    advance_invoice_id: row.advance_invoice_id,
                    rows: from_core_rows(row.rows),
                })
                .collect()
        })
}

#[allow(dead_code)]
pub(super) async fn advance_payments(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<Vec<AdvancePayment>, sqlx::Error> {
    core::advance_payments(conn, advance_id)
        .await
        .map(|payments| {
            payments
                .into_iter()
                .map(|payment| AdvancePayment {
                    id: payment.id,
                    amount: payment.amount,
                    created_by: payment.created_by,
                    rows: payment.rows.map(from_core_rows),
                })
                .collect()
        })
}

pub(super) async fn advance_paid(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<(Vec<VatBreakdownRow>, Vec<VatBreakdownRow>), sqlx::Error> {
    core::advance_paid(conn, advance_id)
        .await
        .map(|(rows, paid)| (from_core_rows(rows), from_core_rows(paid)))
}

pub(super) async fn advance_paid_excluding(
    conn: &mut PgConnection,
    advance_id: Uuid,
    exclude_payment_id: Option<Uuid>,
) -> Result<(Vec<VatBreakdownRow>, Vec<VatBreakdownRow>), sqlx::Error> {
    core::advance_paid_excluding(conn, advance_id, exclude_payment_id)
        .await
        .map(|(rows, paid)| (from_core_rows(rows), from_core_rows(paid)))
}

pub(super) async fn advance_booking_rows(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    core::advance_booking_rows(conn, invoice_id)
        .await
        .map(|rows| rows.map(from_core_rows))
}

pub(super) async fn advance_available_rows(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<Vec<VatBreakdownRow>, sqlx::Error> {
    core::advance_available_rows(conn, advance_id)
        .await
        .map(from_core_rows)
}

pub(super) async fn target_open_rows(
    conn: &mut PgConnection,
    target_id: Uuid,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    core::target_open_rows(conn, target_id)
        .await
        .map(|rows| rows.map(from_core_rows))
}

pub(super) async fn plan_allocation(
    conn: &mut PgConnection,
    advance_id: Uuid,
    target_id: Uuid,
    max: Decimal,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    core::plan_allocation(conn, advance_id, target_id, max)
        .await
        .map(|rows| rows.map(from_core_rows))
}

pub(super) struct AllocationPlan {
    pub rows: Vec<VatBreakdownRow>,
    pub available_gross: Decimal,
    pub target_open_gross: Decimal,
}

pub(super) async fn plan_allocation_detail(
    conn: &mut PgConnection,
    advance_id: Uuid,
    target_id: Uuid,
    max: Decimal,
) -> Result<Option<AllocationPlan>, sqlx::Error> {
    core::plan_allocation_detail(conn, advance_id, target_id, max)
        .await
        .map(|plan| {
            plan.map(|plan| AllocationPlan {
                rows: from_core_rows(plan.rows),
                available_gross: plan.available_gross,
                target_open_gross: plan.target_open_gross,
            })
        })
}

pub(super) async fn insert_allocation(
    conn: &mut PgConnection,
    request_id: Uuid,
    advance_id: Uuid,
    target_id: Uuid,
    amount: Decimal,
    rows: Option<&[VatBreakdownRow]>,
    actor_id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let core_rows = rows.map(to_core_rows);
    core::insert_allocation(
        conn,
        request_id,
        advance_id,
        target_id,
        amount,
        core_rows.as_deref(),
        actor_id,
    )
    .await
}
