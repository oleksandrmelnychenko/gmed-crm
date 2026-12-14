use std::collections::BTreeMap;

use gmed_shared::money::CommercialRounding;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::credit_notes;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VatGroupKind {
    Taxed,
    ZeroRated,
    Passthrough,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VatBreakdownRow {
    pub kind: VatGroupKind,
    pub rate: Decimal,
    pub net: Decimal,
    pub vat: Decimal,
    pub gross: Decimal,
}

fn vat_group_kind(vat_rate: Decimal, is_cost_passthrough: bool) -> VatGroupKind {
    if vat_rate > Decimal::ZERO {
        VatGroupKind::Taxed
    } else if is_cost_passthrough {
        VatGroupKind::Passthrough
    } else {
        VatGroupKind::ZeroRated
    }
}

fn add_to_vat_rows(
    rows: &mut Vec<VatBreakdownRow>,
    kind: VatGroupKind,
    rate: Decimal,
    (net, vat, gross): (Decimal, Decimal, Decimal),
) {
    let rate = rate.normalize();
    match rows
        .iter_mut()
        .find(|row| row.kind == kind && row.rate == rate)
    {
        Some(row) => {
            row.net += net;
            row.vat += vat;
            row.gross += gross;
        }
        None => rows.push(VatBreakdownRow {
            kind,
            rate,
            net,
            vat,
            gross,
        }),
    }
}

fn finish_vat_rows(mut rows: Vec<VatBreakdownRow>) -> Vec<VatBreakdownRow> {
    for row in &mut rows {
        row.net = row.net.round_cents();
        row.vat = row.vat.round_cents();
        row.gross = row.gross.round_cents();
    }
    rows.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| right.rate.cmp(&left.rate))
    });
    rows
}

pub fn advance_vat_rows(
    line_items: &Value,
    credits: &[credit_notes::ExistingCredit],
) -> Vec<VatBreakdownRow> {
    let mut rows: Vec<VatBreakdownRow> = Vec::new();
    for line in credit_notes::creditable_lines(line_items, credits) {
        add_to_vat_rows(
            &mut rows,
            vat_group_kind(line.vat_rate, line.is_cost_passthrough),
            line.vat_rate,
            (
                line.net - line.credited_net,
                line.vat - line.credited_vat,
                line.gross - line.credited_gross,
            ),
        );
    }
    let mut rows = finish_vat_rows(rows);
    rows.retain(|row| row.gross > Decimal::ZERO);
    rows
}

pub fn deducted_advance_rows(
    advance_rows: &[VatBreakdownRow],
    amount: Decimal,
) -> Vec<VatBreakdownRow> {
    let amount = amount.round_cents();
    let total: Decimal = advance_rows.iter().map(|row| row.gross).sum();
    if amount <= Decimal::ZERO || total <= Decimal::ZERO {
        return Vec::new();
    }
    if amount >= total {
        return advance_rows.to_vec();
    }
    let share = |part: Decimal| (amount * part / total).round_cents();
    let mut rows = advance_rows
        .iter()
        .map(|row| {
            let (gross, vat) = (share(row.gross), share(row.vat));
            VatBreakdownRow {
                kind: row.kind,
                rate: row.rate,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect::<Vec<_>>();
    let rest = amount - rows.iter().map(|row| row.gross).sum::<Decimal>();
    if !rest.is_zero() {
        let index = rows
            .iter()
            .position(|row| row.kind != VatGroupKind::Passthrough)
            .unwrap_or(0);
        rows[index].gross += rest;
        rows[index].net += rest;
    }
    rows.retain(|row| !row.gross.is_zero() || !row.vat.is_zero());
    rows
}

pub type Category = (VatGroupKind, Decimal);

pub fn category_of(row: &VatBreakdownRow) -> Category {
    category(row.kind, row.rate)
}

pub fn category(kind: VatGroupKind, rate: Decimal) -> Category {
    let rate = if kind == VatGroupKind::Taxed {
        rate.normalize()
    } else {
        Decimal::ZERO
    };
    (kind, rate)
}

pub fn category_for(is_cost_passthrough: bool, vat_rate: Decimal) -> Category {
    let kind = if vat_rate > Decimal::ZERO {
        VatGroupKind::Taxed
    } else if is_cost_passthrough {
        VatGroupKind::Passthrough
    } else {
        VatGroupKind::ZeroRated
    };
    category(kind, vat_rate)
}

pub fn kind_key(kind: VatGroupKind) -> &'static str {
    match kind {
        VatGroupKind::Taxed => "taxed",
        VatGroupKind::ZeroRated => "zero_rated",
        VatGroupKind::Passthrough => "passthrough",
    }
}

fn kind_from_key(key: &str) -> Option<VatGroupKind> {
    match key {
        "taxed" => Some(VatGroupKind::Taxed),
        "zero_rated" => Some(VatGroupKind::ZeroRated),
        "passthrough" => Some(VatGroupKind::Passthrough),
        _ => None,
    }
}

fn json_decimal(value: &Value, key: &str) -> Option<Decimal> {
    match value.get(key)? {
        Value::String(text) => text.trim().parse().ok(),
        Value::Number(number) => number.to_string().parse().ok(),
        _ => None,
    }
}

pub fn rows_to_json(rows: &[VatBreakdownRow]) -> Value {
    Value::Array(
        rows.iter()
            .map(|row| {
                json!({
                    "kind": kind_key(row.kind),
                    "rate": row.rate.normalize().to_string(),
                    "net": row.net.to_string(),
                    "vat": row.vat.to_string(),
                    "gross": row.gross.to_string(),
                })
            })
            .collect(),
    )
}

pub fn rows_from_json(value: &Value) -> Option<Vec<VatBreakdownRow>> {
    let items = value.as_array()?;
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        let kind = kind_from_key(item.get("kind")?.as_str()?)?;
        let gross = json_decimal(item, "gross")?;
        let vat = json_decimal(item, "vat").unwrap_or(Decimal::ZERO);
        let (kind, rate) = category(kind, json_decimal(item, "rate").unwrap_or(Decimal::ZERO));
        rows.push(VatBreakdownRow {
            kind,
            rate,
            net: json_decimal(item, "net").unwrap_or(gross - vat),
            vat,
            gross,
        });
    }
    Some(rows)
}

pub fn add_rows(into: &mut Vec<VatBreakdownRow>, rows: &[VatBreakdownRow]) {
    for row in rows {
        let key = category_of(row);
        match into.iter_mut().find(|item| category_of(item) == key) {
            Some(item) => {
                item.net += row.net;
                item.vat += row.vat;
                item.gross += row.gross;
            }
            None => into.push(VatBreakdownRow {
                kind: key.0,
                rate: key.1,
                ..row.clone()
            }),
        }
    }
}

pub fn subtract_rows(base: &[VatBreakdownRow], minus: &[VatBreakdownRow]) -> Vec<VatBreakdownRow> {
    base.iter()
        .map(|row| {
            let key = category_of(row);
            let (gross, vat) = minus
                .iter()
                .filter(|item| category_of(item) == key)
                .fold((Decimal::ZERO, Decimal::ZERO), |(gross, vat), item| {
                    (gross + item.gross, vat + item.vat)
                });
            let gross = (row.gross - gross).max(Decimal::ZERO);
            let vat = (row.vat - vat).max(Decimal::ZERO).min(gross);
            VatBreakdownRow {
                kind: key.0,
                rate: key.1,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect()
}

fn vat_share(gross: Decimal, row_gross: Decimal, row_vat: Decimal) -> Decimal {
    if row_gross <= Decimal::ZERO || gross <= Decimal::ZERO {
        Decimal::ZERO
    } else if gross >= row_gross {
        row_vat
    } else {
        (gross * row_vat / row_gross).round_cents()
    }
}

fn split_within(amount: Decimal, caps: &[(VatGroupKind, Decimal)]) -> Vec<Decimal> {
    let total: Decimal = caps.iter().map(|(_, cap)| *cap).sum();
    if amount <= Decimal::ZERO || total <= Decimal::ZERO {
        return vec![Decimal::ZERO; caps.len()];
    }
    if amount >= total {
        return caps.iter().map(|(_, cap)| *cap).collect();
    }
    let mut parts = caps
        .iter()
        .map(|(_, cap)| (amount * *cap / total).round_cents().min(*cap))
        .collect::<Vec<_>>();
    let mut rest = amount - parts.iter().copied().sum::<Decimal>();
    let mut order = (0..caps.len()).collect::<Vec<_>>();
    order.sort_by_key(|index| caps[*index].0 == VatGroupKind::Passthrough);
    for index in order {
        if rest.is_zero() {
            break;
        }
        let room = caps[index].1 - parts[index];
        let take = if rest > Decimal::ZERO {
            rest.min(room)
        } else {
            rest.max(-parts[index])
        };
        parts[index] += take;
        rest -= take;
    }
    parts
}

pub fn advance_paid_rows(
    advance_rows: &[VatBreakdownRow],
    manual_splits: &[Vec<VatBreakdownRow>],
    cash: Decimal,
) -> Vec<VatBreakdownRow> {
    let capacity: Decimal = advance_rows.iter().map(|row| row.gross).sum();
    let cash = cash.round_cents().max(Decimal::ZERO).min(capacity);
    if manual_splits.is_empty() {
        return deducted_advance_rows(advance_rows, cash);
    }
    let fixed = advance_rows
        .iter()
        .map(|row| {
            let key = category_of(row);
            manual_splits
                .iter()
                .flatten()
                .filter(|part| category_of(part) == key)
                .map(|part| part.gross)
                .sum::<Decimal>()
                .min(row.gross)
                .max(Decimal::ZERO)
        })
        .collect::<Vec<_>>();
    let fixed_total: Decimal = fixed.iter().copied().sum();
    let paid = if cash <= fixed_total {
        let caps = advance_rows
            .iter()
            .zip(&fixed)
            .map(|(row, cap)| (row.kind, *cap))
            .collect::<Vec<_>>();
        split_within(cash, &caps)
    } else {
        let caps = advance_rows
            .iter()
            .zip(&fixed)
            .map(|(row, cap)| (row.kind, row.gross - *cap))
            .collect::<Vec<_>>();
        split_within(cash - fixed_total, &caps)
            .into_iter()
            .zip(&fixed)
            .map(|(part, cap)| part + *cap)
            .collect()
    };
    advance_rows
        .iter()
        .zip(paid)
        .filter(|(_, gross)| *gross > Decimal::ZERO)
        .map(|(row, gross)| {
            let vat = vat_share(gross, row.gross, row.vat);
            VatBreakdownRow {
                kind: row.kind,
                rate: row.rate,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect()
}

pub fn plan_allocation_rows(
    available: &[VatBreakdownRow],
    target_open: &[VatBreakdownRow],
    max: Decimal,
) -> Vec<VatBreakdownRow> {
    let caps = available
        .iter()
        .map(|row| {
            let key = category_of(row);
            let target = target_open
                .iter()
                .filter(|item| category_of(item) == key)
                .map(|item| item.gross)
                .sum::<Decimal>();
            (row.kind, row.gross.min(target).max(Decimal::ZERO))
        })
        .collect::<Vec<_>>();
    let parts = split_within(max.round_cents().max(Decimal::ZERO), &caps);
    available
        .iter()
        .zip(parts)
        .filter(|(_, gross)| *gross > Decimal::ZERO)
        .map(|(row, gross)| {
            let key = category_of(row);
            let target_vat = target_open
                .iter()
                .filter(|item| category_of(item) == key)
                .map(|item| item.vat)
                .sum::<Decimal>();
            let vat = vat_share(gross, row.gross, row.vat).min(target_vat.max(Decimal::ZERO));
            VatBreakdownRow {
                kind: key.0,
                rate: key.1,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect()
}

pub struct SetOffAdvance {
    pub available_rows: Option<Vec<VatBreakdownRow>>,
    pub available_gross: Decimal,
    pub rest_allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedSetOff {
    pub rows: Vec<VatBreakdownRow>,
    pub deduction: Decimal,
    pub rest_applied: Decimal,
}

pub fn plan_final_set_off(
    target_rows: &[VatBreakdownRow],
    total: Decimal,
    advances: &[SetOffAdvance],
) -> Vec<PlannedSetOff> {
    let mut target_open = target_rows.to_vec();
    let mut left = total.max(Decimal::ZERO);
    let mut plans = advances
        .iter()
        .map(|advance| {
            let max = advance.available_gross.min(left).max(Decimal::ZERO);
            let (rows, deduction) = match &advance.available_rows {
                _ if max <= Decimal::ZERO => (Vec::new(), Decimal::ZERO),
                Some(available) => {
                    let rows = plan_allocation_rows(available, &target_open, max);
                    let amount = rows.iter().map(|row| row.gross).sum::<Decimal>();
                    target_open = subtract_rows(&target_open, &rows);
                    (rows, amount)
                }
                None => (Vec::new(), max),
            };
            left -= deduction;
            PlannedSetOff {
                rows,
                deduction,
                rest_applied: Decimal::ZERO,
            }
        })
        .collect::<Vec<_>>();
    for (plan, advance) in plans.iter_mut().zip(advances) {
        if !advance.rest_allowed || left <= Decimal::ZERO {
            continue;
        }
        let rest = (advance.available_gross - plan.deduction)
            .min(left)
            .max(Decimal::ZERO);
        plan.rest_applied = rest;
        left -= rest;
    }
    plans
}

pub fn validate_payment_split(
    advance_rows: &[VatBreakdownRow],
    paid_before: &[VatBreakdownRow],
    amount: Decimal,
    parts: &[(Category, Decimal)],
) -> Result<Vec<VatBreakdownRow>, &'static str> {
    let mut rows = Vec::new();
    let mut seen = Vec::new();
    for (key, gross) in parts {
        if *gross < Decimal::ZERO || *gross != gross.round_cents() {
            return Err("A split part must be zero or more, in cents");
        }
        if seen.contains(key) {
            return Err("A VAT category appears twice in the split");
        }
        seen.push(*key);
        let Some(row) = advance_rows.iter().find(|row| category_of(row) == *key) else {
            return Err("The split names a VAT category the advance does not have");
        };
        let paid: Decimal = paid_before
            .iter()
            .filter(|item| category_of(item) == *key)
            .map(|item| item.gross)
            .sum();
        if *gross > row.gross - paid {
            return Err("A split part exceeds what its VAT category has open");
        }
        if gross.is_zero() {
            continue;
        }
        rows.push(part_row(row, paid_before, *gross));
    }
    if rows.iter().map(|row| row.gross).sum::<Decimal>() != amount.round_cents() {
        return Err("The split must add up to the payment amount");
    }
    Ok(rows)
}

pub fn advance_cash_targets(
    paid: &[VatBreakdownRow],
    retained_gross: Decimal,
) -> [(&'static str, Decimal, Decimal); 3] {
    let (mut service_gross, mut service_vat) = (Decimal::ZERO, Decimal::ZERO);
    let (mut passthrough_gross, mut passthrough_vat) = (Decimal::ZERO, Decimal::ZERO);
    for row in paid {
        if row.kind == VatGroupKind::Passthrough {
            passthrough_gross += row.gross;
            passthrough_vat += row.vat;
        } else {
            service_gross += row.gross;
            service_vat += row.vat;
        }
    }
    [
        ("service_revenue", service_gross, service_vat),
        (
            "cost_passthrough_revenue",
            passthrough_gross,
            passthrough_vat,
        ),
        (
            "patient_credit",
            retained_gross - service_gross - passthrough_gross,
            Decimal::ZERO,
        ),
    ]
}

fn part_row(
    row: &VatBreakdownRow,
    paid_before: &[VatBreakdownRow],
    gross: Decimal,
) -> VatBreakdownRow {
    let key = category_of(row);
    let (before_gross, before_vat) = paid_before
        .iter()
        .filter(|item| category_of(item) == key)
        .fold((Decimal::ZERO, Decimal::ZERO), |(gross, vat), item| {
            (gross + item.gross, vat + item.vat)
        });
    let vat = (vat_share(before_gross + gross, row.gross, row.vat) - before_vat)
        .max(Decimal::ZERO)
        .min(gross.max(Decimal::ZERO));
    VatBreakdownRow {
        kind: key.0,
        rate: key.1,
        net: gross - vat,
        vat,
        gross,
    }
}

pub fn pro_rata_payment_rows(
    advance_rows: &[VatBreakdownRow],
    paid_before: &[VatBreakdownRow],
    amount: Decimal,
) -> Vec<VatBreakdownRow> {
    let caps = advance_rows
        .iter()
        .map(|row| {
            let key = category_of(row);
            let paid: Decimal = paid_before
                .iter()
                .filter(|item| category_of(item) == key)
                .map(|item| item.gross)
                .sum();
            (row.kind, (row.gross - paid).max(Decimal::ZERO))
        })
        .collect::<Vec<_>>();
    let open: Decimal = caps.iter().map(|(_, cap)| *cap).sum();
    let parts = split_within(amount.round_cents().max(Decimal::ZERO).min(open), &caps);
    advance_rows
        .iter()
        .zip(parts)
        .filter(|(_, gross)| *gross > Decimal::ZERO)
        .map(|(row, gross)| part_row(row, paid_before, gross))
        .collect()
}

#[derive(Clone, Debug)]
pub struct AdvancePayment {
    pub id: Uuid,
    pub amount: Decimal,
    pub created_by: Uuid,
    pub rows: Option<Vec<VatBreakdownRow>>,
}

pub fn paid_rows(
    advance_rows: &[VatBreakdownRow],
    payments: &[AdvancePayment],
    cash: Decimal,
) -> Vec<VatBreakdownRow> {
    let stored = payments
        .iter()
        .filter_map(|payment| payment.rows.clone())
        .collect::<Vec<_>>();
    if stored.len() < payments.len() {
        return advance_paid_rows(advance_rows, &stored, cash);
    }
    let mut sum = Vec::new();
    for rows in &stored {
        add_rows(&mut sum, rows);
    }
    let paid = advance_rows
        .iter()
        .map(|row| {
            let key = category_of(row);
            let (gross, vat) = sum
                .iter()
                .filter(|item| category_of(item) == key)
                .fold((Decimal::ZERO, Decimal::ZERO), |(gross, vat), item| {
                    (gross + item.gross, vat + item.vat)
                });
            let gross = gross.min(row.gross).max(Decimal::ZERO);
            let vat = vat.min(row.vat).max(Decimal::ZERO).min(gross);
            VatBreakdownRow {
                kind: key.0,
                rate: key.1,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect::<Vec<_>>();
    let cash = cash.round_cents().max(Decimal::ZERO);
    let stored_total: Decimal = sum.iter().map(|row| row.gross).sum();
    let capped_total: Decimal = paid.iter().map(|row| row.gross).sum();
    let lost = (stored_total.min(cash) - capped_total).max(Decimal::ZERO);
    let paid = if lost > Decimal::ZERO {
        let rooms = advance_rows
            .iter()
            .zip(&paid)
            .map(|(row, part)| (row.kind, (row.gross - part.gross).max(Decimal::ZERO)))
            .collect::<Vec<_>>();
        advance_rows
            .iter()
            .zip(paid)
            .zip(split_within(lost, &rooms))
            .map(|((row, part), extra)| {
                if extra <= Decimal::ZERO {
                    return part;
                }
                let gross = part.gross + extra;
                let vat = (part.vat + vat_share(gross, row.gross, row.vat)
                    - vat_share(part.gross, row.gross, row.vat))
                .max(Decimal::ZERO)
                .min(row.vat)
                .min(gross);
                VatBreakdownRow {
                    kind: part.kind,
                    rate: part.rate,
                    net: gross - vat,
                    vat,
                    gross,
                }
            })
            .collect::<Vec<_>>()
    } else {
        paid
    };
    let total: Decimal = paid.iter().map(|row| row.gross).sum();
    if cash >= total {
        return paid
            .into_iter()
            .filter(|row| row.gross > Decimal::ZERO)
            .collect();
    }
    let caps = paid
        .iter()
        .map(|row| (row.kind, row.gross))
        .collect::<Vec<_>>();
    paid.iter()
        .zip(split_within(cash, &caps))
        .filter(|(_, gross)| *gross > Decimal::ZERO)
        .map(|(row, gross)| {
            let vat = vat_share(gross, row.gross, row.vat);
            VatBreakdownRow {
                kind: row.kind,
                rate: row.rate,
                net: gross - vat,
                vat,
                gross,
            }
        })
        .collect()
}

pub fn legacy_payment_rows(
    advance_rows: &[VatBreakdownRow],
    payments: &[AdvancePayment],
    cash: Decimal,
) -> Vec<(Uuid, Vec<VatBreakdownRow>)> {
    let stored = payments
        .iter()
        .filter_map(|payment| payment.rows.clone())
        .collect::<Vec<_>>();
    let mut fixed = Vec::new();
    for rows in &stored {
        add_rows(&mut fixed, rows);
    }
    let reading = advance_paid_rows(advance_rows, &stored, cash);
    let mut rest = subtract_rows(&reading, &fixed);
    rest.retain(|row| row.gross > Decimal::ZERO);
    payments
        .iter()
        .filter(|payment| payment.rows.is_none())
        .map(|payment| {
            let part = deducted_advance_rows(&rest, payment.amount);
            rest = subtract_rows(&rest, &part);
            rest.retain(|row| row.gross > Decimal::ZERO);
            (payment.id, part)
        })
        .collect()
}

pub async fn advance_rows(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<Vec<VatBreakdownRow>, sqlx::Error> {
    let Some(row) = sqlx::query(
        "SELECT line_items, total_net, total_vat, total_gross FROM invoices WHERE id = $1",
    )
    .bind(advance_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Vec::new());
    };
    let mut line_items = row.try_get::<Value, _>("line_items")?;
    if !credit_notes::line_snapshot_carries_total(
        &line_items,
        row.try_get::<Decimal, _>("total_gross")?,
    ) {
        line_items = json!([{
            "line_net": row.try_get::<Decimal, _>("total_net")?.to_string(),
            "line_vat": row.try_get::<Decimal, _>("total_vat")?.to_string(),
            "line_gross": row.try_get::<Decimal, _>("total_gross")?.to_string(),
        }]);
    }
    let credits = credit_notes::load_active_credits(conn, advance_id).await?;
    Ok(advance_vat_rows(&line_items, &credits))
}

pub async fn settlement_rows(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    let Some(row) = sqlx::query("SELECT line_items, total_gross FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let line_items = row.try_get::<Value, _>("line_items")?;
    if !credit_notes::line_snapshot_carries_total(
        &line_items,
        row.try_get::<Decimal, _>("total_gross")?,
    ) {
        return Ok(None);
    }
    let credits = credit_notes::load_active_credits(conn, invoice_id).await?;
    Ok(Some(advance_vat_rows(&line_items, &credits)))
}

#[derive(Clone, Debug)]
pub struct AllocationRows {
    pub advance_invoice_id: Uuid,
    pub rows: Vec<VatBreakdownRow>,
}

pub async fn allocation_rows(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    by_advance: bool,
) -> Result<Vec<AllocationRows>, sqlx::Error> {
    let sql = if by_advance {
        "SELECT advance_invoice_id, amount_gross, vat_rows FROM invoice_prepayment_allocations
         WHERE advance_invoice_id = $1 ORDER BY created_at, id"
    } else {
        "SELECT advance_invoice_id, amount_gross, vat_rows FROM invoice_prepayment_allocations
         WHERE target_invoice_id = $1 ORDER BY created_at, id"
    };
    let rows = sqlx::query(sql)
        .bind(invoice_id)
        .fetch_all(&mut *conn)
        .await?;
    let mut legacy = BTreeMap::<Uuid, Vec<VatBreakdownRow>>::new();
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let advance_invoice_id = row.try_get::<Uuid, _>("advance_invoice_id")?;
        let amount_gross = row.try_get::<Decimal, _>("amount_gross")?;
        let stored = row
            .try_get::<Option<Value>, _>("vat_rows")?
            .and_then(|value| rows_from_json(&value));
        let rows = match stored {
            Some(rows) => rows,
            None => {
                let rows = match legacy.entry(advance_invoice_id) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(advance_rows(conn, advance_invoice_id).await?)
                    }
                };
                deducted_advance_rows(rows, amount_gross)
            }
        };
        result.push(AllocationRows {
            advance_invoice_id,
            rows,
        });
    }
    Ok(result)
}

pub async fn advance_payments(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<Vec<AdvancePayment>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT payment.id, payment.amount_gross, payment.created_by, split.rows
           FROM invoice_payment_transactions payment
           LEFT JOIN invoice_payment_category_splits split
             ON split.payment_transaction_id = payment.id
           WHERE payment.invoice_id = $1
             AND payment.transaction_type = 'payment'
             AND NOT EXISTS (
                 SELECT 1 FROM invoice_payment_transactions reversal
                 WHERE reversal.reverses_transaction_id = payment.id
                   AND reversal.transaction_type = 'reversal'
             )
           ORDER BY payment.created_at, payment.id"#,
    )
    .bind(advance_id)
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(AdvancePayment {
                id: row.try_get("id")?,
                amount: row.try_get("amount_gross")?,
                created_by: row.try_get("created_by")?,
                rows: row
                    .try_get::<Option<Value>, _>("rows")?
                    .and_then(|value| rows_from_json(&value)),
            })
        })
        .collect()
}

async fn advance_cash(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<(Decimal, Decimal), sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT COALESCE((SELECT SUM(CASE WHEN payment.transaction_type = 'payment'
                                            THEN payment.amount_gross ELSE -payment.amount_gross END)
                            FROM invoice_payment_transactions payment
                            WHERE payment.invoice_id = invoice.id), 0)
                  - COALESCE((SELECT SUM(CASE WHEN refund.transaction_type = 'refund'
                                              THEN refund.amount_gross ELSE -refund.amount_gross END)
                              FROM invoice_refund_transactions refund
                              WHERE refund.invoice_id = invoice.id), 0) AS cash,
                  invoice.total_gross - invoice.credited_amount AS capacity
           FROM invoices invoice WHERE invoice.id = $1"#,
    )
    .bind(advance_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(match row {
        Some(row) => (row.try_get("cash")?, row.try_get("capacity")?),
        None => (Decimal::ZERO, Decimal::ZERO),
    })
}

fn capped_cash(cash: Decimal, capacity: Decimal) -> Decimal {
    cash.min(capacity).max(Decimal::ZERO)
}

pub async fn advance_paid(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<(Vec<VatBreakdownRow>, Vec<VatBreakdownRow>), sqlx::Error> {
    advance_paid_excluding(conn, advance_id, None).await
}

pub async fn advance_paid_excluding(
    conn: &mut PgConnection,
    advance_id: Uuid,
    exclude_payment_id: Option<Uuid>,
) -> Result<(Vec<VatBreakdownRow>, Vec<VatBreakdownRow>), sqlx::Error> {
    let rows = advance_rows(conn, advance_id).await?;
    let (mut cash, capacity) = advance_cash(conn, advance_id).await?;
    let mut payments = advance_payments(conn, advance_id).await?;
    if let Some(excluded_id) = exclude_payment_id
        && let Some(pos) = payments.iter().position(|p| p.id == excluded_id)
    {
        let excluded = payments.remove(pos);
        cash -= excluded.amount;
    }
    let paid = paid_rows(&rows, &payments, capped_cash(cash, capacity));
    Ok((rows, paid))
}

async fn is_categorised_advance(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let is_advance = sqlx::query_scalar::<_, bool>(
        "SELECT invoice_type = 'advance' FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or(false);
    Ok(is_advance && settlement_rows(conn, invoice_id).await?.is_some())
}

pub async fn freeze_advance_payment(
    conn: &mut PgConnection,
    advance_id: Uuid,
    payment_id: Uuid,
) -> Result<(), sqlx::Error> {
    if !is_categorised_advance(conn, advance_id).await? {
        return Ok(());
    }
    let rows = advance_rows(conn, advance_id).await?;
    let (cash, capacity) = advance_cash(conn, advance_id).await?;
    let mut payments = advance_payments(conn, advance_id).await?;
    let Some(index) = payments.iter().position(|payment| payment.id == payment_id) else {
        return Ok(());
    };
    let payment = payments.remove(index);
    let cash_before = capped_cash(cash - payment.amount, capacity);
    for (id, split) in legacy_payment_rows(&rows, &payments, cash_before) {
        let Some(earlier) = payments.iter_mut().find(|item| item.id == id) else {
            continue;
        };
        insert_frozen_split(conn, advance_id, id, &split, earlier.created_by).await?;
        earlier.rows = Some(split);
    }
    if payment.rows.is_none() {
        let paid_before = paid_rows(&rows, &payments, cash_before);
        let split = pro_rata_payment_rows(&rows, &paid_before, payment.amount);
        insert_frozen_split(conn, advance_id, payment.id, &split, payment.created_by).await?;
    }
    Ok(())
}

async fn insert_frozen_split(
    conn: &mut PgConnection,
    advance_id: Uuid,
    payment_id: Uuid,
    rows: &[VatBreakdownRow],
    created_by: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO invoice_payment_category_splits (
                payment_transaction_id, invoice_id, rows, created_by, manual
           ) VALUES ($1, $2, $3, $4, FALSE)"#,
    )
    .bind(payment_id)
    .bind(advance_id)
    .bind(rows_to_json(rows))
    .bind(created_by)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn advance_booking_rows(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    if !is_categorised_advance(conn, invoice_id).await? {
        return Ok(None);
    }
    let payments = advance_payments(conn, invoice_id).await?;
    if payments.iter().all(|payment| payment.rows.is_none()) {
        return Ok(None);
    }
    let rows = advance_rows(conn, invoice_id).await?;
    let (cash, capacity) = advance_cash(conn, invoice_id).await?;
    Ok(Some(paid_rows(
        &rows,
        &payments,
        capped_cash(cash, capacity),
    )))
}

pub async fn advance_available_rows(
    conn: &mut PgConnection,
    advance_id: Uuid,
) -> Result<Vec<VatBreakdownRow>, sqlx::Error> {
    let (_, paid) = advance_paid(conn, advance_id).await?;
    let mut allocated = Vec::new();
    for allocation in allocation_rows(conn, advance_id, true).await? {
        add_rows(&mut allocated, &allocation.rows);
    }
    let mut rows = subtract_rows(&paid, &allocated);
    rows.retain(|row| row.gross > Decimal::ZERO);
    Ok(rows)
}

pub async fn target_open_rows(
    conn: &mut PgConnection,
    target_id: Uuid,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    let Some(rows) = settlement_rows(conn, target_id).await? else {
        return Ok(None);
    };
    let mut deducted = Vec::new();
    for allocation in allocation_rows(conn, target_id, false).await? {
        add_rows(&mut deducted, &allocation.rows);
    }
    Ok(Some(subtract_rows(&rows, &deducted)))
}

pub async fn plan_allocation(
    conn: &mut PgConnection,
    advance_id: Uuid,
    target_id: Uuid,
    max: Decimal,
) -> Result<Option<Vec<VatBreakdownRow>>, sqlx::Error> {
    Ok(plan_allocation_detail(conn, advance_id, target_id, max)
        .await?
        .map(|plan| plan.rows))
}

pub struct AllocationPlan {
    pub rows: Vec<VatBreakdownRow>,
    pub available_gross: Decimal,
    pub target_open_gross: Decimal,
}

pub async fn plan_allocation_detail(
    conn: &mut PgConnection,
    advance_id: Uuid,
    target_id: Uuid,
    max: Decimal,
) -> Result<Option<AllocationPlan>, sqlx::Error> {
    let Some(target_open) = target_open_rows(conn, target_id).await? else {
        return Ok(None);
    };
    if settlement_rows(conn, advance_id).await?.is_none() {
        return Ok(None);
    }
    let available = advance_available_rows(conn, advance_id).await?;
    Ok(Some(AllocationPlan {
        rows: plan_allocation_rows(&available, &target_open, max),
        available_gross: available.iter().map(|row| row.gross).sum(),
        target_open_gross: target_open.iter().map(|row| row.gross).sum(),
    }))
}

pub async fn insert_allocation(
    conn: &mut PgConnection,
    request_id: Uuid,
    advance_id: Uuid,
    target_id: Uuid,
    amount: Decimal,
    rows: Option<&[VatBreakdownRow]>,
    actor_id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let allocation_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_prepayment_allocations (
                request_id, advance_invoice_id, target_invoice_id, amount_gross, created_by,
                vat_rows
           ) VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id"#,
    )
    .bind(request_id)
    .bind(advance_id)
    .bind(target_id)
    .bind(amount)
    .bind(actor_id)
    .bind(rows.map(rows_to_json))
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query(
        r#"INSERT INTO invoice_prepayment_allocation_requests (
                target_invoice_id, request_id, advance_invoice_id, amount_gross,
                allocation_id, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6)"#,
    )
    .bind(target_id)
    .bind(request_id)
    .bind(advance_id)
    .bind(amount)
    .bind(allocation_id)
    .bind(actor_id)
    .execute(&mut *conn)
    .await?;
    Ok(allocation_id)
}

pub async fn lock_order_advances(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('invoice-order-advances:' || $1::text, 0))",
    )
    .bind(order_id)
    .execute(conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(value: &str) -> Decimal {
        value.parse().unwrap()
    }

    fn row(kind: VatGroupKind, rate: &str, vat: &str, gross: &str) -> VatBreakdownRow {
        VatBreakdownRow {
            kind,
            rate: dec(rate),
            net: dec(gross) - dec(vat),
            vat: dec(vat),
            gross: dec(gross),
        }
    }

    #[test]
    fn a_deduction_never_exceeds_a_category_of_the_final_invoice() {
        let available = [
            row(VatGroupKind::Taxed, "19", "290.70", "1820.70"),
            row(VatGroupKind::ZeroRated, "0", "0", "1100"),
            row(VatGroupKind::Passthrough, "0", "0", "1039.65"),
        ];
        let target = [
            row(VatGroupKind::Taxed, "19", "145.35", "910.35"),
            row(VatGroupKind::ZeroRated, "0", "0", "550"),
            row(VatGroupKind::Passthrough, "0", "0", "2000"),
        ];
        let plan = plan_allocation_rows(&available, &target, dec("3460.35"));
        assert_eq!(plan[0].gross, dec("910.35"));
        assert_eq!(plan[0].vat, dec("145.35"));
        assert_eq!(plan[1].gross, dec("550"));
        assert_eq!(plan[2].gross, dec("1039.65"));
        assert_eq!(
            plan.iter().map(|row| row.gross).sum::<Decimal>(),
            dec("2500.00")
        );
    }

    #[test]
    fn the_paid_rest_no_category_takes_is_set_off_as_a_payment() {
        let target = [
            row(VatGroupKind::Taxed, "19", "124.45", "779.45"),
            row(VatGroupKind::ZeroRated, "0", "0", "550"),
            row(VatGroupKind::Passthrough, "0", "0", "2000"),
        ];
        let advance = SetOffAdvance {
            available_rows: Some(vec![
                row(VatGroupKind::Taxed, "19", "57.84", "362.23"),
                row(VatGroupKind::ZeroRated, "0", "0", "637.77"),
            ]),
            available_gross: dec("1000"),
            rest_allowed: true,
        };
        let plan = plan_final_set_off(&target, dec("3329.45"), &[advance]);
        assert_eq!(plan[0].deduction, dec("912.23"));
        assert_eq!(plan[0].rest_applied, dec("87.77"));
        let due = dec("3329.45") - plan[0].deduction - plan[0].rest_applied;
        assert_eq!(due, dec("2329.45"));

        let other = SetOffAdvance {
            available_rows: Some(vec![row(VatGroupKind::ZeroRated, "0", "0", "637.77")]),
            available_gross: dec("637.77"),
            rest_allowed: false,
        };
        let plan = plan_final_set_off(&target, dec("3329.45"), &[other]);
        assert_eq!(plan[0].deduction, dec("550"));
        assert_eq!(plan[0].rest_applied, Decimal::ZERO);

        let small = [row(VatGroupKind::Taxed, "19", "15.97", "100")];
        let advance = SetOffAdvance {
            available_rows: Some(vec![row(VatGroupKind::ZeroRated, "0", "0", "300")]),
            available_gross: dec("300"),
            rest_allowed: true,
        };
        let plan = plan_final_set_off(&small, dec("100"), &[advance]);
        assert_eq!(plan[0].deduction, Decimal::ZERO);
        assert_eq!(plan[0].rest_applied, dec("100"));
    }

    #[test]
    fn a_smaller_amount_is_shared_within_the_limits() {
        let available = [
            row(VatGroupKind::Taxed, "19", "19", "119"),
            row(VatGroupKind::Passthrough, "0", "0", "300"),
        ];
        let target = [
            row(VatGroupKind::Taxed, "19", "19", "119"),
            row(VatGroupKind::Passthrough, "0", "0", "300"),
        ];
        let plan = plan_allocation_rows(&available, &target, dec("200"));
        assert_eq!(
            plan.iter().map(|row| row.gross).sum::<Decimal>(),
            dec("200")
        );
        assert!(plan.iter().all(|row| row.gross <= dec("300")));
        let whole = plan_allocation_rows(&available, &target, dec("1000"));
        assert_eq!(whole, available.to_vec());
    }

    #[test]
    fn a_manual_payment_split_counts_as_set_and_the_rest_goes_pro_rata() {
        let advance = [
            row(VatGroupKind::Taxed, "19", "19", "119"),
            row(VatGroupKind::ZeroRated, "0", "0", "550"),
            row(VatGroupKind::Passthrough, "0", "0", "300"),
        ];
        let split = vec![
            row(VatGroupKind::Taxed, "19", "0", "119"),
            row(VatGroupKind::ZeroRated, "0", "0", "550"),
        ];
        let paid = advance_paid_rows(&advance, std::slice::from_ref(&split), dec("669"));
        assert_eq!(paid.len(), 2);
        assert_eq!(paid[0].gross, dec("119"));
        assert_eq!(paid[0].vat, dec("19"));
        assert_eq!(paid[1].gross, dec("550"));
        let pro_rata = advance_paid_rows(&advance, &[], dec("669"));
        assert_eq!(pro_rata, deducted_advance_rows(&advance, dec("669")));
        let paid = advance_paid_rows(&advance, &[split], dec("969"));
        assert_eq!(paid, advance.to_vec());
    }

    fn payment(amount: &str, rows: Option<Vec<VatBreakdownRow>>) -> AdvancePayment {
        AdvancePayment {
            id: Uuid::new_v4(),
            amount: dec(amount),
            created_by: Uuid::nil(),
            rows,
        }
    }

    fn a1_advance() -> Vec<VatBreakdownRow> {
        vec![
            row(VatGroupKind::Taxed, "19", "75.59", "473.42"),
            row(VatGroupKind::ZeroRated, "0", "0", "326.58"),
        ]
    }

    #[test]
    fn a_manual_split_after_a_pro_rata_payment_is_kept_as_entered() {
        let advance = a1_advance();
        let first = pro_rata_payment_rows(&advance, &[], dec("300"));
        assert_eq!(first[0].gross, dec("177.53"));
        assert_eq!(first[0].vat, dec("28.35"));
        assert_eq!(first[1].gross, dec("122.47"));
        let manual = validate_payment_split(
            &advance,
            &first,
            dec("200"),
            &[
                (category_for(false, dec("19")), dec("50")),
                (category_for(false, Decimal::ZERO), dec("150")),
            ],
        )
        .unwrap();
        assert_eq!(manual[0].gross, dec("50"));
        assert_eq!(manual[0].vat, dec("7.98"));
        let payments = [payment("300", Some(first)), payment("200", Some(manual))];
        let paid = paid_rows(&advance, &payments, dec("500"));
        assert_eq!(paid[0].gross, dec("227.53"));
        assert_eq!(paid[0].vat, dec("36.33"));
        assert_eq!(paid[1].gross, dec("272.47"));
        let rest = pro_rata_payment_rows(&advance, &paid, dec("300"));
        let payments = [
            payments[0].clone(),
            payments[1].clone(),
            payment("300", Some(rest)),
        ];
        assert_eq!(paid_rows(&advance, &payments, dec("800")), advance);
    }

    #[test]
    fn a_pro_rata_payment_after_a_manual_split_takes_what_is_open() {
        let advance = vec![
            row(VatGroupKind::Taxed, "19", "94.49", "591.78"),
            row(VatGroupKind::ZeroRated, "0", "0", "408.22"),
        ];
        let manual = vec![row(VatGroupKind::ZeroRated, "0", "0", "300")];
        let next = pro_rata_payment_rows(&advance, &manual, dec("200"));
        assert_eq!(
            next.iter().map(|row| row.gross).sum::<Decimal>(),
            dec("200")
        );
        let payments = [
            payment("300", Some(manual)),
            payment("200", Some(next.clone())),
        ];
        let paid = paid_rows(&advance, &payments, dec("500"));
        let zero = paid
            .iter()
            .find(|row| row.kind == VatGroupKind::ZeroRated)
            .unwrap();
        let next_zero = next
            .iter()
            .find(|row| row.kind == VatGroupKind::ZeroRated)
            .unwrap();
        assert_eq!(zero.gross, dec("300") + next_zero.gross);
    }

    #[test]
    fn legacy_payments_freeze_to_the_former_reading() {
        let advance = a1_advance();
        let manual = vec![
            row(VatGroupKind::Taxed, "19", "7.98", "50"),
            row(VatGroupKind::ZeroRated, "0", "0", "150"),
        ];
        let payments = [payment("300", None), payment("200", Some(manual.clone()))];
        let former = advance_paid_rows(&advance, std::slice::from_ref(&manual), dec("500"));
        let frozen = legacy_payment_rows(&advance, &payments, dec("500"));
        assert_eq!(frozen.len(), 1);
        let payments = [
            payment("300", Some(frozen[0].1.clone())),
            payment("200", Some(manual)),
        ];
        assert_eq!(paid_rows(&advance, &payments, dec("500")), former);
        let payments = [payment("300", None), payment("100", None)];
        let frozen = legacy_payment_rows(&advance, &payments, dec("400"));
        let payments = frozen
            .into_iter()
            .map(|(_, rows)| payment("0", Some(rows)))
            .collect::<Vec<_>>();
        assert_eq!(
            paid_rows(&advance, &payments, dec("400")),
            deducted_advance_rows(&advance, dec("400"))
        );
    }

    #[test]
    fn cash_above_a_credited_category_moves_to_the_others() {
        let advance = a1_advance();
        let first = pro_rata_payment_rows(&advance, &[], dec("300"));
        let manual = vec![
            row(VatGroupKind::Taxed, "19", "7.98", "50"),
            row(VatGroupKind::ZeroRated, "0", "0", "150"),
        ];
        let payments = [payment("300", Some(first)), payment("200", Some(manual))];
        let credited = vec![
            row(VatGroupKind::Taxed, "19", "75.59", "473.42"),
            row(VatGroupKind::ZeroRated, "0", "0", "226.58"),
        ];
        let paid = paid_rows(&credited, &payments, dec("500"));
        assert_eq!(
            paid.iter().map(|row| row.gross).sum::<Decimal>(),
            dec("500")
        );
        assert_eq!(paid[1].gross, dec("226.58"));
        assert_eq!(paid[0].gross, dec("273.42"));
    }

    #[test]
    fn refunded_cash_shrinks_every_category_alike() {
        let advance = a1_advance();
        let first = pro_rata_payment_rows(&advance, &[], dec("400"));
        let paid = paid_rows(&advance, &[payment("400", Some(first))], dec("200"));
        assert_eq!(
            paid.iter().map(|row| row.gross).sum::<Decimal>(),
            dec("200")
        );
    }

    #[test]
    fn rows_survive_the_json_round_trip() {
        let rows = vec![
            row(VatGroupKind::Taxed, "19.00", "19", "119"),
            row(VatGroupKind::Passthrough, "0", "0", "300"),
        ];
        let back = rows_from_json(&rows_to_json(&rows)).unwrap();
        assert_eq!(back[0].rate, dec("19"));
        assert_eq!(back[1].gross, dec("300"));
        assert_eq!(category_of(&back[0]), category_of(&rows[0]));
    }
}
