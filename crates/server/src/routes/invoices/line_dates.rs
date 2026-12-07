//! The day each invoice position was rendered (owner 2026-11-28).
//!
//! The owner's sample invoice has a first column «Datum»: every position
//! carries its own day, so two hours of interpreting yesterday and three
//! today are two rows. The order already keeps the days apart — every
//! interpreter report and every completed visit is an order service of its
//! own, dated by its appointment — so a position is dated by its service:
//!
//! - an order service: the day of its appointment (the visit, the visit an
//!   interpreter report covers, the service group's visit), else the day
//!   staff stated when marking it delivered (`order_leistungen.service_date`).
//!   A service with neither keeps the day it was marked delivered only in an
//!   order without a planned period — the rule the invoice's «Leistungszeitraum»
//!   follows (`document::load_invoice_service_period`), so a position never
//!   states a day outside the period printed above it;
//! - a Concierge service: the day it started;
//! - a re-billed receipt or supplier invoice: the date of that document.
//!
//! A position without a rendered service has no day: an advance, a service
//! still planned, a planned block whose units were delivered on positions of
//! their own, the credit for what was not delivered. Neither has a position
//! of more hours than the interpreter report it is linked to (hours invoiced
//! ahead, the first report linked afterwards): one day would stand for hours
//! of other days. Nothing is stored: the
//! days are read when the invoice is printed or shown, and the stored PDF of
//! a released invoice keeps what it was printed with.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::document::{
    ORDER_PLANNED_PERIOD_SQL, ORDER_SERVICE_APPOINTMENT_DAY_SQL, SERVICE_NOT_RENDERED_SQL,
};
use super::final_delivery::NOT_DELIVERED_CREDIT_SOURCE;

/// The key a position carries in API answers: `YYYY-MM-DD`.
pub(crate) const SERVICE_DATE_KEY: &str = "service_date";
/// The last day of a position rendered over a period: `YYYY-MM-DD`.
pub(crate) const SERVICE_DATE_TO_KEY: &str = "service_date_to";

/// The day a service was rendered and, for a period, its last day (later
/// than `day`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ServiceDays {
    pub day: NaiveDate,
    pub until: Option<NaiveDate>,
}

impl ServiceDays {
    fn single(day: NaiveDate) -> Self {
        Self { day, until: None }
    }

    /// «30.11.2026» or «30.11.2026–08.12.2026» (invoices are German).
    pub(crate) fn label_de(&self) -> String {
        let day = self.day.format("%d.%m.%Y").to_string();
        match self.until {
            Some(until) => format!("{day}–{}", until.format("%d.%m.%Y")),
            None => day,
        }
    }
}

/// Positions that state no service day whatever they link to.
const UNDATED_SOURCES: &[&str] = &["advance_prepayment", NOT_DELIVERED_CREDIT_SOURCE];

fn uuid_of(item: &Value, key: &str) -> Option<Uuid> {
    item.get(key)
        .and_then(Value::as_str)
        .and_then(|raw| Uuid::parse_str(raw.trim()).ok())
}

fn source_of(item: &Value) -> Option<&str> {
    item.get("source").and_then(Value::as_str)
}

/// The day a position states by itself, without its order service.
fn own_day(item: &Value) -> Option<NaiveDate> {
    if source_of(item) == Some("concierge_service") {
        return item
            .get("source_service_date")
            .and_then(Value::as_str)
            .and_then(|raw| DateTime::parse_from_rfc3339(raw.trim()).ok())
            .map(|instant| crate::app_time::date_of(instant.with_timezone(&Utc)));
    }
    if source_of(item) == Some(super::counterparty::COUNTERPARTY_LINE_SOURCE)
        && let Some(day) = item
            .get(SERVICE_DATE_KEY)
            .and_then(Value::as_str)
            .and_then(|raw| NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok())
    {
        return Some(day);
    }
    item.get("source_invoice_date")
        .and_then(Value::as_str)
        .and_then(|raw| NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok())
}

/// The day each of these order services was rendered, with the last day of
/// a service rendered over a period (basket, client 2026-12-01: «30.11.2026–
/// 08.12.2026»). A service that is cancelled or not rendered yet is left out.
pub(crate) async fn order_service_days<'e, E>(
    executor: E,
    service_ids: &[Uuid],
) -> Result<HashMap<Uuid, ServiceDays>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    if service_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let sql = format!(
        r#"SELECT service.id,
                  CASE
                      -- More hours than the linked report: not one day's work.
                      WHEN EXISTS (
                          SELECT 1 FROM interpreter_reports report
                          WHERE report.id = service.source_interpreter_report_id
                            AND report.hours < service.quantity
                      ) THEN NULL
                      ELSE COALESCE(
                          dated.appointment_day,
                          service.service_date,
                          CASE WHEN planned.first_day IS NULL THEN dated.delivered_day END
                      )
                  END AS service_day,
                  CASE WHEN dated.appointment_day IS NULL AND service.service_date IS NOT NULL
                       THEN service.service_date_to END AS service_day_to
           FROM order_leistungen service
           LEFT JOIN orders o ON o.id = service.order_id
           CROSS JOIN LATERAL (
               SELECT {ORDER_SERVICE_APPOINTMENT_DAY_SQL} AS appointment_day,
                      (service.delivered_at AT TIME ZONE 'Europe/Berlin')::date AS delivered_day
           ) dated
           CROSS JOIN {ORDER_PLANNED_PERIOD_SQL}
           WHERE service.id = ANY($1)
             AND service.status <> 'cancelled'
             AND NOT {SERVICE_NOT_RENDERED_SQL}"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(service_ids)
        .fetch_all(executor)
        .await?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let id = row.try_get::<Uuid, _>("id").ok()?;
            let day = row
                .try_get::<Option<NaiveDate>, _>("service_day")
                .ok()
                .flatten()?;
            let until = row
                .try_get::<Option<NaiveDate>, _>("service_day_to")
                .ok()
                .flatten()
                .filter(|until| *until > day);
            Some((id, ServiceDays { day, until }))
        })
        .collect())
}

/// The service day (or period) of every position of an invoice, by position.
pub(crate) async fn invoice_line_days<'e, E>(
    executor: E,
    line_items: &Value,
) -> Result<Vec<Option<ServiceDays>>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let Some(items) = line_items.as_array() else {
        return Ok(Vec::new());
    };
    let dated =
        |item: &Value| !source_of(item).is_some_and(|source| UNDATED_SOURCES.contains(&source));
    let service_ids = items
        .iter()
        .filter(|item| dated(item) && own_day(item).is_none())
        .filter_map(|item| uuid_of(item, "source_order_leistung_id"))
        .collect::<Vec<_>>();
    let days = order_service_days(executor, &service_ids).await?;
    Ok(items
        .iter()
        .map(|item| {
            if !dated(item) {
                return None;
            }
            own_day(item).map(ServiceDays::single).or_else(|| {
                uuid_of(item, "source_order_leistung_id").and_then(|id| days.get(&id).copied())
            })
        })
        .collect())
}

/// Adds [`SERVICE_DATE_KEY`] to the positions of an invoice that have a day
/// (the detail view lists it).
pub(crate) async fn attach_invoice_line_days<'e, E>(
    executor: E,
    line_items: &mut Value,
) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let days = invoice_line_days(executor, line_items).await?;
    for (item, day) in line_items.as_array_mut().into_iter().flatten().zip(days) {
        if let (Some(map), Some(day)) = (item.as_object_mut(), day) {
            insert_days(map, day);
        }
    }
    Ok(())
}

fn insert_days(map: &mut serde_json::Map<String, Value>, days: ServiceDays) {
    map.insert(SERVICE_DATE_KEY.to_string(), json!(days.day.to_string()));
    if let Some(until) = days.until {
        map.insert(SERVICE_DATE_TO_KEY.to_string(), json!(until.to_string()));
    }
}

/// Adds [`SERVICE_DATE_KEY`] to what the quote API offers an invoice: the
/// quote lines (`line_items`, by their order service) and the delivered
/// services outside the estimate (`delivered_services_outside_quote`), so the
/// create dialog shows the day beside each position.
pub(crate) async fn attach_quote_service_days<'e, E>(
    executor: E,
    quotes: &mut [Value],
) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    const LISTS: [(&str, &str); 2] = [
        ("line_items", "source_order_leistung_id"),
        ("delivered_services_outside_quote", "order_leistung_id"),
    ];
    let mut service_ids = Vec::new();
    for quote in quotes.iter() {
        for (list, key) in LISTS {
            for item in quote
                .get(list)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(id) = uuid_of(item, key) {
                    service_ids.push(id);
                }
            }
        }
    }
    let days = order_service_days(executor, &service_ids).await?;
    if days.is_empty() {
        return Ok(());
    }
    for quote in quotes.iter_mut() {
        for (list, key) in LISTS {
            for item in quote
                .get_mut(list)
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                let day = uuid_of(item, key).and_then(|id| days.get(&id).copied());
                if let (Some(map), Some(day)) = (item.as_object_mut(), day) {
                    insert_days(map, day);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_concierge_position_and_a_receipt_carry_their_own_day() {
        // 23:30 UTC is already the next day in Berlin.
        let concierge = json!({
            "source": "concierge_service",
            "source_service_date": "2026-11-27T23:30:00+00:00",
        });
        assert_eq!(own_day(&concierge), NaiveDate::from_ymd_opt(2026, 11, 28));
        let receipt = json!({ "source": "external_invoice", "source_invoice_date": "2026-11-18" });
        assert_eq!(own_day(&receipt), NaiveDate::from_ymd_opt(2026, 11, 18));
        assert_eq!(own_day(&json!({ "description": "Dolmetscher" })), None);
    }
}
