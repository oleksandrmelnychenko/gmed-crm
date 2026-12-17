use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::document::{ORDER_PLANNED_PERIOD_SQL, SERVICE_NOT_RENDERED_SQL};
use super::final_delivery::NOT_DELIVERED_CREDIT_SOURCE;

pub const SERVICE_DATE_KEY: &str = "service_date";
pub const SERVICE_DATE_TO_KEY: &str = "service_date_to";

pub(crate) use gmed_doc_pdfs::invoices::types::ServiceDays;

const UNDATED_SOURCES: &[&str] = &["advance_prepayment", NOT_DELIVERED_CREDIT_SOURCE];

fn uuid_of(item: &Value, key: &str) -> Option<Uuid> {
    item.get(key)
        .and_then(Value::as_str)
        .and_then(|raw| Uuid::parse_str(raw.trim()).ok())
}

fn source_of(item: &Value) -> Option<&str> {
    item.get("source").and_then(Value::as_str)
}

fn own_day(item: &Value) -> Option<NaiveDate> {
    if source_of(item) == Some("concierge_service") {
        return item
            .get("source_service_date")
            .and_then(Value::as_str)
            .and_then(|raw| DateTime::parse_from_rfc3339(raw.trim()).ok())
            .map(|instant| gmed_doc_engine::app_time::date_of(instant.with_timezone(&Utc)));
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

pub async fn order_service_days<'e, E>(
    executor: E,
    service_ids: &[Uuid],
) -> Result<HashMap<Uuid, ServiceDays>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    if service_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let appointment_day = gmed_ops_core::service_day::appointment_day_sql("service");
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
               SELECT {appointment_day} AS appointment_day,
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

pub async fn invoice_line_days<'e, E>(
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

/// The order of the printed positions (owner 2026-12-17): by day, the earliest
/// first, whatever the service; positions without a day keep their place at the
/// end. Only for output: credit notes, remarks and allocations address a
/// position by its index in the stored list, so that list is never reordered.
pub(super) fn printed_order(
    days: Option<ServiceDays>,
) -> (bool, Option<(NaiveDate, Option<NaiveDate>)>) {
    (days.is_none(), days.map(|days| (days.day, days.until)))
}

pub async fn attach_invoice_line_days<'e, E>(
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
    } else {
        map.remove(SERVICE_DATE_TO_KEY);
    }
}

pub async fn attach_quote_service_days<'e, E>(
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
    fn positions_are_printed_by_day_across_services_and_undated_ones_last() {
        let day = |day: u32| NaiveDate::from_ymd_opt(2026, 12, day).expect("day");
        let mut lines = [
            ("Dolmetscher", Some(ServiceDays::single(day(10)))),
            ("Anzahlung", None),
            ("Dolmetscher", Some(ServiceDays::single(day(9)))),
            (
                "Betreuung",
                Some(ServiceDays {
                    day: day(10),
                    until: Some(day(12)),
                }),
            ),
            ("Fahrt", Some(ServiceDays::single(day(10)))),
            ("Dolmetscher", Some(ServiceDays::single(day(11)))),
            ("Gutschrift", None),
        ];
        lines.sort_by_key(|(_, days)| printed_order(*days));
        let printed = lines
            .iter()
            .map(|(name, days)| (*name, days.map(|days| days.day)))
            .collect::<Vec<_>>();
        assert_eq!(
            printed,
            vec![
                ("Dolmetscher", Some(day(9))),
                ("Dolmetscher", Some(day(10))),
                ("Fahrt", Some(day(10))),
                ("Betreuung", Some(day(10))),
                ("Dolmetscher", Some(day(11))),
                ("Anzahlung", None),
                ("Gutschrift", None),
            ]
        );
    }

    #[test]
    fn a_concierge_position_and_a_receipt_carry_their_own_day() {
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
