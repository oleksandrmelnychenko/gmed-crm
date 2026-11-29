//! Credit notes (Rechnungskorrekturen) per invoice line and per VAT rate.
//!
//! A credit note reduces selected invoice lines, so its VAT follows the rates
//! of those lines: crediting a 0 % pass-through hotel line credits no VAT,
//! crediting a 19 % service credits 19 % VAT. Staff either pick lines (in full
//! or with a partial gross amount per line) or credit an amount within one
//! VAT rate, which is spread over that rate's lines by their remaining amount.
//!
//! Credit notes created before line-level credits (`legacy_pro_rata`) carry no
//! lines; for the remaining amount per line they count as spread pro rata over
//! the invoice lines, which is how their VAT was computed.

use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::str::FromStr;

use crate::money::{self, CommercialRounding};

pub(crate) const CREDIT_MODE_LINES: &str = "lines";
pub(crate) const CREDIT_MODE_VAT_RATE: &str = "vat_rate";
pub(crate) const CREDIT_MODE_LEGACY: &str = "legacy_pro_rata";

fn json_decimal(item: &Value, key: &str) -> Option<Decimal> {
    match item.get(key)? {
        Value::String(text) => Decimal::from_str(text.trim()).ok(),
        Value::Number(number) => Decimal::from_str(&number.to_string()).ok(),
        _ => None,
    }
}

fn share(amount: Decimal, part: Decimal, total: Decimal) -> Decimal {
    if amount.is_zero() || part.is_zero() || total.is_zero() {
        Decimal::ZERO
    } else {
        money::round_cents(amount * part / total)
    }
}

/// One invoice line with what active credit notes already took from it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CreditableLine {
    pub index: usize,
    pub description: String,
    pub quantity: Option<Decimal>,
    pub unit_price: Option<Decimal>,
    /// Rate printed on the line; lines of old invoices without a rate use the
    /// rate implied by their VAT and net amounts.
    pub vat_rate: Decimal,
    pub is_cost_passthrough: bool,
    /// The line's discount in percent (owner 2026-11-18).
    pub discount_percent: Decimal,
    pub net: Decimal,
    pub vat: Decimal,
    pub gross: Decimal,
    pub credited_net: Decimal,
    pub credited_vat: Decimal,
    pub credited_gross: Decimal,
    /// Invoice-level remaining creditable gross cap (`(total_gross - credited).max(0)`),
    /// ensuring negative lines on the invoice cannot inflate creditable totals
    /// beyond the invoice's remaining net total.
    pub invoice_remaining_gross: Option<Decimal>,
}

impl CreditableLine {
    fn own_remaining_gross(&self) -> Decimal {
        (self.gross - self.credited_gross).max(Decimal::ZERO)
    }

    pub fn remaining_gross(&self) -> Decimal {
        let own = self.own_remaining_gross();
        match self.invoice_remaining_gross {
            Some(cap) => own.min(cap.max(Decimal::ZERO)),
            None => own,
        }
    }

    pub fn remaining_vat(&self) -> Decimal {
        let own_gross = self.own_remaining_gross();
        let own_vat = (self.vat - self.credited_vat).max(Decimal::ZERO);
        let remaining = self.remaining_gross();
        if remaining >= own_gross {
            own_vat
        } else {
            share(remaining, own_vat, own_gross).min(remaining)
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "line_index": self.index,
            "description": self.description,
            "quantity": self.quantity.map(money::money_string),
            "unit_price": self.unit_price.map(money::money_string),
            "vat_rate": self.vat_rate.normalize().to_string(),
            "is_cost_passthrough": self.is_cost_passthrough,
            "discount_percent": (self.discount_percent > Decimal::ZERO)
                .then(|| money::money_string(self.discount_percent)),
            "line_net": money::money_string(self.net),
            "line_vat": money::money_string(self.vat),
            "line_gross": money::money_string(self.gross),
            "credited_net": money::money_string(self.credited_net),
            "credited_gross": money::money_string(self.credited_gross),
            "remaining_gross": money::money_string(self.remaining_gross()),
            "remaining_vat": money::money_string(self.remaining_vat()),
        })
    }
}

/// An active (not reversed) credit note of the invoice.
#[derive(Debug, Clone)]
pub(crate) struct ExistingCredit {
    pub vat: Decimal,
    pub gross: Decimal,
    /// Credited lines; `None` for a legacy pro-rata credit note.
    pub lines: Option<Vec<CreditNoteLine>>,
}

/// One credited line as stored in `invoice_credit_note_transactions.line_items`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CreditNoteLine {
    pub invoice_line_index: usize,
    pub description: String,
    /// Quantity and unit price are set when the whole line is credited.
    pub quantity: Option<Decimal>,
    pub unit_price: Option<Decimal>,
    pub vat_rate: Decimal,
    pub is_cost_passthrough: bool,
    /// The line's discount in percent when the whole discounted line is
    /// credited (QA2 S3: the Storno printed «— —» and no «Rabatt»).
    pub discount_percent: Decimal,
    pub net: Decimal,
    pub vat: Decimal,
    pub gross: Decimal,
}

impl CreditNoteLine {
    /// The «Rabatt» of a whole credited line: amount = list net − net.
    pub fn discount_amount(&self) -> Option<Decimal> {
        let (Some(quantity), Some(unit_price)) = (self.quantity, self.unit_price) else {
            return None;
        };
        (self.discount_percent > Decimal::ZERO)
            .then(|| money::line_discount_amount(quantity, unit_price, self.discount_percent))
    }

    pub fn to_json(&self) -> Value {
        json!({
            "invoice_line_index": self.invoice_line_index,
            "description": self.description,
            "quantity": self.quantity.map(money::money_string),
            "unit_price": self.unit_price.map(money::money_string),
            "vat_rate": self.vat_rate.normalize().to_string(),
            "is_cost_passthrough": self.is_cost_passthrough,
            "discount_percent": (self.discount_percent > Decimal::ZERO)
                .then(|| money::money_string(self.discount_percent)),
            "line_net": money::money_string(self.net),
            "line_vat": money::money_string(self.vat),
            "line_gross": money::money_string(self.gross),
        })
    }

    pub fn from_json(item: &Value) -> Option<Self> {
        Some(Self {
            invoice_line_index: usize::try_from(item.get("invoice_line_index")?.as_u64()?).ok()?,
            description: item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            quantity: json_decimal(item, "quantity"),
            unit_price: json_decimal(item, "unit_price"),
            vat_rate: json_decimal(item, "vat_rate").unwrap_or(Decimal::ZERO),
            is_cost_passthrough: crate::money::json_line_pass_through(&item),
            discount_percent: money::json_discount_percent(item),
            net: json_decimal(item, "line_net").unwrap_or(Decimal::ZERO),
            vat: json_decimal(item, "line_vat").unwrap_or(Decimal::ZERO),
            gross: json_decimal(item, "line_gross").unwrap_or(Decimal::ZERO),
        })
    }
}

/// Parses stored credited lines; `None` when the column is NULL (legacy).
pub(crate) fn parse_credit_note_lines(value: Option<&Value>) -> Option<Vec<CreditNoteLine>> {
    let items = value?.as_array()?;
    Some(items.iter().filter_map(CreditNoteLine::from_json).collect())
}

/// Net, VAT and gross per VAT rate of credited lines, ascending by rate.
pub(crate) fn vat_breakdown(lines: &[CreditNoteLine]) -> Vec<(Decimal, Decimal, Decimal, Decimal)> {
    let mut rates: Vec<(Decimal, Decimal, Decimal, Decimal)> = Vec::new();
    for line in lines {
        let rate = line.vat_rate.normalize();
        match rates.iter_mut().find(|(existing, ..)| *existing == rate) {
            Some((_, net, vat, gross)) => {
                *net += line.net;
                *vat += line.vat;
                *gross += line.gross;
            }
            None => rates.push((rate, line.net, line.vat, line.gross)),
        }
    }
    rates.sort_by_key(|entry| entry.0);
    rates
}

pub(crate) fn vat_breakdown_json(lines: &[CreditNoteLine]) -> Value {
    Value::Array(
        vat_breakdown(lines)
            .into_iter()
            .map(|(rate, net, vat, gross)| {
                json!({
                    "vat_rate": rate.to_string(),
                    "net": money::money_string(net),
                    "vat": money::money_string(vat),
                    "gross": money::money_string(gross),
                })
            })
            .collect(),
    )
}

fn effective_vat_rate(item: &Value, net: Decimal, vat: Decimal) -> Decimal {
    if let Some(rate) = json_decimal(item, "vat_rate") {
        return rate.round_commercial(2).normalize();
    }
    if net > Decimal::ZERO {
        (vat * Decimal::ONE_HUNDRED / net)
            .round_commercial(2)
            .normalize()
    } else {
        Decimal::ZERO
    }
}

/// Invoice lines with what active credit notes already credited on each.
pub(crate) fn creditable_lines(
    line_items: &Value,
    credits: &[ExistingCredit],
) -> Vec<CreditableLine> {
    let mut lines = line_items
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let gross = json_decimal(item, "line_gross").unwrap_or(Decimal::ZERO);
            let vat = json_decimal(item, "line_vat").unwrap_or(Decimal::ZERO);
            let net = json_decimal(item, "line_net").unwrap_or(gross - vat);
            // A discounted line (owner 2026-11-18) keeps quantity and list
            // price: its discount is credited and printed with it (QA2 S3).
            let discount_percent = money::json_discount_percent(item);
            CreditableLine {
                index,
                description: item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
                quantity: json_decimal(item, "quantity"),
                unit_price: json_decimal(item, "unit_price"),
                vat_rate: effective_vat_rate(item, net, vat),
                is_cost_passthrough: crate::money::json_line_pass_through(&item),
                discount_percent,
                net,
                vat,
                gross,
                credited_net: Decimal::ZERO,
                credited_vat: Decimal::ZERO,
                credited_gross: Decimal::ZERO,
                invoice_remaining_gross: None,
            }
        })
        .collect::<Vec<_>>();

    let total_gross: Decimal = lines.iter().map(|line| line.gross).sum();
    let total_credited: Decimal = credits.iter().map(|credit| credit.gross).sum();
    for credit in credits {
        match &credit.lines {
            Some(credited) => {
                for credited_line in credited {
                    if let Some(line) = lines.get_mut(credited_line.invoice_line_index) {
                        line.credited_net += credited_line.net;
                        line.credited_vat += credited_line.vat;
                        line.credited_gross += credited_line.gross;
                    }
                }
            }
            None => {
                // Legacy pro-rata credit: spread by line gross, the last line
                // takes the rounding remainder.
                let count = lines.len();
                let mut left_gross = credit.gross;
                let mut left_vat = credit.vat;
                for (position, line) in lines.iter_mut().enumerate() {
                    let (gross, vat) = if position + 1 == count {
                        (left_gross, left_vat)
                    } else {
                        (
                            share(credit.gross, line.gross, total_gross),
                            share(credit.vat, line.gross, total_gross),
                        )
                    };
                    left_gross -= gross;
                    left_vat -= vat;
                    line.credited_gross += gross;
                    line.credited_vat += vat;
                    line.credited_net += gross - vat;
                }
            }
        }
    }
    let invoice_remaining = (total_gross - total_credited).max(Decimal::ZERO);
    for line in &mut lines {
        line.invoice_remaining_gross = Some(invoice_remaining);
    }
    lines
}

fn invoice_remaining_cap(lines: &[CreditableLine]) -> Option<Decimal> {
    lines
        .iter()
        .filter_map(|line| line.invoice_remaining_gross)
        .min()
}

/// Whether an invoice's line snapshot carries the amounts its totals were
/// built from: every line names its gross amount and together they make the
/// invoice total (a cent of rounding per line). Old snapshots (seeded or
/// early advance invoices, QA D-55/D-56) keep only a `total_gross` per line
/// or no amounts at all: their lines cannot take a credit, so credits on
/// them go by amount with the invoice's own VAT split
/// ([`CreditNotePlan::without_lines`]).
pub(crate) fn line_snapshot_carries_total(line_items: &Value, total_gross: Decimal) -> bool {
    let Some(items) = line_items.as_array().filter(|items| !items.is_empty()) else {
        return false;
    };
    let mut sum = Decimal::ZERO;
    for item in items {
        match json_decimal(item, "line_gross") {
            Some(gross) => sum += gross,
            None => return false,
        }
    }
    let tolerance = Decimal::new(1, 2) * Decimal::from(items.len());
    (sum - total_gross).abs() <= tolerance
}

/// [`creditable_lines`] of an invoice whose snapshot can carry a credit;
/// empty otherwise (credits by amount, see [`line_snapshot_carries_total`]).
pub(crate) fn creditable_lines_for_invoice(
    line_items: &Value,
    credits: &[ExistingCredit],
    total_gross: Decimal,
) -> Vec<CreditableLine> {
    if line_snapshot_carries_total(line_items, total_gross) {
        let mut lines = creditable_lines(line_items, credits);
        let total_credited: Decimal = credits.iter().map(|credit| credit.gross).sum();
        let invoice_cap = (total_gross - total_credited).max(Decimal::ZERO);
        for line in &mut lines {
            line.invoice_remaining_gross = Some(invoice_cap);
        }
        lines
    } else {
        Vec::new()
    }
}

/// What staff asked to credit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CreditSelection {
    /// Invoice lines, each in full (`None`) or with a gross amount.
    Lines(Vec<(usize, Option<Decimal>)>),
    /// A gross amount within one VAT rate.
    VatRate {
        rate: Decimal,
        amount_gross: Decimal,
    },
    /// A gross amount without lines or rate (older clients): accepted only
    /// when every open line of the invoice has the same VAT rate.
    Amount(Decimal),
}

impl CreditSelection {
    /// Normalised form stored with the credit note for idempotent replays.
    pub fn to_json(&self) -> Value {
        match self {
            Self::Lines(lines) => json!({
                "lines": lines
                    .iter()
                    .map(|(index, amount)| json!({
                        "line_index": index,
                        "amount_gross": amount.map(money::money_string),
                    }))
                    .collect::<Vec<_>>(),
            }),
            Self::VatRate { rate, amount_gross } => json!({
                "vat_rate": rate.normalize().to_string(),
                "amount_gross": money::money_string(*amount_gross),
            }),
            Self::Amount(amount_gross) => json!({
                "amount_gross": money::money_string(*amount_gross),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CreditPlanError {
    NothingSelected,
    LineNotFound,
    LineSelectedTwice,
    InvalidAmount,
    LineExceeded,
    NoLinesForVatRate,
    VatRateExceeded,
    SeveralVatRates,
    InvoiceFullyCredited,
}

impl CreditPlanError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NothingSelected => "Select at least one invoice line to credit",
            Self::LineNotFound => "Credited invoice line does not exist",
            Self::LineSelectedTwice => "An invoice line was selected more than once",
            Self::InvalidAmount => "Credit-note amount must be greater than zero",
            Self::LineExceeded => "Credit note exceeds the remaining amount of an invoice line",
            Self::NoLinesForVatRate => "The invoice has no open lines with this VAT rate",
            Self::VatRateExceeded => "Credit note exceeds the remaining amount of this VAT rate",
            Self::SeveralVatRates => {
                "The invoice has several VAT rates: select the credited lines or a VAT rate"
            }
            Self::InvoiceFullyCredited => "The invoice is already fully credited",
        }
    }

    /// Conflicts with the current invoice state answer 409, malformed
    /// selections 422.
    pub fn is_conflict(self) -> bool {
        matches!(
            self,
            Self::LineExceeded | Self::VatRateExceeded | Self::InvoiceFullyCredited
        )
    }
}

/// Credited lines and totals of a new credit note.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CreditNotePlan {
    pub mode: &'static str,
    pub lines: Vec<CreditNoteLine>,
    pub net: Decimal,
    pub vat: Decimal,
    pub gross: Decimal,
}

impl CreditNotePlan {
    /// Stored `line_items`: `None` for a credit note without lines.
    pub fn line_items_json(&self) -> Option<Value> {
        (!self.lines.is_empty())
            .then(|| Value::Array(self.lines.iter().map(CreditNoteLine::to_json).collect()))
    }

    /// Invoices without stored lines (early advance invoices) can only take an
    /// amount; its VAT keeps the invoice's overall VAT share.
    pub fn without_lines(amount_gross: Decimal, total_vat: Decimal, total_gross: Decimal) -> Self {
        let gross = amount_gross.round_cents();
        let vat = share(gross, total_vat, total_gross).min(gross);
        Self {
            mode: CREDIT_MODE_LEGACY,
            lines: Vec::new(),
            net: gross - vat,
            vat,
            gross,
        }
    }
}

/// Credit `amount` (rounded gross) of one line. VAT follows the line's
/// remaining VAT share, so crediting what is left of a line always credits
/// exactly its remaining VAT.
fn credit_line(line: &CreditableLine, amount: Decimal) -> CreditNoteLine {
    let own_remaining = line.own_remaining_gross();
    let own_remaining_vat = (line.vat - line.credited_vat).max(Decimal::ZERO);
    let vat = if amount == own_remaining {
        own_remaining_vat
    } else {
        share(amount, own_remaining_vat, own_remaining).min(amount)
    };
    let whole_line = amount == line.gross && line.credited_gross.is_zero();
    CreditNoteLine {
        invoice_line_index: line.index,
        description: line.description.clone(),
        quantity: if whole_line { line.quantity } else { None },
        unit_price: if whole_line { line.unit_price } else { None },
        vat_rate: line.vat_rate,
        is_cost_passthrough: line.is_cost_passthrough,
        discount_percent: if whole_line {
            line.discount_percent
        } else {
            Decimal::ZERO
        },
        net: amount - vat,
        vat,
        gross: amount,
    }
}

fn finish(mode: &'static str, lines: Vec<CreditNoteLine>) -> CreditNotePlan {
    let net = lines
        .iter()
        .map(|line| line.net)
        .sum::<Decimal>()
        .round_cents();
    let vat = lines
        .iter()
        .map(|line| line.vat)
        .sum::<Decimal>()
        .round_cents();
    let gross = lines
        .iter()
        .map(|line| line.gross)
        .sum::<Decimal>()
        .round_cents();
    CreditNotePlan {
        mode,
        lines,
        net,
        vat,
        gross,
    }
}

/// Spread `amount` over the open lines of one VAT rate by their remaining
/// gross; rounding cents go to the lines that still have room, in order.
fn plan_vat_rate(
    lines: &[CreditableLine],
    rate: Decimal,
    amount: Decimal,
) -> Result<CreditNotePlan, CreditPlanError> {
    let rate = rate.round_commercial(2).normalize();
    let candidates = lines
        .iter()
        .filter(|line| line.vat_rate == rate && line.remaining_gross() > Decimal::ZERO)
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        return Err(CreditPlanError::NoLinesForVatRate);
    }
    let open: Decimal = candidates.iter().map(|line| line.remaining_gross()).sum();
    if amount > open || invoice_remaining_cap(lines).is_some_and(|cap| amount > cap) {
        return Err(CreditPlanError::VatRateExceeded);
    }
    let mut shares = candidates
        .iter()
        .map(|line| share(amount, line.remaining_gross(), open).min(line.remaining_gross()))
        .collect::<Vec<_>>();
    let cent = Decimal::new(1, 2);
    let mut left = amount - shares.iter().copied().sum::<Decimal>();
    while left != Decimal::ZERO {
        let before = left;
        for (position, line) in candidates.iter().enumerate() {
            if left > Decimal::ZERO && shares[position] < line.remaining_gross() {
                let step = cent
                    .min(left)
                    .min(line.remaining_gross() - shares[position]);
                shares[position] += step;
                left -= step;
            } else if left < Decimal::ZERO && shares[position] > Decimal::ZERO {
                let step = cent.min(-left).min(shares[position]);
                shares[position] -= step;
                left += step;
            }
            if left == Decimal::ZERO {
                break;
            }
        }
        if left == before {
            return Err(CreditPlanError::VatRateExceeded);
        }
    }
    Ok(finish(
        CREDIT_MODE_VAT_RATE,
        candidates
            .iter()
            .zip(shares)
            .filter(|(_, amount)| *amount > Decimal::ZERO)
            .map(|(line, amount)| credit_line(line, amount))
            .collect(),
    ))
}

/// A selection that credits `amount` (gross) over all open lines of an
/// invoice in proportion to what each line still has, whatever its VAT rate:
/// the VAT split of the credit keeps the invoice's own split (used to close
/// the rest of an advance invoice). Lines are credited in full when `amount`
/// covers everything still open; an invoice without lines (early advance
/// invoices) takes a plain amount. `None` when nothing is open.
pub(crate) fn proportional_selection(
    lines: &[CreditableLine],
    amount: Decimal,
) -> Option<CreditSelection> {
    let amount = match invoice_remaining_cap(lines) {
        Some(cap) => amount.round_cents().min(cap.max(Decimal::ZERO)),
        None => amount.round_cents(),
    };
    if amount <= Decimal::ZERO {
        return None;
    }
    if lines.is_empty() {
        return Some(CreditSelection::Amount(amount));
    }
    let open = lines
        .iter()
        .filter(|line| line.remaining_gross() > Decimal::ZERO)
        .collect::<Vec<_>>();
    let open_total: Decimal = open.iter().map(|line| line.remaining_gross()).sum();
    if open.is_empty() || open_total <= Decimal::ZERO {
        return None;
    }
    if amount >= open_total {
        return Some(CreditSelection::Lines(
            open.iter().map(|line| (line.index, None)).collect(),
        ));
    }
    let mut shares = open
        .iter()
        .map(|line| share(amount, line.remaining_gross(), open_total).min(line.remaining_gross()))
        .collect::<Vec<_>>();
    let cent = Decimal::new(1, 2);
    let mut left = amount - shares.iter().copied().sum::<Decimal>();
    while left != Decimal::ZERO {
        let before = left;
        for (position, line) in open.iter().enumerate() {
            if left > Decimal::ZERO && shares[position] < line.remaining_gross() {
                let step = cent
                    .min(left)
                    .min(line.remaining_gross() - shares[position]);
                shares[position] += step;
                left -= step;
            } else if left < Decimal::ZERO && shares[position] > Decimal::ZERO {
                let step = cent.min(-left).min(shares[position]);
                shares[position] -= step;
                left += step;
            }
            if left == Decimal::ZERO {
                break;
            }
        }
        if left == before {
            return None;
        }
    }
    let selected = open
        .iter()
        .zip(shares)
        .filter(|(_, amount)| *amount > Decimal::ZERO)
        .map(|(line, amount)| {
            (
                line.index,
                if amount == line.remaining_gross() {
                    None
                } else {
                    Some(amount)
                },
            )
        })
        .collect::<Vec<_>>();
    (!selected.is_empty()).then_some(CreditSelection::Lines(selected))
}

/// Credited lines, VAT and totals for `selection`.
pub(crate) fn plan_credit_note(
    lines: &[CreditableLine],
    selection: &CreditSelection,
) -> Result<CreditNotePlan, CreditPlanError> {
    match selection {
        CreditSelection::Lines(selected) => {
            if selected.is_empty() {
                return Err(CreditPlanError::NothingSelected);
            }
            let mut seen = BTreeSet::new();
            let mut credited = Vec::with_capacity(selected.len());
            for (index, amount) in selected {
                if !seen.insert(*index) {
                    return Err(CreditPlanError::LineSelectedTwice);
                }
                let line = lines.get(*index).ok_or(CreditPlanError::LineNotFound)?;
                let remaining = line.remaining_gross();
                let amount = match amount {
                    Some(value) => value.round_cents(),
                    None => remaining,
                };
                if amount <= Decimal::ZERO {
                    return Err(if amount.is_zero() && remaining.is_zero() {
                        CreditPlanError::LineExceeded
                    } else {
                        CreditPlanError::InvalidAmount
                    });
                }
                if amount > remaining {
                    return Err(CreditPlanError::LineExceeded);
                }
                credited.push(credit_line(line, amount));
            }
            let plan = finish(CREDIT_MODE_LINES, credited);
            if invoice_remaining_cap(lines).is_some_and(|cap| plan.gross > cap) {
                return Err(CreditPlanError::LineExceeded);
            }
            Ok(plan)
        }
        CreditSelection::VatRate { rate, amount_gross } => {
            let amount = amount_gross.round_cents();
            if amount <= Decimal::ZERO {
                return Err(CreditPlanError::InvalidAmount);
            }
            plan_vat_rate(lines, *rate, amount)
        }
        CreditSelection::Amount(amount_gross) => {
            let amount = amount_gross.round_cents();
            if amount <= Decimal::ZERO {
                return Err(CreditPlanError::InvalidAmount);
            }
            let rates = lines
                .iter()
                .filter(|line| line.remaining_gross() > Decimal::ZERO)
                .map(|line| line.vat_rate)
                .collect::<BTreeSet<_>>();
            match rates.len() {
                0 => Err(CreditPlanError::InvoiceFullyCredited),
                1 => plan_vat_rate(
                    lines,
                    *rates.iter().next().unwrap_or(&Decimal::ZERO),
                    amount,
                ),
                _ => Err(CreditPlanError::SeveralVatRates),
            }
        }
    }
}

/// Credited amounts split into the accounting categories of an invoice:
/// `(passthrough_gross, passthrough_vat)` of the credit. Legacy credits count
/// pro rata to the invoice's pass-through share, like their VAT did.
pub(crate) fn credited_passthrough(
    credit: &ExistingCredit,
    invoice_passthrough_gross: Decimal,
    invoice_passthrough_vat: Decimal,
    invoice_total_gross: Decimal,
) -> (Decimal, Decimal) {
    match &credit.lines {
        Some(lines) => lines
            .iter()
            .filter(|line| line.is_cost_passthrough)
            .fold((Decimal::ZERO, Decimal::ZERO), |(gross, vat), line| {
                (gross + line.gross, vat + line.vat)
            }),
        None => (
            share(credit.gross, invoice_passthrough_gross, invoice_total_gross),
            share(credit.gross, invoice_passthrough_vat, invoice_total_gross),
        ),
    }
}

/// Active (not reversed) credit notes of an invoice, oldest first.
pub(crate) async fn load_active_credits(
    conn: &mut sqlx::PgConnection,
    invoice_id: uuid::Uuid,
) -> Result<Vec<ExistingCredit>, sqlx::Error> {
    use sqlx::Row;
    let rows = sqlx::query(
        r#"SELECT credit.amount_net, credit.amount_vat, credit.amount_gross, credit.line_items
           FROM invoice_credit_note_transactions credit
           WHERE credit.invoice_id = $1
             AND credit.transaction_type = 'credit_note'
             AND NOT EXISTS (
                 SELECT 1 FROM invoice_credit_note_transactions reversal
                 WHERE reversal.reverses_transaction_id = credit.id
                   AND reversal.transaction_type = 'reversal'
             )
           ORDER BY credit.issued_on, credit.created_at, credit.id"#,
    )
    .bind(invoice_id)
    .fetch_all(conn)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(ExistingCredit {
                vat: row.try_get("amount_vat")?,
                gross: row.try_get("amount_gross")?,
                lines: parse_credit_note_lines(
                    row.try_get::<Option<Value>, _>("line_items")?.as_ref(),
                ),
            })
        })
        .collect()
}

/// Unique index that allows one reversal per credit note.
const REVERSAL_UNIQUE_INDEX: &str = "uq_invoice_credit_note_transaction_reversal";
/// Duplicate check of `validate_invoice_credit_note_transaction()`.
const REVERSAL_DUPLICATE_TRIGGER_MESSAGE: &str = "credit note was already reversed";

/// Why the database refused to store a credit-note reversal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReversalInsertFailure {
    /// The credit note already has its reversal (a concurrent reversal won).
    AlreadyReversed,
    /// Another invoice rule enforced by a trigger, with a message for staff.
    BusinessRule(String),
    /// Anything else; the caller logs it and answers with a server error.
    Unexpected,
}

/// Only the unique reversal index and the trigger's duplicate check mean
/// "already reversed". Every other trigger rule (inactive invoice, changed
/// currency, a reversal that no longer matches its credit note) keeps its own
/// message, and constraint or connection failures are unexpected.
pub(crate) fn classify_reversal_insert_error(
    code: Option<&str>,
    constraint: Option<&str>,
    message: &str,
) -> ReversalInsertFailure {
    let message = message.trim();
    match code {
        Some("23505") if constraint == Some(REVERSAL_UNIQUE_INDEX) => {
            ReversalInsertFailure::AlreadyReversed
        }
        Some("P0001") if message == REVERSAL_DUPLICATE_TRIGGER_MESSAGE => {
            ReversalInsertFailure::AlreadyReversed
        }
        // Triggers raise business rules as P0001, some as 23514 without a
        // constraint name; a named check constraint is a data invariant.
        Some("P0001") => ReversalInsertFailure::BusinessRule(reversal_rule_message(message)),
        Some("23514") if constraint.is_none() && !message.is_empty() => {
            ReversalInsertFailure::BusinessRule(reversal_rule_message(message))
        }
        _ => ReversalInsertFailure::Unexpected,
    }
}

fn reversal_rule_message(trigger_message: &str) -> String {
    match trigger_message {
        "credit notes require an active released invoice" => {
            "A credit note can only be reversed on an active released invoice".to_string()
        }
        "credit note currency must match invoice currency" => {
            "The credit note's currency no longer matches the invoice currency".to_string()
        }
        "credit-note reversal must match its original transaction" => {
            "The reversal no longer matches the credit note it reverses".to_string()
        }
        "credit-note reversal date cannot precede the original credit note" => {
            "Reversal date cannot precede the credit-note date".to_string()
        }
        "" => "The invoice rules refused the credit-note reversal".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(value: &str) -> Decimal {
        Decimal::from_str(value).expect("decimal literal")
    }

    /// Service 518.50 gross at 19 % and a 481.50 pass-through hotel at 0 %.
    fn mixed_invoice() -> Value {
        json!([
            {
                "description": "Organisation",
                "quantity": "1",
                "unit_price": "435.71",
                "vat_rate": "19",
                "is_cost_passthrough": false,
                "line_net": "435.71",
                "line_vat": "82.78",
                "line_gross": "518.49"
            },
            {
                "description": "Hotel",
                "quantity": "3",
                "unit_price": "160.5",
                "vat_rate": "0",
                "is_cost_passthrough": true,
                "line_net": "481.50",
                "line_vat": "0",
                "line_gross": "481.50"
            }
        ])
    }

    #[test]
    fn crediting_the_zero_rated_hotel_line_credits_no_vat() {
        let lines = creditable_lines(&mixed_invoice(), &[]);
        let plan = plan_credit_note(&lines, &CreditSelection::Lines(vec![(1, None)])).unwrap();
        assert_eq!(plan.mode, CREDIT_MODE_LINES);
        assert_eq!(plan.gross, dec("481.50"));
        assert_eq!(plan.vat, Decimal::ZERO);
        assert_eq!(plan.net, dec("481.50"));
        assert_eq!(plan.lines[0].quantity, Some(dec("3")));
        assert!(plan.lines[0].is_cost_passthrough);
    }

    #[test]
    fn partial_line_credits_follow_the_line_vat_and_exhaust_it_exactly() {
        let lines = creditable_lines(&mixed_invoice(), &[]);
        let first =
            plan_credit_note(&lines, &CreditSelection::Lines(vec![(0, Some(dec("100")))])).unwrap();
        assert_eq!(first.vat, dec("15.97"));
        assert_eq!(first.lines[0].quantity, None);
        let lines = creditable_lines(
            &mixed_invoice(),
            &[ExistingCredit {
                vat: first.vat,
                gross: first.gross,
                lines: Some(first.lines.clone()),
            }],
        );
        assert_eq!(lines[0].remaining_gross(), dec("418.49"));
        let rest = plan_credit_note(&lines, &CreditSelection::Lines(vec![(0, None)])).unwrap();
        assert_eq!(rest.gross, dec("418.49"));
        assert_eq!(first.vat + rest.vat, dec("82.78"));
        assert_eq!(
            plan_credit_note(
                &lines,
                &CreditSelection::Lines(vec![(0, Some(dec("418.50")))])
            ),
            Err(CreditPlanError::LineExceeded)
        );
    }

    #[test]
    fn vat_rate_credit_spreads_over_the_lines_of_that_rate() {
        let invoice = json!([
            {"description": "A", "vat_rate": "19", "line_net": "100", "line_vat": "19", "line_gross": "119"},
            {"description": "B", "vat_rate": "0", "line_net": "50", "line_vat": "0", "line_gross": "50"},
            {"description": "C", "vat_rate": "19", "line_net": "200", "line_vat": "38", "line_gross": "238"}
        ]);
        let lines = creditable_lines(&invoice, &[]);
        let plan = plan_credit_note(
            &lines,
            &CreditSelection::VatRate {
                rate: dec("19.00"),
                amount_gross: dec("100"),
            },
        )
        .unwrap();
        assert_eq!(plan.mode, CREDIT_MODE_VAT_RATE);
        assert_eq!(plan.gross, dec("100"));
        assert_eq!(
            plan.lines
                .iter()
                .map(|line| line.invoice_line_index)
                .collect::<Vec<_>>(),
            vec![0, 2]
        );
        assert_eq!(plan.lines[0].gross, dec("33.33"));
        assert_eq!(plan.lines[1].gross, dec("66.67"));
        // Sum of the rounded per-line VAT (5.32 + 10.64), like invoice totals.
        assert_eq!(plan.vat, dec("15.96"));
        assert_eq!(
            plan_credit_note(
                &lines,
                &CreditSelection::VatRate {
                    rate: dec("7"),
                    amount_gross: dec("1"),
                },
            ),
            Err(CreditPlanError::NoLinesForVatRate)
        );
        assert_eq!(
            plan_credit_note(
                &lines,
                &CreditSelection::VatRate {
                    rate: dec("0"),
                    amount_gross: dec("50.01"),
                },
            ),
            Err(CreditPlanError::VatRateExceeded)
        );
    }

    #[test]
    fn proportional_selection_keeps_the_invoice_vat_split() {
        // An advance of 1000: 518.49 at 19 % and 481.51 pass-through at 0 %.
        let advance = json!([
            {"description": "Anzahlung 19 %", "vat_rate": "19", "line_net": "435.71", "line_vat": "82.78", "line_gross": "518.49"},
            {"description": "Anzahlung 0 %", "vat_rate": "0", "line_net": "481.51", "line_vat": "0", "line_gross": "481.51"}
        ]);
        let lines = creditable_lines(&advance, &[]);
        let selection = proportional_selection(&lines, dec("400")).unwrap();
        let plan = plan_credit_note(&lines, &selection).unwrap();
        assert_eq!(plan.gross, dec("400"));
        assert_eq!(plan.lines.len(), 2);
        assert_eq!(plan.lines[0].gross, dec("207.40"));
        assert_eq!(plan.lines[1].gross, dec("192.60"));
        assert_eq!(plan.lines[1].vat, Decimal::ZERO);

        // The whole rest credits every open line in full.
        assert_eq!(
            proportional_selection(&lines, dec("1000")),
            Some(CreditSelection::Lines(vec![(0, None), (1, None)]))
        );
        assert_eq!(proportional_selection(&lines, Decimal::ZERO), None);
        // Early advance invoices without lines take a plain amount.
        assert_eq!(
            proportional_selection(&[], dec("12.5")),
            Some(CreditSelection::Amount(dec("12.50")))
        );
    }

    #[test]
    fn old_line_snapshots_without_amounts_take_credits_by_amount() {
        // The seeded advance of QA D-55: one line with only `total_gross`.
        let legacy = json!([
            {"description": "Treatment package", "quantity": 1, "unit_price": "1000.00", "total_gross": "1000.00"}
        ]);
        assert!(!line_snapshot_carries_total(&legacy, dec("1000")));
        assert!(creditable_lines_for_invoice(&legacy, &[], dec("1000")).is_empty());
        assert!(!line_snapshot_carries_total(&json!([]), dec("1000")));
        assert!(!line_snapshot_carries_total(&json!(null), dec("1000")));
        // The rest of 400 is then closed by amount, VAT as on the invoice.
        assert_eq!(
            proportional_selection(&[], dec("400")),
            Some(CreditSelection::Amount(dec("400")))
        );
        let plan = CreditNotePlan::without_lines(dec("400"), Decimal::ZERO, dec("1000"));
        assert_eq!((plan.gross, plan.vat), (dec("400"), Decimal::ZERO));

        // Lines whose amounts do not make the invoice total cannot carry it.
        assert!(!line_snapshot_carries_total(&mixed_invoice(), dec("1500")));
        // Current snapshots keep their line credits.
        assert!(line_snapshot_carries_total(&mixed_invoice(), dec("999.99")));
        assert_eq!(
            creditable_lines_for_invoice(&mixed_invoice(), &[], dec("999.99")).len(),
            2
        );
    }

    #[test]
    fn a_plain_amount_is_refused_on_mixed_rate_invoices_and_accepted_on_single_rate_ones() {
        let lines = creditable_lines(&mixed_invoice(), &[]);
        assert_eq!(
            plan_credit_note(&lines, &CreditSelection::Amount(dec("481.50"))),
            Err(CreditPlanError::SeveralVatRates)
        );
        let single = json!([
            {"description": "Care", "quantity": "1", "line_net": "84.03", "line_vat": "15.97", "line_gross": "100"}
        ]);
        let lines = creditable_lines(&single, &[]);
        let plan = plan_credit_note(&lines, &CreditSelection::Amount(dec("40"))).unwrap();
        assert_eq!(plan.gross, dec("40"));
        assert_eq!(plan.vat, dec("6.39"));
        assert_eq!(plan.net, dec("33.61"));
    }

    #[test]
    fn legacy_pro_rata_credits_reduce_every_line_by_its_share() {
        let lines = creditable_lines(
            &mixed_invoice(),
            &[ExistingCredit {
                vat: dec("53.91"),
                gross: dec("481.50"),
                lines: None,
            }],
        );
        assert_eq!(
            lines[0].credited_gross + lines[1].credited_gross,
            dec("481.50")
        );
        assert_eq!(lines[0].credited_vat + lines[1].credited_vat, dec("53.91"));
        assert_eq!(
            lines[0].remaining_gross() + lines[1].remaining_gross(),
            dec("518.49")
        );
    }

    #[test]
    fn vat_breakdown_groups_credited_lines_by_rate() {
        let lines = creditable_lines(&mixed_invoice(), &[]);
        let plan =
            plan_credit_note(&lines, &CreditSelection::Lines(vec![(0, None), (1, None)])).unwrap();
        let breakdown = vat_breakdown(&plan.lines);
        assert_eq!(breakdown.len(), 2);
        assert_eq!(breakdown[0].0, Decimal::ZERO);
        assert_eq!(breakdown[1].0, dec("19"));
        assert_eq!(breakdown[1].2, dec("82.78"));
        let stored = parse_credit_note_lines(plan.line_items_json().as_ref()).unwrap();
        assert_eq!(stored, plan.lines);
        let without_lines = CreditNotePlan::without_lines(dec("50"), dec("15.97"), dec("100"));
        assert_eq!(without_lines.mode, CREDIT_MODE_LEGACY);
        assert_eq!(without_lines.vat, dec("7.99"));
        assert!(without_lines.line_items_json().is_none());
    }

    #[test]
    fn passthrough_share_of_a_credit_follows_its_lines() {
        let lines = creditable_lines(&mixed_invoice(), &[]);
        let plan = plan_credit_note(&lines, &CreditSelection::Lines(vec![(1, None)])).unwrap();
        let credit = ExistingCredit {
            vat: plan.vat,
            gross: plan.gross,
            lines: Some(plan.lines),
        };
        assert_eq!(
            credited_passthrough(&credit, dec("481.50"), Decimal::ZERO, dec("999.99")),
            (dec("481.50"), Decimal::ZERO)
        );
        let legacy = ExistingCredit {
            vat: dec("15.97"),
            gross: dec("100"),
            lines: None,
        };
        assert_eq!(
            credited_passthrough(&legacy, dec("481.50"), Decimal::ZERO, dec("999.99")),
            (dec("48.15"), Decimal::ZERO)
        );
    }

    #[test]
    fn only_the_duplicate_reversal_reads_as_already_reversed() {
        assert_eq!(
            classify_reversal_insert_error(
                Some("23505"),
                Some("uq_invoice_credit_note_transaction_reversal"),
                "duplicate key value violates unique constraint",
            ),
            ReversalInsertFailure::AlreadyReversed
        );
        assert_eq!(
            classify_reversal_insert_error(Some("P0001"), None, "credit note was already reversed"),
            ReversalInsertFailure::AlreadyReversed
        );
        // Other trigger rules keep their own message.
        assert_eq!(
            classify_reversal_insert_error(
                Some("P0001"),
                None,
                "credit notes require an active released invoice",
            ),
            ReversalInsertFailure::BusinessRule(
                "A credit note can only be reversed on an active released invoice".to_string()
            )
        );
        assert_eq!(
            classify_reversal_insert_error(
                Some("P0001"),
                None,
                "adjusted patient invoice gross cannot be lower than active source allocations",
            ),
            ReversalInsertFailure::BusinessRule(
                "Adjusted patient invoice gross cannot be lower than active source allocations"
                    .to_string()
            )
        );
        assert_eq!(
            classify_reversal_insert_error(
                Some("23514"),
                None,
                "A released invoice needs an invoice number"
            ),
            ReversalInsertFailure::BusinessRule(
                "A released invoice needs an invoice number".to_string()
            )
        );
        // A duplicate document number, a check constraint or a lost connection
        // are server errors, not a finished reversal.
        for (code, constraint) in [
            (
                Some("23505"),
                Some("invoice_credit_note_transactions_document_number_key"),
            ),
            (Some("23514"), Some("invoices_credited_amount_valid")),
            (Some("40001"), None),
            (None, None),
        ] {
            assert_eq!(
                classify_reversal_insert_error(code, constraint, "failure"),
                ReversalInsertFailure::Unexpected,
                "{code:?} {constraint:?}"
            );
        }
    }
}
