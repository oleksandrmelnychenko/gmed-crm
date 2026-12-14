use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::invoices::types::{
    DeductedAdvance, VatBreakdownRow, VatGroupKind, advance_vat_rows, deducted_advance_rows,
    finish_vat_rows, vat_breakdown, zero_rate_exemption_note,
};
pub(crate) use gmed_doc_pdfs::invoices::types::{
    InvoiceRecipient, ReceivedPayment, ServicesNotRendered, SetOffAdvanceRest, StatedServicePeriod,
    missing_address_parts,
};

pub(super) const RECIPIENT_COLUMNS: &str = r#"
    COALESCE(i.recipient_snapshot, invoice_recipient_resolve(
        i.patient_id, i.payer_patient_id, i.payer_patient_relation_id,
        i.payer_contact_name, i.payer_contact_email,
        i.payer_address_street, i.payer_address_zip, i.payer_address_city,
        i.payer_address_country, i.payer_address_supplement,
        i.recipient_provider_id, i.recipient_provider_doctor_id,
        i.recipient_entity_type, i.recipient_entity_id,
        i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference
    )) AS rcpt_recipient,
    i.recipient_snapshot IS NOT NULL AS rcpt_frozen
"#;

pub(super) fn recipient_from_row(row: &PgRow) -> InvoiceRecipient {
    let value = row
        .try_get::<Option<Value>, _>("rcpt_recipient")
        .unwrap_or_default()
        .unwrap_or(Value::Null);
    let frozen = row.try_get::<bool, _>("rcpt_frozen").unwrap_or(false);
    InvoiceRecipient::from_json(&value, frozen)
}

pub(super) async fn read_recipient<D: super::payer::PayerLeadDeps>(
    conn: &mut PgConnection,
    row: &PgRow,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
    deps: &D,
) -> Result<InvoiceRecipient, sqlx::Error> {
    let mut value = row
        .try_get::<Option<Value>, _>("rcpt_recipient")
        .unwrap_or_default()
        .unwrap_or(Value::Null);
    if row.try_get::<bool, _>("rcpt_frozen").unwrap_or(false) {
        return Ok(InvoiceRecipient::from_json(&value, true));
    }
    if let Some(patient_id) = patient_id {
        super::payer::add_declared_recipient_details(conn, &mut value, patient_id, order_id, deps)
            .await?;
        let mut recipient = InvoiceRecipient::from_json(&value, false);
        if recipient.is_payer {
            recipient.service_recipient_name =
                live_service_recipient_name(conn, &value, patient_id, order_id).await?;
        }
        return Ok(recipient);
    }
    Ok(InvoiceRecipient::from_json(&value, false))
}

pub(super) async fn resolve_live_recipient<D: super::payer::PayerLeadDeps>(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    deps: &D,
) -> Result<Value, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT i.patient_id, i.order_id, invoice_recipient_resolve(
               i.patient_id, i.payer_patient_id, i.payer_patient_relation_id,
               i.payer_contact_name, i.payer_contact_email,
               i.payer_address_street, i.payer_address_zip, i.payer_address_city,
               i.payer_address_country, i.payer_address_supplement,
               i.recipient_provider_id, i.recipient_provider_doctor_id,
               i.recipient_entity_type, i.recipient_entity_id,
               i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference) AS recipient
           FROM invoices i WHERE i.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Value::Null);
    };
    let mut recipient = row
        .try_get::<Option<Value>, _>("recipient")?
        .unwrap_or(Value::Null);
    if let Some(patient_id) = row.try_get::<Option<Uuid>, _>("patient_id")? {
        super::payer::add_declared_recipient_details(
            conn,
            &mut recipient,
            patient_id,
            row.try_get("order_id")?,
            deps,
        )
        .await?;
    }
    Ok(recipient)
}

pub(super) async fn load_invoice_recipient<D: super::payer::PayerLeadDeps>(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    deps: &D,
) -> Result<Option<InvoiceRecipient>, sqlx::Error> {
    let sql = format!(
        "SELECT {RECIPIENT_COLUMNS}, i.patient_id, i.order_id FROM invoices i WHERE i.id = $1"
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    read_recipient(
        conn,
        &row,
        row.try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        row.try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        deps,
    )
    .await
    .map(Some)
}

pub(super) async fn live_service_recipient_name(
    conn: &mut PgConnection,
    recipient: &Value,
    patient_id: Uuid,
    order_id: Option<Uuid>,
) -> Result<Option<String>, sqlx::Error> {
    let party = gmed_ops_core::contracting_party::resolve(
        conn,
        patient_id,
        order_id,
        None,
        gmed_doc_engine::app_time::today(),
    )
    .await?;
    let named = super::payer::recipient_is_named_party(
        recipient.get("name").and_then(Value::as_str),
        &party,
    );
    Ok((!party.is_recipient(recipient) && !named).then(|| party.debtor_name()))
}

pub(super) async fn load_invoice_service_period(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    line_items: &Value,
) -> Result<Option<(NaiveDate, NaiveDate)>, sqlx::Error> {
    let mut service_days = concierge_service_days(line_items);
    let source_line_ids = super::extract_source_line_ids(line_items);
    if !source_line_ids.is_empty() {
        let sql = format!(
            r#"SELECT min(days.first_day) AS first_day, max(days.last_day) AS last_day
               FROM (
                   -- The day staff stated when marking the service delivered
                   -- comes right after the service's own appointment.
                   SELECT COALESCE(dated.appointment_day, service.service_date,
                                   planned.first_day, dated.delivered_day) AS first_day,
                          -- A basket item over a period ends on its last day.
                          COALESCE(dated.appointment_day,
                                   GREATEST(service.service_date, service.service_date_to),
                                   planned.last_day, dated.delivered_day) AS last_day
                   FROM order_leistungen service
                   LEFT JOIN orders o ON o.id = service.order_id
                   CROSS JOIN LATERAL (
                       SELECT {ORDER_SERVICE_APPOINTMENT_DAY_SQL} AS appointment_day,
                              (service.delivered_at AT TIME ZONE 'Europe/Berlin')::date
                                  AS delivered_day
                   ) dated
                   CROSS JOIN {ORDER_PLANNED_PERIOD_SQL}
                   WHERE service.id = ANY($1)
               ) days"#
        );
        let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(&source_line_ids)
            .fetch_one(&mut *conn)
            .await?;
        service_days.extend(
            row.try_get::<Option<NaiveDate>, _>("first_day")
                .unwrap_or_default(),
        );
        service_days.extend(
            row.try_get::<Option<NaiveDate>, _>("last_day")
                .unwrap_or_default(),
        );
    }
    let supplier_days = supplier_invoice_days(line_items);
    if !service_days.is_empty() {
        service_days.extend(supplier_days);
        return Ok(day_span(&service_days));
    }
    let line_count = line_items.as_array().map_or(0, Vec::len);
    if !supplier_days.is_empty() && supplier_days.len() == line_count {
        return Ok(day_span(&supplier_days));
    }

    match order_id {
        Some(order_id) => order_planned_period(conn, order_id).await,
        None => Ok(None),
    }
}

pub(crate) async fn order_planned_period(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<Option<(NaiveDate, NaiveDate)>, sqlx::Error> {
    let sql = format!(
        "SELECT planned.first_day, planned.last_day FROM orders o, {ORDER_PLANNED_PERIOD_SQL} WHERE o.id = $1"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(order_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row.and_then(|row| {
        row.try_get::<Option<NaiveDate>, _>("first_day")
            .unwrap_or_default()
            .zip(
                row.try_get::<Option<NaiveDate>, _>("last_day")
                    .unwrap_or_default(),
            )
    }))
}

pub(crate) const ORDER_PLANNED_PERIOD_SQL: &str = r#"LATERAL (
    SELECT CASE WHEN visits.first_day IS NOT NULL THEN visits.first_day
                WHEN o.date_from IS NOT NULL AND o.date_to IS NOT NULL THEN o.date_from END
               AS first_day,
           CASE WHEN visits.first_day IS NOT NULL THEN visits.last_day
                WHEN o.date_from IS NOT NULL AND o.date_to IS NOT NULL THEN o.date_to END
               AS last_day
    FROM (
        SELECT min(appointment.date) AS first_day, max(appointment.date) AS last_day
        FROM appointments appointment
        WHERE appointment.order_id = o.id AND appointment.status <> 'cancelled'
    ) visits
) planned"#;

pub(super) async fn load_set_off_advance_rests(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<SetOffAdvanceRest>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT advance.invoice_number, transfer.amount_gross
           FROM invoice_credit_transfers transfer
           JOIN invoices advance ON advance.id = transfer.source_invoice_id
           WHERE transfer.final_release_invoice_id = $1
             AND transfer.target_invoice_id = $1
           ORDER BY transfer.created_at, transfer.id"#,
    )
    .bind(invoice_id)
    .fetch_all(conn)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SetOffAdvanceRest {
                invoice_number: row
                    .try_get::<Option<String>, _>("invoice_number")?
                    .unwrap_or_default(),
                amount: row.try_get("amount_gross")?,
            })
        })
        .collect()
}

fn concierge_service_days(line_items: &Value) -> Vec<NaiveDate> {
    let mut days: Vec<NaiveDate> = line_items
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item.get("source").and_then(Value::as_str) == Some("concierge_service"))
        .filter_map(|item| item.get("source_service_date").and_then(Value::as_str))
        .filter_map(|raw| DateTime::parse_from_rfc3339(raw.trim()).ok())
        .map(|instant| gmed_doc_engine::app_time::date_of(instant.with_timezone(&Utc)))
        .collect();
    days.extend(
        line_items
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| {
                item.get("source").and_then(Value::as_str)
                    == Some(super::counterparty::COUNTERPARTY_LINE_SOURCE)
            })
            .filter_map(|item| item.get("service_date").and_then(Value::as_str))
            .filter_map(|raw| NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok()),
    );
    days
}

fn supplier_invoice_days(line_items: &Value) -> Vec<NaiveDate> {
    line_items
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("source_invoice_date").and_then(Value::as_str))
        .filter_map(|raw| NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok())
        .collect()
}

fn day_span(days: &[NaiveDate]) -> Option<(NaiveDate, NaiveDate)> {
    days.iter().min().copied().zip(days.iter().max().copied())
}

pub(crate) const ORDER_SERVICE_DAY_SQL: &str = r#"COALESCE(
    (SELECT appointment.date FROM appointments appointment
      WHERE appointment.id = service.source_medical_appointment_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM interpreter_reports report
       JOIN appointments appointment ON appointment.id = report.appointment_id
      WHERE report.id = service.source_interpreter_report_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM order_service_groups service_group
       JOIN appointments appointment ON appointment.id = service_group.appointment_id
      WHERE service_group.id = service.source_service_group_id
        AND appointment.status <> 'cancelled'),
    service.service_date,
    (service.delivered_at AT TIME ZONE 'Europe/Berlin')::date
)"#;

pub(super) const ORDER_SERVICE_APPOINTMENT_DAY_SQL: &str = r#"COALESCE(
    (SELECT appointment.date FROM appointments appointment
      WHERE appointment.id = service.source_medical_appointment_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM interpreter_reports report
       JOIN appointments appointment ON appointment.id = report.appointment_id
      WHERE report.id = service.source_interpreter_report_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM order_service_groups service_group
       JOIN appointments appointment ON appointment.id = service_group.appointment_id
      WHERE service_group.id = service.source_service_group_id
        AND appointment.status <> 'cancelled')
)"#;

pub(super) const SERVICE_NOT_RENDERED_SQL: &str = r#"(
    (( service.status = 'planned'
       OR (service.status = 'invoiced'
           AND service.delivered_at IS NULL
           AND service.approved_at IS NULL
           AND service.source_interpreter_report_id IS NULL))
     AND NOT EXISTS (
         SELECT 1 FROM order_leistungen sibling
         WHERE sibling.order_id = service.order_id
           AND sibling.id <> service.id
           AND service.agency_service_id IS NOT NULL
           AND sibling.agency_service_id = service.agency_service_id
           AND sibling.status IN ('delivered', 'approved', 'invoiced')
           AND (sibling.delivered_at IS NOT NULL OR sibling.approved_at IS NOT NULL
                OR sibling.source_interpreter_report_id IS NOT NULL
                OR sibling.source_medical_appointment_id IS NOT NULL)
     ))
)"#;

async fn services_not_rendered(
    conn: &mut PgConnection,
    line_items: &Value,
) -> Result<ServicesNotRendered, sqlx::Error> {
    let source_line_ids = super::extract_source_line_ids(line_items);
    if source_line_ids.is_empty() {
        return Ok(ServicesNotRendered::None);
    }
    let sql = format!(
        r#"SELECT COUNT(*) FILTER (WHERE {SERVICE_NOT_RENDERED_SQL}) AS not_rendered,
                  COUNT(*) FILTER (
                      WHERE service.status <> 'cancelled'
                        AND NOT {SERVICE_NOT_RENDERED_SQL}
                  ) AS rendered
           FROM order_leistungen service
           WHERE service.id = ANY($1)"#
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(&source_line_ids)
        .fetch_one(&mut *conn)
        .await?;
    let not_rendered = row.try_get::<i64, _>("not_rendered")?;
    let rendered = row.try_get::<i64, _>("rendered")?;
    Ok(if not_rendered == 0 {
        ServicesNotRendered::None
    } else if rendered == 0 {
        ServicesNotRendered::All
    } else {
        ServicesNotRendered::Some
    })
}

async fn load_rendered_service_period(
    conn: &mut PgConnection,
    line_items: &Value,
) -> Result<Option<(NaiveDate, NaiveDate)>, sqlx::Error> {
    let source_line_ids = super::extract_source_line_ids(line_items);
    if source_line_ids.is_empty() {
        return Ok(None);
    }
    let sql = format!(
        r#"SELECT min(service_day) AS first_day, max(service_day) AS last_day
           FROM (
               SELECT {ORDER_SERVICE_DAY_SQL} AS service_day
               FROM order_leistungen service
               WHERE service.id = ANY($1)
                 AND service.status <> 'cancelled'
                 AND NOT {SERVICE_NOT_RENDERED_SQL}
               UNION ALL
               -- The last day of a basket item rendered over a period.
               SELECT service.service_date_to
               FROM order_leistungen service
               WHERE service.id = ANY($1)
                 AND service.status <> 'cancelled'
                 AND service.service_date_to IS NOT NULL
                 AND NOT {SERVICE_NOT_RENDERED_SQL}
               UNION ALL
               -- A planned block rendered by its delivered units: their days.
               SELECT {ORDER_SERVICE_DAY_SQL}
               FROM order_leistungen block
               JOIN order_leistungen service
                 ON service.order_id = block.order_id
                AND service.id <> block.id
                AND block.agency_service_id IS NOT NULL
                AND service.agency_service_id = block.agency_service_id
                AND service.status IN ('delivered', 'approved', 'invoiced')
               WHERE block.id = ANY($1)
                 AND block.status IN ('planned', 'invoiced')
                 AND block.delivered_at IS NULL
                 AND block.approved_at IS NULL
           ) days"#
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(&source_line_ids)
        .fetch_one(&mut *conn)
        .await?;
    Ok(row
        .try_get::<Option<NaiveDate>, _>("first_day")
        .unwrap_or_default()
        .zip(
            row.try_get::<Option<NaiveDate>, _>("last_day")
                .unwrap_or_default(),
        ))
}

pub(super) async fn load_invoice_service_timing(
    conn: &mut PgConnection,
    invoice_type: &str,
    order_id: Option<Uuid>,
    line_items: &Value,
) -> Result<(Option<(NaiveDate, NaiveDate)>, ServicesNotRendered), sqlx::Error> {
    let not_rendered = if invoice_type == "interim" {
        services_not_rendered(conn, line_items).await?
    } else {
        ServicesNotRendered::None
    };
    let period = match not_rendered {
        ServicesNotRendered::None => {
            match load_invoice_service_period(conn, order_id, line_items).await? {
                Some(period) => Some(period),
                None if invoice_type == "interim" => {
                    load_rendered_service_period(conn, line_items).await?
                }
                None => None,
            }
        }
        ServicesNotRendered::Some => load_rendered_service_period(conn, line_items).await?,
        ServicesNotRendered::All => None,
    };
    Ok((period, not_rendered))
}

pub(super) async fn load_deducted_advances(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<DeductedAdvance>, sqlx::Error> {
    let allocations = super::advance_rows::allocation_rows(conn, invoice_id, false).await?;
    let mut per_advance = std::collections::BTreeMap::<Uuid, Vec<VatBreakdownRow>>::new();
    for allocation in &allocations {
        super::advance_rows::add_rows(
            per_advance
                .entry(allocation.advance_invoice_id)
                .or_default(),
            &allocation.rows,
        );
    }
    let advance_ids = per_advance.keys().copied().collect::<Vec<_>>();
    let rows = sqlx::query(
        r#"SELECT advance.id, advance.invoice_number, advance.issued_at
           FROM invoices advance
           WHERE advance.id = ANY($1)
           ORDER BY advance.issued_at, advance.id"#,
    )
    .bind(&advance_ids)
    .fetch_all(&mut *conn)
    .await?;
    let mut advances = Vec::with_capacity(rows.len());
    for row in rows {
        let advance_id = row.try_get::<Uuid, _>("id")?;
        let mut deducted = finish_vat_rows(per_advance.remove(&advance_id).unwrap_or_default());
        deducted.retain(|item| !item.gross.is_zero() || !item.vat.is_zero());
        advances.push(DeductedAdvance {
            invoice_number: row
                .try_get::<Option<String>, _>("invoice_number")?
                .unwrap_or_default(),
            issue_date: super::invoice_document_date(row.try_get::<DateTime<Utc>, _>("issued_at")?),
            rows: deducted,
        });
    }
    Ok(advances)
}

#[cfg(test)]
mod tests {
    use super::super::{InvoicePdfLineItem, credit_notes};
    use super::*;
    use rust_decimal::Decimal;
    use serde_json::json;

    #[test]
    fn recipient_reads_the_resolved_json_and_names_missing_address_parts() {
        let recipient = InvoiceRecipient::from_json(
            &json!({
                "kind": "relation",
                "is_payer": true,
                "name": "Max Muster",
                "street": "Nebenweg 2",
                "zip": "80331",
                "city": "München",
                "country": "Deutschland",
                "email": "max@example.test",
            }),
            true,
        );
        assert!(recipient.is_payer && recipient.frozen);
        assert_eq!(recipient.country_code.as_deref(), Some("DE"));
        assert_eq!(
            recipient.address_lines(),
            vec!["Nebenweg 2", "80331 München", "Deutschland"]
        );
        assert!(recipient.has_complete_address());

        let contact = InvoiceRecipient::from_json(
            &json!({ "kind": "contact", "is_payer": true, "name": "Ivan Payer", "street": " " }),
            false,
        );
        assert_eq!(
            missing_address_parts(&contact),
            vec!["street", "zip", "city", "country"]
        );
        assert!(!contact.has_postal_address());
        assert_eq!(
            InvoiceRecipient::from_json(&Value::Null, false).kind,
            "patient"
        );
    }

    fn line(rate: &str, passthrough: bool, net: &str, vat: &str) -> InvoicePdfLineItem {
        let net = Decimal::from_str_exact(net).unwrap();
        let vat = Decimal::from_str_exact(vat).unwrap();
        InvoicePdfLineItem {
            description: "Line".to_string(),
            comment: None,
            service_day: None,
            quantity: "1".to_string(),
            unit: None,
            unit_price: net.to_string(),
            vat_rate: rate.to_string(),
            vat_rate_value: Decimal::from_str_exact(rate).unwrap(),
            is_cost_passthrough: passthrough,
            line_gross: (net + vat).to_string(),
            line_net: net,
            line_vat: vat,
            line_gross_value: net + vat,
            discount: None,
            exemption_reason: None,
        }
    }

    #[test]
    fn each_zero_rate_line_prints_its_profile_reason_once() {
        let mut exempt = line("0", false, "30", "0");
        exempt.exemption_reason = Some("Steuerfreie Leistung".to_string());
        let lines = vec![
            line("0", false, "50", "0"),
            exempt.clone(),
            exempt,
            line("0", true, "200", "0"),
        ];
        assert_eq!(
            zero_rate_exemption_note(&lines).as_deref(),
            Some("Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG; Steuerfreie Leistung")
        );
    }

    #[test]
    fn breakdown_sums_lines_per_rate_and_orders_taxed_rates_first() {
        let lines = vec![
            line("0", true, "200", "0"),
            line("7", false, "10", "0.70"),
            line("19", false, "100", "19"),
            line("0", false, "50", "0"),
            line("19", false, "20.5", "3.90"),
        ];
        let rows = vat_breakdown(&lines);
        let summary = rows
            .iter()
            .map(|row| {
                format!(
                    "{:?} {}% {} {} {}",
                    row.kind,
                    row.rate,
                    gmed_shared::money::cents_string(row.net),
                    gmed_shared::money::cents_string(row.vat),
                    gmed_shared::money::cents_string(row.gross)
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            vec![
                "Taxed 19% 120.50 22.90 143.40",
                "Taxed 7% 10.00 0.70 10.70",
                "ZeroRated 0% 50.00 0.00 50.00",
                "Passthrough 0% 200.00 0.00 200.00",
            ]
        );
        assert_eq!(
            zero_rate_exemption_note(&lines).as_deref(),
            Some("Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG")
        );
        assert_eq!(zero_rate_exemption_note(&lines[..1]), None);
    }

    fn summary(rows: &[VatBreakdownRow]) -> Vec<String> {
        rows.iter()
            .map(|row| {
                format!(
                    "{:?} {}% {} {} {}",
                    row.kind,
                    row.rate,
                    gmed_shared::money::cents_string(row.net),
                    gmed_shared::money::cents_string(row.vat),
                    gmed_shared::money::cents_string(row.gross)
                )
            })
            .collect()
    }

    fn walkthrough_advance_lines() -> Value {
        json!([
            {
                "description": "Anzahlung – Anteil 0 % USt.", "quantity": "1",
                "unit_price": "336.63", "vat_rate": "0", "is_cost_passthrough": false,
                "line_net": "336.63", "line_vat": "0", "line_gross": "336.63"
            },
            {
                "description": "Anzahlung – Anteil 19 % USt.", "quantity": "1",
                "unit_price": "314.98", "vat_rate": "19", "is_cost_passthrough": false,
                "line_net": "314.98", "line_vat": "59.85", "line_gross": "374.83"
            },
            {
                "description": "Anzahlung – Anteil Auslagen", "quantity": "1",
                "unit_price": "288.54", "vat_rate": "0", "is_cost_passthrough": true,
                "line_net": "288.54", "line_vat": "0", "line_gross": "288.54"
            }
        ])
    }

    #[test]
    fn a_fully_credited_advance_keeps_the_vat_split_it_was_invoiced_with() {
        let advance = advance_vat_rows(&walkthrough_advance_lines(), &[]);
        let expected = vec![
            "Taxed 19% 314.98 59.85 374.83",
            "ZeroRated 0% 336.63 0.00 336.63",
            "Passthrough 0% 288.54 0.00 288.54",
        ];
        assert_eq!(summary(&advance), expected);
        assert_eq!(
            summary(&deducted_advance_rows(&advance, Decimal::new(1000, 0))),
            expected
        );
        assert!(deducted_advance_rows(&advance, Decimal::ZERO).is_empty());
    }

    #[test]
    fn a_partly_credited_advance_takes_the_same_share_of_every_row() {
        let advance = advance_vat_rows(&walkthrough_advance_lines(), &[]);
        let rows = deducted_advance_rows(&advance, Decimal::new(400, 0));
        assert_eq!(
            summary(&rows),
            vec![
                "Taxed 19% 125.99 23.94 149.93",
                "ZeroRated 0% 134.65 0.00 134.65",
                "Passthrough 0% 115.42 0.00 115.42",
            ]
        );
        let rows = deducted_advance_rows(&advance, Decimal::new(150, 2));
        assert_eq!(
            summary(&rows),
            vec![
                "Taxed 19% 0.48 0.09 0.57",
                "ZeroRated 0% 0.50 0.00 0.50",
                "Passthrough 0% 0.43 0.00 0.43",
            ]
        );
    }

    #[test]
    fn credit_notes_on_the_advance_leave_their_rate_out_of_the_deduction() {
        let credit = credit_notes::ExistingCredit {
            vat: Decimal::new(1597, 2),
            gross: Decimal::new(100, 0),
            lines: Some(vec![credit_notes::CreditNoteLine {
                invoice_line_index: 1,
                description: "Anzahlung – Anteil 19 % USt.".to_string(),
                quantity: None,
                unit_price: None,
                vat_rate: Decimal::new(19, 0),
                is_cost_passthrough: false,
                discount_percent: Decimal::ZERO,
                net: Decimal::new(8403, 2),
                vat: Decimal::new(1597, 2),
                gross: Decimal::new(100, 0),
            }]),
        };
        let advance = advance_vat_rows(&walkthrough_advance_lines(), &[credit]);
        assert_eq!(
            summary(&advance),
            vec![
                "Taxed 19% 230.95 43.88 274.83",
                "ZeroRated 0% 336.63 0.00 336.63",
                "Passthrough 0% 288.54 0.00 288.54",
            ]
        );
        let whole_line = credit_notes::ExistingCredit {
            vat: Decimal::ZERO,
            gross: Decimal::new(28854, 2),
            lines: Some(vec![credit_notes::CreditNoteLine {
                invoice_line_index: 2,
                description: String::new(),
                quantity: None,
                unit_price: None,
                vat_rate: Decimal::ZERO,
                is_cost_passthrough: true,
                discount_percent: Decimal::ZERO,
                net: Decimal::new(28854, 2),
                vat: Decimal::ZERO,
                gross: Decimal::new(28854, 2),
            }]),
        };
        let advance = advance_vat_rows(&walkthrough_advance_lines(), &[whole_line]);
        assert_eq!(advance.len(), 2);
        assert!(
            advance
                .iter()
                .all(|row| row.kind != VatGroupKind::Passthrough)
        );
    }

    #[test]
    fn an_advance_without_lines_is_one_group_at_its_implied_rate() {
        let rows = advance_vat_rows(
            &json!([{ "line_net": "100.00", "line_vat": "19.00", "line_gross": "119.00" }]),
            &[],
        );
        assert_eq!(summary(&rows), vec!["Taxed 19% 100.00 19.00 119.00"]);
    }

    #[test]
    fn concierge_and_receipt_lines_carry_their_own_service_days() {
        let lines = json!([
            {
                "source": "concierge_service",
                "source_service_date": "2026-11-11T23:30:00+00:00",
            },
            { "source": "concierge_service", "source_service_date": null },
            { "source": "external_invoice", "source_invoice_date": "2026-11-10" },
            { "source": "manual" },
        ]);
        let day = |d| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        assert_eq!(concierge_service_days(&lines), vec![day(12)]);
        assert_eq!(supplier_invoice_days(&lines), vec![day(10)]);
        assert_eq!(day_span(&[day(12), day(10)]), Some((day(10), day(12))));
        assert_eq!(day_span(&[]), None);
    }

    #[test]
    fn invoice_recipient_places_optional_address_supplement_before_street() {
        let with_supplement = InvoiceRecipient::from_json(
            &json!({
                "name": "Tim Muster",
                "address_supplement": "Institut auf dem Rosenberg",
                "street": "Höhenweg 60",
                "zip": "9000",
                "city": "St. Gallen",
                "country": "CH",
                "is_payer": false,
                "kind": "patient"
            }),
            false,
        );
        assert_eq!(
            with_supplement.address_lines(),
            vec![
                "Institut auf dem Rosenberg".to_string(),
                "Höhenweg 60".to_string(),
                "9000 St. Gallen".to_string(),
                "Schweiz".to_string(),
            ]
        );
        assert!(missing_address_parts(&with_supplement).is_empty());

        let without_supplement = InvoiceRecipient::from_json(
            &json!({
                "name": "Tim Muster",
                "street": "Höhenweg 60",
                "zip": "9000",
                "city": "St. Gallen",
                "country": "CH",
                "is_payer": false,
                "kind": "patient"
            }),
            false,
        );
        assert_eq!(
            without_supplement.address_lines(),
            vec![
                "Höhenweg 60".to_string(),
                "9000 St. Gallen".to_string(),
                "Schweiz".to_string(),
            ]
        );
        assert!(missing_address_parts(&without_supplement).is_empty());
    }
}
