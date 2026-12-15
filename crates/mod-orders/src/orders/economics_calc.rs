use super::*;

pub(super) fn economics_money(value: rust_decimal::Decimal) -> String {
    money::money_string(value)
}

pub(super) fn economics_line_counts_as_planned(
    currency_matches_order: bool,
    calculation_valid: bool,
    cancelled: bool,
    patient_billable: bool,
    basket_item: bool,
    has_planned_billable: bool,
) -> bool {
    currency_matches_order
        && calculation_valid
        && !cancelled
        && patient_billable
        && !(has_planned_billable && basket_item)
}

pub(super) fn order_patient_open_gross(
    invoice_outstanding: rust_decimal::Decimal,
    advance_outstanding: rust_decimal::Decimal,
    advance_available: rust_decimal::Decimal,
    patient_credit: rust_decimal::Decimal,
) -> rust_decimal::Decimal {
    let zero = rust_decimal::Decimal::ZERO;
    let settlement_open = (invoice_outstanding - advance_available.max(zero)).max(zero);
    (settlement_open + advance_outstanding.max(zero) - patient_credit.max(zero)).max(zero)
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct PassthroughAmounts {
    pub(super) revenue_net: rust_decimal::Decimal,
    pub(super) cost_net: rust_decimal::Decimal,
}

impl PassthroughAmounts {
    pub(super) fn margin_of(
        self,
        revenue_net: rust_decimal::Decimal,
        cost_net: rust_decimal::Decimal,
    ) -> rust_decimal::Decimal {
        (revenue_net - self.revenue_net) - (cost_net - self.cost_net)
    }
}

#[derive(Debug, Default)]
pub(super) struct CounterpartyIncome {
    pub(super) revenue_net: rust_decimal::Decimal,
    pub(super) revenue_vat: rust_decimal::Decimal,
    pub(super) revenue_gross: rust_decimal::Decimal,
    pub(super) passthrough_revenue_net: rust_decimal::Decimal,
    pub(super) outstanding_gross: rust_decimal::Decimal,
    pub(super) currency_mismatch_count: usize,
    pub(super) invoices: Vec<serde_json::Value>,
}

impl CounterpartyIncome {
    pub(super) fn agency_revenue_net(&self) -> rust_decimal::Decimal {
        self.revenue_net - self.passthrough_revenue_net
    }

    pub(super) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "revenue_net": economics_money(self.revenue_net),
            "revenue_vat": economics_money(self.revenue_vat),
            "revenue_gross": economics_money(self.revenue_gross),
            "agency_revenue_net": economics_money(self.agency_revenue_net()),
            "passthrough_revenue_net": economics_money(self.passthrough_revenue_net),
            "outstanding_gross": economics_money(self.outstanding_gross),
            "invoices": self.invoices,
        })
    }
}

pub(super) fn counterparty_passthrough_net(
    line_items: &serde_json::Value,
    total_net: rust_decimal::Decimal,
    active_credits: &serde_json::Value,
    revenue_net: rust_decimal::Decimal,
) -> rust_decimal::Decimal {
    let zero = rust_decimal::Decimal::ZERO;
    let json_amount = |item: &serde_json::Value, key: &str| {
        match item.get(key) {
            Some(serde_json::Value::String(text)) => {
                rust_decimal::Decimal::from_str(text.trim()).ok()
            }
            Some(serde_json::Value::Number(number)) => {
                rust_decimal::Decimal::from_str(&number.to_string()).ok()
            }
            _ => None,
        }
        .unwrap_or(zero)
    };
    let invoice_passthrough: rust_decimal::Decimal = line_items
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| money::json_line_pass_through(*item))
        .map(|item| json_amount(item, "line_net"))
        .sum();
    if invoice_passthrough <= zero {
        return zero;
    }
    let credited: rust_decimal::Decimal = active_credits
        .as_array()
        .into_iter()
        .flatten()
        .map(|credit| {
            match gmed_mod_invoices::invoices::credit_notes::parse_credit_note_lines(
                credit.get("line_items"),
            ) {
                Some(lines) => lines
                    .iter()
                    .filter(|line| line.is_cost_passthrough)
                    .map(|line| line.net)
                    .sum::<rust_decimal::Decimal>(),
                None if total_net > zero => money::round_cents(
                    json_amount(credit, "amount_net") * invoice_passthrough / total_net,
                ),
                None => zero,
            }
        })
        .sum();
    (invoice_passthrough - credited)
        .max(zero)
        .min(revenue_net.max(zero))
}

pub(super) fn order_counterparty_income(
    rows: &[sqlx::postgres::PgRow],
    order_currency: &str,
) -> CounterpartyIncome {
    let mut income = CounterpartyIncome::default();
    for row in rows {
        let amount = |column: &str| {
            row.try_get::<rust_decimal::Decimal, _>(column)
                .unwrap_or(rust_decimal::Decimal::ZERO)
        };
        let passthrough_net = counterparty_passthrough_net(
            &row.try_get::<serde_json::Value, _>("line_items")
                .unwrap_or(serde_json::Value::Null),
            amount("total_net"),
            &row.try_get::<serde_json::Value, _>("active_credits")
                .unwrap_or(serde_json::Value::Null),
            amount("revenue_net"),
        );
        let currency = row.try_get::<String, _>("currency").unwrap_or_default();
        let counted = currency == order_currency;
        if counted {
            income.revenue_net += amount("revenue_net");
            income.revenue_vat += amount("revenue_vat");
            income.revenue_gross += amount("revenue_gross");
            income.passthrough_revenue_net += passthrough_net;
            income.outstanding_gross += amount("outstanding_gross");
        } else {
            income.currency_mismatch_count += 1;
        }
        income.invoices.push(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "recipient_name": row.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
            "currency": currency,
            "counted": counted,
            "revenue_net": economics_money(amount("revenue_net")),
            "passthrough_revenue_net": economics_money(passthrough_net),
            "revenue_gross": economics_money(amount("revenue_gross")),
            "outstanding_gross": economics_money(amount("outstanding_gross")),
        }));
    }
    income
}

pub(super) fn concierge_sale_price(
    quantity: rust_decimal::Decimal,
    unit_price: rust_decimal::Decimal,
) -> rust_decimal::Decimal {
    (quantity * unit_price).round_commercial(2)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ConciergeInvoicedAmounts {
    pub(super) net: rust_decimal::Decimal,
    pub(super) vat: rust_decimal::Decimal,
    pub(super) gross: rust_decimal::Decimal,
}

pub(super) fn concierge_invoiced_revenue(
    rows: &[sqlx::postgres::PgRow],
) -> std::collections::HashMap<Uuid, ConciergeInvoicedAmounts> {
    rows.iter()
        .filter_map(|row| {
            let service_id = row.try_get::<Uuid, _>("concierge_service_id").ok()?;
            let amount = |column: &str| {
                row.try_get::<rust_decimal::Decimal, _>(column)
                    .unwrap_or(rust_decimal::Decimal::ZERO)
                    .round_commercial(2)
            };
            Some((
                service_id,
                ConciergeInvoicedAmounts {
                    net: amount("amount_net"),
                    vat: amount("amount_vat"),
                    gross: amount("amount_gross"),
                },
            ))
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ConciergeSaleState {
    Invoiced,
    BilledWithoutInvoiceLine,
    NotBilled,
}

pub(super) fn concierge_sale_state(billing_status: &str, invoiced: bool) -> ConciergeSaleState {
    if invoiced {
        ConciergeSaleState::Invoiced
    } else if matches!(billing_status, "billed" | "settled") {
        ConciergeSaleState::BilledWithoutInvoiceLine
    } else {
        ConciergeSaleState::NotBilled
    }
}

pub(super) fn order_concierge_sales(
    rows: &[sqlx::postgres::PgRow],
    currency: &str,
    invoiced: &std::collections::HashMap<Uuid, ConciergeInvoicedAmounts>,
) -> serde_json::Value {
    let mut invoiced_total = rust_decimal::Decimal::ZERO;
    let mut billed_total = rust_decimal::Decimal::ZERO;
    let mut unbilled_total = rust_decimal::Decimal::ZERO;
    let mut other_currency_count = 0_usize;
    let services = rows
        .iter()
        .map(|row| {
            let service_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let quantity = row
                .try_get::<rust_decimal::Decimal, _>("quantity")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let unit_price = row
                .try_get::<Option<rust_decimal::Decimal>, _>("unit_price")
                .unwrap_or_default()
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let sale_price = concierge_sale_price(quantity, unit_price);
            let billing_status = row
                .try_get::<String, _>("billing_status")
                .unwrap_or_default();
            let invoice_amounts = invoiced.get(&service_id).copied();
            let state = concierge_sale_state(&billing_status, invoice_amounts.is_some());
            let service_currency = row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| currency.to_string());
            let currency_matches_order = service_currency == currency;
            match (state, invoice_amounts) {
                (ConciergeSaleState::Invoiced, Some(amounts)) => invoiced_total += amounts.net,
                _ if !currency_matches_order => other_currency_count += 1,
                (ConciergeSaleState::BilledWithoutInvoiceLine, _) => billed_total += sale_price,
                _ => unbilled_total += sale_price,
            }
            serde_json::json!({
                "id": service_id,
                "title": row.try_get::<String, _>("title").unwrap_or_default(),
                "service_kind": row.try_get::<String, _>("service_kind").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "billing_status": billing_status,
                "billed": state != ConciergeSaleState::NotBilled,
                "invoiced": state == ConciergeSaleState::Invoiced,
                "invoiced_net": invoice_amounts.map(|amounts| economics_money(amounts.net)),
                "invoiced_vat": invoice_amounts.map(|amounts| economics_money(amounts.vat)),
                "invoiced_gross": invoice_amounts.map(|amounts| economics_money(amounts.gross)),
                "currency": service_currency,
                "currency_matches_order": currency_matches_order,
                "quantity": economics_money(quantity),
                "unit_price": economics_money(unit_price),
                "sale_price": economics_money(sale_price),
                "starts_at": row
                    .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
                    .unwrap_or_default()
                    .map(|value| value.to_rfc3339()),
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "counted_in_totals": false,
        "invoiced_total": economics_money(invoiced_total),
        "billed_total": economics_money(billed_total),
        "unbilled_total": economics_money(unbilled_total),
        "other_currency_count": other_currency_count,
        "services": services,
    })
}
