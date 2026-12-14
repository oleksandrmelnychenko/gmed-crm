use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::str::FromStr;
use uuid::Uuid;

use crate::money::{self, CommercialRounding};

pub(crate) const FINAL_ORDER_SERVICE_SOURCE: &str = "final_order_service";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OrderServiceFact {
    pub id: Uuid,
    pub status: String,
    pub delivery_recorded: bool,
    pub quantity: Decimal,
    pub reported_quantity: Option<Decimal>,
    pub reported_days: Vec<(chrono::NaiveDate, Decimal)>,
    pub agency_service_id: Option<Uuid>,
    pub description: String,
    pub name: String,
    pub unit: Option<String>,
    pub unit_price: Decimal,
    pub vat_rate: Decimal,
    pub discount_percent: Decimal,
    pub is_cost_passthrough: bool,
    pub tax_profile_id: Option<Uuid>,
    pub vat_category: Option<String>,
    pub billing_invoice_ids: Vec<Uuid>,
    pub credited_invoice_ids: Vec<Uuid>,
    pub waived: bool,
    pub patient_billable: bool,
    pub invoice_note: Option<String>,
}

impl OrderServiceFact {
    pub fn delivered(&self) -> bool {
        match self.status.as_str() {
            "delivered" | "approved" => true,
            "invoiced" => {
                self.delivery_recorded
                    || !(self.is_cost_passthrough
                        && self.description.trim() == ESTIMATED_OUTLAYS_DESCRIPTION)
            }
            _ => false,
        }
    }

    pub fn billed_besides(&self, editing: Option<Uuid>) -> bool {
        self.waived
            || (self.status == "invoiced" && self.credited_invoice_ids.is_empty())
            || self
                .billing_invoice_ids
                .iter()
                .any(|id| Some(*id) != editing)
    }
}

fn json_decimal(value: Option<&Value>) -> Option<Decimal> {
    match value? {
        Value::String(text) => Decimal::from_str(text.trim()).ok(),
        Value::Number(number) => Decimal::from_str(&number.to_string()).ok(),
        _ => None,
    }
}

fn json_uuid(value: Option<&Value>) -> Option<Uuid> {
    value
        .and_then(Value::as_str)
        .and_then(|text| Uuid::parse_str(text).ok())
}

pub(crate) fn parse_facts(value: &Value) -> Vec<OrderServiceFact> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let text = |key: &str| {
                item.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let ids = |key: &str| {
                item.get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|id| json_uuid(Some(id)))
                    .collect::<Vec<_>>()
            };
            let is_cost_passthrough = crate::money::json_line_pass_through(item)
                || item
                    .get("is_cost_passthrough")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            let tax_profile_id = json_uuid(item.get("tax_profile_id"));
            let vat_category = tax_profile_id
                .and(crate::money::json_line_vat_category(item))
                .map(ToOwned::to_owned);
            let stored_rate = tax_profile_id
                .and(json_decimal(item.get("tax_profile_vat_rate")))
                .or_else(|| json_decimal(item.get("vat_rate")))
                .unwrap_or(Decimal::ZERO)
                .round_commercial(2);
            Some(OrderServiceFact {
                id: json_uuid(item.get("id"))?,
                status: text("status"),
                delivery_recorded: item
                    .get("delivery_recorded")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                quantity: json_decimal(item.get("quantity")).unwrap_or(Decimal::ZERO),
                reported_quantity: json_decimal(item.get("reported_quantity")),
                reported_days: item
                    .get("reported_days")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|day| {
                        Some((
                            chrono::NaiveDate::parse_from_str(
                                day.get("date")?.as_str()?,
                                "%Y-%m-%d",
                            )
                            .ok()?,
                            json_decimal(day.get("hours"))?,
                        ))
                    })
                    .collect(),
                agency_service_id: json_uuid(item.get("agency_service_id")),
                description: text("description"),
                name: text("name"),
                unit: item
                    .get("unit")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|unit| !unit.is_empty())
                    .map(ToOwned::to_owned),
                unit_price: json_decimal(item.get("unit_price"))
                    .unwrap_or(Decimal::ZERO)
                    .round_cents(),
                vat_rate: money::billed_vat_rate(is_cost_passthrough, stored_rate),
                discount_percent: money::json_discount_percent(item),
                is_cost_passthrough,
                tax_profile_id,
                vat_category,
                billing_invoice_ids: ids("billing_invoice_ids"),
                credited_invoice_ids: ids("credited_invoice_ids"),
                waived: item.get("waived").and_then(Value::as_bool).unwrap_or(false),
                patient_billable: item
                    .get("patient_billable")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                invoice_note: item
                    .get("invoice_note")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|note| !note.is_empty())
                    .map(ToOwned::to_owned),
            })
        })
        .collect()
}

fn normalize(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(crate) fn quote_line_terms_differ(quote_line: &Value, fact: &OrderServiceFact) -> bool {
    let cents = |value: Option<Decimal>| value.map(|value| value.round_cents());
    let rate = |value: Option<Decimal>| value.map(|value| value.round_commercial(2));
    let quoted_price = cents(json_decimal(quote_line.get("unit_price")));
    let quoted_rate = rate(json_decimal(quote_line.get("vat_rate"))).unwrap_or(Decimal::ZERO);
    let quoted_discount = money::json_discount_percent(quote_line);
    let quoted_profile = json_uuid(quote_line.get("tax_profile_id"));
    quoted_price.is_some_and(|price| price != fact.unit_price.round_cents())
        || quoted_rate != fact.vat_rate.round_commercial(2)
        || quoted_discount.round_commercial(2) != fact.discount_percent.round_commercial(2)
        || quoted_profile.is_some_and(|profile| Some(profile) != fact.tax_profile_id)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LineDelivery {
    pub linked_actual: Option<Decimal>,
    pub linked_quantity: Option<Decimal>,
    pub tracked_by_siblings: bool,
    pub terms_changed: bool,
    pub reported_days: Vec<(chrono::NaiveDate, Decimal)>,
}

impl LineDelivery {
    pub fn tracked(&self) -> bool {
        self.linked_actual.is_some() || self.tracked_by_siblings
    }

    pub fn final_total(&self, quoted: Decimal) -> Decimal {
        if let Some(actual) = self.linked_actual {
            return actual.round_commercial(2);
        }
        if self.tracked_by_siblings || self.linked_quantity.is_some() {
            return Decimal::ZERO;
        }
        quoted
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ExtraService {
    pub fact: OrderServiceFact,
    pub quote_line_index: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DeliveryPlan {
    pub lines: Vec<LineDelivery>,
    pub extras: Vec<ExtraService>,
}

fn same_service(linked: &OrderServiceFact, fact: &OrderServiceFact) -> bool {
    match (linked.agency_service_id, fact.agency_service_id) {
        (Some(catalog), Some(other)) => catalog == other,
        (None, None) => {
            let wording = normalize(&linked.description);
            !wording.is_empty()
                && wording == normalize(&fact.description)
                && linked.unit_price.round_cents() == fact.unit_price.round_cents()
                && linked.vat_rate == fact.vat_rate
                && linked.discount_percent == fact.discount_percent
                && linked.is_cost_passthrough == fact.is_cost_passthrough
        }
        _ => false,
    }
}

pub(crate) fn delivery_plan(
    quote_lines: &[Value],
    facts: &[OrderServiceFact],
    editing: Option<Uuid>,
) -> DeliveryPlan {
    let mut linked_ids = quote_lines
        .iter()
        .filter_map(|line| json_uuid(line.get("source_order_leistung_id")))
        .collect::<BTreeSet<_>>();
    let mut links = Vec::with_capacity(quote_lines.len());
    for line in quote_lines {
        let linked = match json_uuid(line.get("source_order_leistung_id")) {
            Some(id) => facts.iter().find(|fact| fact.id == id),
            None => {
                let wording = line
                    .get("description")
                    .and_then(Value::as_str)
                    .map(normalize)
                    .unwrap_or_default();
                let found = facts.iter().find(|fact| {
                    !wording.is_empty()
                        && !linked_ids.contains(&fact.id)
                        && normalize(&fact.description) == wording
                });
                if let Some(fact) = found {
                    linked_ids.insert(fact.id);
                }
                found
            }
        };
        links.push(linked);
    }
    let sibling_line = |fact: &OrderServiceFact| {
        links
            .iter()
            .position(|linked| linked.is_some_and(|linked| same_service(linked, fact)))
    };

    let mut lines = links
        .iter()
        .zip(quote_lines)
        .map(|(linked, quote_line)| {
            let linked = *linked;
            LineDelivery {
                linked_actual: linked.filter(|fact| fact.delivered()).map(|fact| {
                    if fact.patient_billable {
                        fact.reported_quantity.unwrap_or(fact.quantity)
                    } else {
                        Decimal::ZERO
                    }
                }),
                linked_quantity: linked.map(|fact| fact.quantity),
                tracked_by_siblings: false,
                terms_changed: linked.is_some_and(|fact| quote_line_terms_differ(quote_line, fact)),
                reported_days: linked
                    .map(|fact| fact.reported_days.clone())
                    .unwrap_or_default(),
            }
        })
        .collect::<Vec<_>>();
    let mut extras = Vec::new();
    for fact in facts {
        if linked_ids.contains(&fact.id) || !fact.delivered() {
            continue;
        }
        let line_index = sibling_line(fact);
        if let Some(index) = line_index {
            lines[index].tracked_by_siblings = true;
        }
        if !fact.patient_billable || fact.billed_besides(editing) || fact.quantity <= Decimal::ZERO
        {
            continue;
        }
        extras.push(ExtraService {
            fact: fact.clone(),
            quote_line_index: line_index,
        });
    }
    DeliveryPlan { lines, extras }
}

pub(crate) fn extra_service_json(extra: &ExtraService) -> Value {
    let fact = &extra.fact;
    json!({
        "order_leistung_id": fact.id,
        "description": fact.description,
        "name": fact.name,
        "unit": fact.unit,
        "quantity": money::money_string(fact.quantity.round_commercial(2)),
        "unit_price": money::money_string(fact.unit_price),
        "vat_rate": money::money_string(fact.vat_rate),
        "discount_percent": money::money_string(fact.discount_percent),
        "is_cost_passthrough": fact.is_cost_passthrough,
        "quote_line_index": extra.quote_line_index,
        "invoice_note": fact.invoice_note,
    })
}

#[derive(serde::Deserialize)]
pub(super) struct OrderServiceSelection {
    pub(super) order_leistung_id: Uuid,
    pub(super) quantity: super::MoneyInput,
    pub(super) comment: Option<String>,
}

pub(crate) fn extra_service_line(
    fact: &OrderServiceFact,
    quantity: Decimal,
    comment: Option<String>,
) -> (Value, money::LineAmounts) {
    let vat_rate = money::billed_vat_rate(fact.is_cost_passthrough, fact.vat_rate);
    let amounts = money::line_amounts(quantity, fact.unit_price, vat_rate, fact.discount_percent);
    let mut line = json!({
        "description": fact.description,
        "quantity": money::money_string(quantity),
        "unit": fact.unit.clone().unwrap_or_else(|| "unit".to_string()),
        "unit_price": money::money_string(fact.unit_price),
        "vat_rate": money::money_string(vat_rate),
        "line_net": money::money_string(amounts.net),
        "line_vat": money::money_string(amounts.vat),
        "line_gross": money::money_string(amounts.gross),
        "is_cost_passthrough": fact.is_cost_passthrough,
        "source": FINAL_ORDER_SERVICE_SOURCE,
        "source_order_leistung_id": fact.id,
        "quoted_quantity": "0",
    });
    if let (Some(profile_id), Some(map)) = (fact.tax_profile_id, line.as_object_mut()) {
        map.insert("tax_profile_id".to_string(), json!(profile_id));
        if let Some(category) = fact.vat_category.as_deref() {
            map.insert("vat_category".to_string(), json!(category));
        }
    }
    if fact.discount_percent > Decimal::ZERO
        && let Some(map) = line.as_object_mut()
    {
        map.insert(
            "discount_percent".to_string(),
            json!(money::money_string(fact.discount_percent)),
        );
    }
    money::store_line_discount_amount(&mut line, quantity, fact.unit_price, amounts.net);
    if let Some(comment) = comment {
        super::line_comments::set_line_comment(&mut line, Some(comment));
    }
    (line, amounts)
}

pub(crate) const NOT_DELIVERED_CREDIT_SOURCE: &str = "final_not_delivered_credit";

pub(crate) const NOT_DELIVERED_CREDIT_SUFFIX: &str =
    "nicht erbracht – Gutschrift der Zwischenrechnung";

pub(crate) fn not_delivered_credit_line(
    quote_line: &Value,
    line_index: usize,
    billed_quantity: Decimal,
    credit_quantity: Decimal,
    billed: money::LineAmounts,
) -> Option<(Value, money::LineAmounts)> {
    if credit_quantity <= Decimal::ZERO
        || billed_quantity <= Decimal::ZERO
        || billed.net <= Decimal::ZERO
    {
        return None;
    }
    let is_cost_passthrough = money::json_line_pass_through(quote_line);
    let raw_vat_rate = json_decimal(quote_line.get("vat_rate"))
        .unwrap_or(Decimal::ZERO)
        .round_commercial(2);
    let vat_rate = money::billed_vat_rate(is_cost_passthrough, raw_vat_rate);
    let amounts = if credit_quantity >= billed_quantity {
        billed
    } else {
        let net = (billed.net * credit_quantity / billed_quantity).round_cents();
        let vat = money::vat_amount(net, vat_rate);
        money::LineAmounts {
            net,
            vat,
            gross: (net + vat).round_cents(),
        }
    };
    let amounts = money::LineAmounts {
        net: -amounts.net,
        vat: -amounts.vat,
        gross: -amounts.gross,
    };
    let description = quote_line
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("Leistung");
    let positive_net = (-amounts.net).round_cents();
    let candidate_unit = (positive_net / credit_quantity).round_cents();
    let (stored_quantity, unit_price) = if candidate_unit >= Decimal::ZERO
        && money::round_cents(-credit_quantity * candidate_unit) == amounts.net
    {
        (-credit_quantity, candidate_unit)
    } else {
        (-Decimal::ONE, positive_net)
    };
    let mut line = json!({
        "description": format!("{description} – {NOT_DELIVERED_CREDIT_SUFFIX}"),
        "quantity": money::money_string(stored_quantity),
        "unit": quote_line.get("unit").and_then(Value::as_str).unwrap_or("unit"),
        "unit_price": money::money_string(unit_price),
        "vat_rate": money::money_string(vat_rate),
        "line_net": money::money_string(amounts.net),
        "line_vat": money::money_string(amounts.vat),
        "line_gross": money::money_string(amounts.gross),
        "is_cost_passthrough": is_cost_passthrough,
        "source": NOT_DELIVERED_CREDIT_SOURCE,
        "credited_quote_line_index": line_index,
        "quoted_quantity": "0",
    });
    if let Some(map) = line.as_object_mut() {
        if let Some(service) = quote_line.get("source_order_leistung_id").cloned() {
            map.insert("credited_order_leistung_id".to_string(), service);
        }
        for key in ["tax_profile_id", "vat_category"] {
            if let Some(value) = quote_line.get(key).filter(|value| !value.is_null()) {
                map.insert(key.to_string(), value.clone());
            }
        }
    }
    Some((line, amounts))
}

pub(crate) fn reported_days_remark(days: &[(chrono::NaiveDate, Decimal)]) -> Option<String> {
    if days.is_empty() {
        return None;
    }
    let parts = days
        .iter()
        .map(|(day, hours)| {
            format!(
                "{} Std. am {}",
                crate::order_document_texts::format_quantity_de(*hours),
                day.format("%d.%m.%Y")
            )
        })
        .collect::<Vec<_>>();
    let mut remark = "Erbracht: ".to_string();
    for (index, part) in parts.iter().enumerate() {
        let separator = if index == 0 { "" } else { ", " };
        if remark.chars().count() + separator.len() + part.chars().count() > 290 {
            remark.push_str(" …");
            break;
        }
        remark.push_str(separator);
        remark.push_str(part);
    }
    Some(remark)
}

pub(crate) fn is_estimated_outlays_line(line: &Value) -> bool {
    money::json_line_pass_through(line)
        && line
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|text| text.trim() == ESTIMATED_OUTLAYS_DESCRIPTION)
}

pub(crate) const ESTIMATED_OUTLAYS_DESCRIPTION: &str = "Voraussichtliche Auslagen";

pub(super) const ORDER_SERVICE_NOT_BILLABLE: &str = "final_order_service_not_billable";
pub(super) const ORDER_SERVICE_NOT_PATIENT_BILLABLE: &str = "order_service_not_patient_billable";

pub(super) const FINAL_LINE_COUNTS_SEPARATE_SERVICE: &str = "final_line_counts_separate_service";

pub(super) fn append_order_service_lines(
    snapshot: &mut super::InvoiceCreationSnapshot,
    ctx: &super::QuoteInvoiceContext,
    invoice_type: &str,
    selections: &[OrderServiceSelection],
) -> Result<Vec<Uuid>, axum::response::Response> {
    use axum::http::StatusCode;
    if selections.is_empty() {
        return Ok(Vec::new());
    }
    if !matches!(invoice_type, "final" | "interim") || ctx.order_contract_terminated {
        return Err(super::err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a final or an interim invoice bills services outside the quote",
        ));
    }
    let quote_lines = ctx.line_items.as_array().cloned().unwrap_or_default();
    let plan = delivery_plan(
        &quote_lines,
        &ctx.order_service_facts,
        ctx.editing_invoice_id,
    );
    let mut seen = BTreeSet::new();
    let mut billed = Vec::new();
    let Some(lines) = snapshot.line_items.as_array_mut() else {
        return Err(super::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build the invoice lines",
        ));
    };
    for selection in selections {
        if !seen.insert(selection.order_leistung_id) {
            return Err(super::err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice line was selected more than once",
            ));
        }
        let Some(quantity) = selection.quantity.parse_decimal() else {
            return Err(super::err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid invoice line quantity",
            ));
        };
        let quantity = quantity.round_commercial(2);
        if quantity < Decimal::ZERO {
            return Err(super::err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice line quantity must be greater than zero",
            ));
        }
        if quantity == Decimal::ZERO {
            continue;
        }
        if ctx
            .order_service_facts
            .iter()
            .any(|fact| fact.id == selection.order_leistung_id && !fact.patient_billable)
        {
            return Err(super::coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                ORDER_SERVICE_NOT_PATIENT_BILLABLE,
                "The service is recorded as not billed to the patient",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        }
        let Some(extra) = plan
            .extras
            .iter()
            .find(|extra| extra.fact.id == selection.order_leistung_id)
        else {
            return Err(super::coded_err(
                StatusCode::CONFLICT,
                ORDER_SERVICE_NOT_BILLABLE,
                "The service is not a delivered, unbilled service of this order outside the quote",
                json!({ "order_leistung_id": selection.order_leistung_id }),
            ));
        };
        if quantity > extra.fact.quantity.round_commercial(2) {
            return Err(super::coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_service_quantity_above_delivered",
                "The billed quantity is above the delivered quantity",
                json!({ "order_leistung_id": extra.fact.id }),
            ));
        }
        if invoice_type == "interim" && quantity != extra.fact.quantity.round_commercial(2) {
            return Err(super::coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "interim_order_service_whole",
                "An interim invoice bills a service outside the estimate with its whole delivered quantity",
                json!({ "order_leistung_id": extra.fact.id }),
            ));
        }
        let comment = match selection.comment.as_deref() {
            None => extra.fact.invoice_note.clone(),
            Some(comment) => super::line_comments::normalize_line_comment(Some(comment))
                .map_err(|message| super::err(StatusCode::UNPROCESSABLE_ENTITY, message))?,
        };
        if let Some(index) = extra.quote_line_index {
            let own_delivered = plan.lines.get(index).map(|delivery| {
                let quoted = quote_lines
                    .get(index)
                    .and_then(|line| json_decimal(line.get("quantity")))
                    .unwrap_or(Decimal::ZERO)
                    .round_commercial(2);
                delivery.final_total(quoted)
            });
            let estimate_quantity = lines
                .iter()
                .filter(|line| {
                    !is_order_service_line(line)
                        && line.get("quote_line_index").and_then(Value::as_u64)
                            == u64::try_from(index).ok()
                })
                .filter_map(|line| json_decimal(line.get("quantity")))
                .sum::<Decimal>();
            if let Some(own_delivered) = own_delivered
                && plan.lines[index].linked_actual.is_some()
                && estimate_quantity > own_delivered
            {
                return Err(super::coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    FINAL_LINE_COUNTS_SEPARATE_SERVICE,
                    "The estimate line bills hours another line of this invoice already bills",
                    json!({ "quote_line_index": index, "order_leistung_id": extra.fact.id }),
                ));
            }
        }
        let (line, amounts) = extra_service_line(&extra.fact, quantity, comment);
        lines.push(line);
        snapshot.total_net = (snapshot.total_net + amounts.net).round_cents();
        snapshot.total_vat = (snapshot.total_vat + amounts.vat).round_cents();
        snapshot.total_gross = (snapshot.total_gross + amounts.gross).round_cents();
        billed.push(extra.fact.id);
    }
    Ok(billed)
}

pub(super) fn current_order_service_lines(line_items: &Value) -> Vec<OrderServiceSelection> {
    line_items
        .as_array()
        .into_iter()
        .flatten()
        .filter(|line| is_order_service_line(line))
        .filter_map(|line| {
            Some(OrderServiceSelection {
                order_leistung_id: json_uuid(line.get("source_order_leistung_id"))?,
                quantity: super::MoneyInput::String(money::money_string(
                    json_decimal(line.get("quantity")).unwrap_or(Decimal::ZERO),
                )),
                comment: super::line_comments::line_comment(line),
            })
        })
        .collect()
}

pub(crate) fn is_order_service_line(line: &Value) -> bool {
    line.get("source").and_then(Value::as_str) == Some(FINAL_ORDER_SERVICE_SOURCE)
}

pub(super) async fn ensure_order_services_unbilled_tx(
    conn: &mut sqlx::PgConnection,
    excluded: Option<Uuid>,
    service_ids: &[Uuid],
) -> Result<(), axum::response::Response> {
    use axum::http::StatusCode;
    if service_ids.is_empty() {
        return Ok(());
    }
    sqlx::query("SELECT id FROM order_leistungen WHERE id = ANY($1) ORDER BY id FOR UPDATE")
        .bind(service_ids)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| {
            tracing::error!(%error, "lock the services of a final invoice");
            super::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create invoice",
            )
        })?;
    let taken = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT service.id
           FROM order_leistungen service
           WHERE service.id = ANY($1)
             AND (
                 service.status = 'cancelled'
                 OR (
                     service.status = 'invoiced'
                     -- Invoices credited in full give the service back.
                     AND NOT EXISTS (
                         SELECT 1 FROM invoices credited
                         WHERE (credited.order_id = service.order_id OR credited.patient_id = service.patient_id)
                           AND credited.status <> 'cancelled'
                           AND credited.total_gross > 0
                           AND credited.credited_amount >= credited.total_gross
                           AND (
                               EXISTS (
                                   SELECT 1 FROM invoice_order_line_allocations allocation
                                   WHERE allocation.invoice_id = credited.id
                                     AND allocation.order_leistung_id = service.id
                               )
                               OR credited.line_items @> jsonb_build_array(
                                   jsonb_build_object('source_order_leistung_id', service.id::text)
                               )
                           )
                     )
                 )
                 OR EXISTS (
                     SELECT 1
                     FROM invoices invoice
                     WHERE (invoice.order_id = service.order_id OR invoice.patient_id = service.patient_id)
                       AND invoice.status <> 'cancelled'
                       AND invoice.invoice_type <> 'advance'
                       AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
                       AND ($2::UUID IS NULL OR invoice.id <> $2)
                       AND (
                           EXISTS (
                               SELECT 1 FROM invoice_order_line_allocations allocation
                               WHERE allocation.invoice_id = invoice.id
                                 AND allocation.order_leistung_id = service.id
                           )
                           OR invoice.line_items @> jsonb_build_array(
                               jsonb_build_object('source_order_leistung_id', service.id::text)
                           )
                       )
                 )
             )
           ORDER BY service.id"#,
    )
    .bind(service_ids)
    .bind(excluded)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, "lock the services of a final invoice");
        super::err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create invoice")
    })?;
    if let Some(service_id) = taken.first() {
        return Err(super::coded_err(
            StatusCode::CONFLICT,
            ORDER_SERVICE_NOT_BILLABLE,
            "The service is not a delivered, unbilled service of this order outside the quote",
            json!({ "order_leistung_id": service_id }),
        ));
    }
    Ok(())
}

const SERVICE_BILLED_SQL: &str = r#"EXISTS (
    SELECT 1
    FROM invoices billing
    WHERE (billing.order_id = service.order_id OR billing.patient_id = service.patient_id)
      AND billing.status <> 'cancelled'
      AND billing.invoice_type <> 'advance'
      AND (billing.total_gross <= 0 OR billing.credited_amount < billing.total_gross)
      AND (
          EXISTS (
              SELECT 1 FROM invoice_order_line_allocations allocation
              WHERE allocation.invoice_id = billing.id
                AND allocation.order_leistung_id = service.id
          )
          OR billing.line_items @> jsonb_build_array(
              jsonb_build_object('source_order_leistung_id', service.id::text)
          )
      )
)"#;

const NOT_DELIVERED_REASON: &str = "Nicht erbracht – nicht in der Schlussrechnung";

#[derive(Debug, Default)]
pub(super) struct SettledLeftovers {
    pub cancelled: Vec<Uuid>,
    pub waived: Vec<Uuid>,
}

pub(super) async fn settle_leftovers_tx(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
    actor_id: Uuid,
) -> Result<SettledLeftovers, sqlx::Error> {
    let applies = sqlx::query_scalar::<_, bool>(
        r#"SELECT invoice.invoice_type = 'final'
                  AND invoice.quote_id IS NOT NULL
                  AND NOT EXISTS (
                      SELECT 1 FROM order_termination_settlements settlement
                      WHERE settlement.final_invoice_id = invoice.id
                  )
           FROM invoices invoice WHERE invoice.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or(false);
    if !applies {
        return Ok(SettledLeftovers::default());
    }
    let cancelled = sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(format!(
        r#"UPDATE order_leistungen service
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = $3, final_settlement_invoice_id = $1
           FROM invoices final_invoice
           JOIN quotes quote ON quote.id = final_invoice.quote_id
           WHERE final_invoice.id = $1
             AND service.order_id = final_invoice.order_id
             AND service.status = 'planned'
             AND quote.line_items @> jsonb_build_array(
                 jsonb_build_object('source_order_leistung_id', service.id::text)
             )
             AND NOT {billed}
           RETURNING service.id"#,
        billed = SERVICE_BILLED_SQL,
    )))
    .bind(invoice_id)
    .bind(actor_id)
    .bind(NOT_DELIVERED_REASON)
    .fetch_all(&mut *conn)
    .await?;
    let waived = sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(format!(
        r#"UPDATE order_leistungen service
           SET billing_waived_at = now(), final_settlement_invoice_id = $1
           FROM invoices final_invoice
           WHERE final_invoice.id = $1
             AND service.order_id = final_invoice.order_id
             AND service.status IN ('delivered', 'approved')
             AND service.billing_waived_at IS NULL
             AND NOT {billed}
           RETURNING service.id"#,
        billed = SERVICE_BILLED_SQL,
    )))
    .bind(invoice_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(SettledLeftovers { cancelled, waived })
}

pub(super) async fn reopen_leftovers_tx(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
) -> Result<SettledLeftovers, sqlx::Error> {
    let cancelled = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE order_leistungen
           SET status = 'planned', cancelled_at = NULL, cancelled_by = NULL,
               cancellation_reason = NULL, final_settlement_invoice_id = NULL
           WHERE final_settlement_invoice_id = $1 AND status = 'cancelled'
           RETURNING id"#,
    )
    .bind(invoice_id)
    .fetch_all(&mut *conn)
    .await?;
    let waived = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE order_leistungen
           SET billing_waived_at = NULL, final_settlement_invoice_id = NULL
           WHERE final_settlement_invoice_id = $1 AND billing_waived_at IS NOT NULL
           RETURNING id"#,
    )
    .bind(invoice_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(SettledLeftovers { cancelled, waived })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: u128, status: &str, quantity: &str, catalog: Option<u128>) -> OrderServiceFact {
        OrderServiceFact {
            id: Uuid::from_u128(id),
            status: status.to_string(),
            delivery_recorded: true,
            quantity: Decimal::from_str(quantity).unwrap(),
            reported_quantity: None,
            reported_days: Vec::new(),
            agency_service_id: catalog.map(Uuid::from_u128),
            description: format!("Service {id}"),
            name: format!("Service {id}"),
            unit: None,
            unit_price: Decimal::from(60),
            vat_rate: Decimal::from(19),
            discount_percent: Decimal::ZERO,
            is_cost_passthrough: false,
            tax_profile_id: None,
            vat_category: None,
            billing_invoice_ids: Vec::new(),
            credited_invoice_ids: Vec::new(),
            waived: false,
            patient_billable: true,
            invoice_note: None,
        }
    }

    fn line(service: u128, quantity: &str) -> Value {
        json!({
            "description": "Dolmetscherstunden",
            "quantity": quantity,
            "source_order_leistung_id": Uuid::from_u128(service).to_string(),
        })
    }

    fn dec(value: &str) -> Decimal {
        Decimal::from_str(value).unwrap()
    }

    #[test]
    fn an_approved_report_gives_the_line_its_actual_hours() {
        let plan = delivery_plan(
            &[line(1, "3")],
            &[fact(1, "approved", "5", Some(100))],
            None,
        );
        assert_eq!(plan.lines[0].linked_actual, Some(dec("5")));
        assert_eq!(plan.lines[0].final_total(dec("3")), dec("5"));
        assert!(plan.extras.is_empty());
    }

    #[test]
    fn a_line_whose_service_is_still_planned_proposes_nothing() {
        let plan = delivery_plan(&[line(1, "1")], &[fact(1, "planned", "1", Some(100))], None);
        assert!(!plan.lines[0].tracked());
        assert_eq!(plan.lines[0].final_total(dec("1")), Decimal::ZERO);
    }

    #[test]
    fn a_line_linking_no_service_keeps_the_estimate() {
        let unlinked = json!({ "description": "Altes Angebot", "quantity": "2" });
        let plan = delivery_plan(&[unlinked], &[fact(1, "planned", "3", Some(100))], None);
        assert_eq!(plan.lines[0].final_total(dec("2")), dec("2"));
    }

    #[test]
    fn a_pass_through_service_bills_zero_vat() {
        let facts = parse_facts(&json!([{
            "id": Uuid::from_u128(9).to_string(),
            "status": "delivered",
            "quantity": "1",
            "description": "Klinik MRT",
            "unit_price": "1200",
            "vat_rate": "19",
            "is_cost_passthrough": true,
        }]));
        assert_eq!(facts[0].vat_rate, Decimal::ZERO);
        let (line, amounts) = extra_service_line(&facts[0], dec("1"), None);
        assert_eq!(line["vat_rate"], "0");
        assert_eq!(amounts.vat, Decimal::ZERO);
        assert_eq!(amounts.gross, dec("1200"));
    }

    #[test]
    fn delivered_units_of_a_planned_block_are_proposed_under_its_line() {
        let plan = delivery_plan(
            &[line(1, "3")],
            &[
                fact(1, "planned", "1", Some(200)),
                fact(2, "delivered", "1", Some(200)),
                fact(3, "delivered", "1", Some(200)),
            ],
            None,
        );
        assert!(plan.lines[0].tracked());
        assert_eq!(plan.lines[0].final_total(dec("3")), Decimal::ZERO);
        assert_eq!(plan.extras.len(), 2);
        assert!(
            plan.extras
                .iter()
                .all(|extra| extra.quote_line_index == Some(0))
        );
    }

    #[test]
    fn split_delivery_of_a_manual_line_is_proposed_under_its_line() {
        let mut first = fact(1, "delivered", "2", None);
        first.description = "T4 Begleitung  Rabatt".to_string();
        first.discount_percent = dec("10");
        let mut second = first.clone();
        second.id = Uuid::from_u128(2);
        second.quantity = dec("1");
        second.description = "t4 begleitung rabatt".to_string();
        let mut other = second.clone();
        other.id = Uuid::from_u128(3);
        other.description = "Begleitung Flughafen".to_string();
        let mut repriced = second.clone();
        repriced.id = Uuid::from_u128(4);
        repriced.unit_price = dec("75");
        let plan = delivery_plan(&[line(1, "3")], &[first, second, other, repriced], None);
        assert_eq!(plan.lines[0].linked_actual, Some(dec("2")));
        assert!(plan.lines[0].tracked_by_siblings);
        let index_of = |id: u128| {
            plan.extras
                .iter()
                .find(|extra| extra.fact.id == Uuid::from_u128(id))
                .map(|extra| extra.quote_line_index)
        };
        assert_eq!(index_of(2), Some(Some(0)));
        assert_eq!(index_of(3), Some(None));
        assert_eq!(index_of(4), Some(None));
        let mut catalogue = fact(5, "delivered", "1", Some(100));
        catalogue.description = "T4 Begleitung Rabatt".to_string();
        catalogue.discount_percent = dec("10");
        let mut manual = fact(1, "delivered", "2", None);
        manual.description = "T4 Begleitung Rabatt".to_string();
        manual.discount_percent = dec("10");
        let plan = delivery_plan(&[line(1, "3")], &[manual, catalogue], None);
        assert_eq!(plan.extras[0].quote_line_index, None);
    }

    #[test]
    fn a_service_outside_the_estimate_is_proposed_without_a_line() {
        let mut billed = fact(3, "approved", "2", Some(300));
        billed.billing_invoice_ids = vec![Uuid::from_u128(77)];
        let plan = delivery_plan(
            &[line(1, "3")],
            &[
                fact(1, "approved", "3", Some(100)),
                fact(2, "approved", "1", Some(999)),
                billed.clone(),
                fact(4, "planned", "1", Some(888)),
            ],
            None,
        );
        assert_eq!(plan.extras.len(), 1);
        assert_eq!(plan.extras[0].fact.id, Uuid::from_u128(2));
        assert_eq!(plan.extras[0].quote_line_index, None);
        let plan = delivery_plan(&[line(1, "3")], &[billed], Some(Uuid::from_u128(77)));
        assert_eq!(plan.extras.len(), 1);
    }
}
