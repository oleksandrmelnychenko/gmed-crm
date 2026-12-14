use super::*;

fn money_tolerance() -> Decimal {
    Decimal::new(1, 2)
}

pub(super) fn is_zero_money(value: Decimal) -> bool {
    value.abs() < money_tolerance()
}

#[derive(Clone)]
pub(crate) struct SettlementLine {
    pub(super) source: &'static str,
    pub(super) order_leistung_id: Option<Uuid>,
    pub(super) external_invoice_id: Option<Uuid>,
    pub(super) description: String,
    pub(super) unit_label: Option<String>,
    pub(super) quantity: Decimal,
    pub(super) unit_price: Decimal,
    pub(super) vat_rate: Decimal,
    pub(super) discount_percent: Decimal,
    pub(super) net: Decimal,
    pub(super) vat: Decimal,
    pub(super) gross: Decimal,
    pub(super) status: String,
    pub(super) due_in_full: bool,
    pub(super) is_cost_passthrough: bool,
    pub(super) uninvoiced_quantity: Decimal,
    pub(super) remaining_receivable_gross: Decimal,
    pub(super) billable_now: bool,
    pub(super) source_document_id: Option<Uuid>,
    pub(super) source_invoice_date: Option<NaiveDate>,
}

impl SettlementLine {
    pub(super) fn to_json(&self) -> Value {
        json!({
            "source": self.source,
            "order_leistung_id": self.order_leistung_id,
            "external_invoice_id": self.external_invoice_id,
            "description": self.description,
            "quantity": decimal_to_string(self.quantity),
            "unit_price": decimal_to_string(self.unit_price),
            "vat_rate": decimal_to_string(self.vat_rate),
            "discount_percent": decimal_to_string(self.discount_percent),
            "net": decimal_to_string(self.net),
            "vat": decimal_to_string(self.vat),
            "gross": decimal_to_string(self.gross),
            "status": self.status,
            "due_in_full": self.due_in_full,
            "is_cost_passthrough": self.is_cost_passthrough,
        })
    }
}

pub(crate) struct OrderSettlement {
    pub order_id: Uuid,
    pub order_number: String,
    pub order_status: String,
    pub patient_id: Option<Uuid>,
    pub currency: String,
    pub accrued_net: Decimal,
    pub accrued_gross: Decimal,
    pub invoiced_gross: Decimal,
    pub advance_invoiced_gross: Decimal,
    pub paid_gross: Decimal,
    pub draft_gross: Decimal,
    pub draft_external_gross: Decimal,
    pub unmatched_invoiced_gross: Decimal,
    pub(super) lines: Vec<SettlementLine>,
    pub(super) cancelled_lines: Vec<SettlementLine>,
    pub(super) undelivered_lines: Vec<SettlementLine>,
    pub(super) pending_overage_gross: Decimal,
    pub(super) warnings: Vec<&'static str>,
}

impl OrderSettlement {
    pub fn balance_gross(&self) -> Decimal {
        (self.invoiced_gross - self.to_credit_gross() + self.uninvoiced_gross() - self.paid_gross)
            .round_cents()
    }

    pub fn to_credit_gross(&self) -> Decimal {
        self.undelivered_lines
            .iter()
            .map(|line| line.gross)
            .sum::<Decimal>()
            .round_cents()
    }

    pub fn service_uninvoiced_gross(&self) -> Decimal {
        self.lines
            .iter()
            .filter(|line| {
                matches!(line.source, "order_service" | "package_overage")
                    && line.uninvoiced_quantity > Decimal::ZERO
            })
            .map(|line| {
                compute_invoice_line_parts(
                    line.uninvoiced_quantity,
                    line.unit_price,
                    line.vat_rate,
                    line.discount_percent,
                )
                .2
            })
            .sum::<Decimal>()
            .round_cents()
    }

    pub fn third_party_uninvoiced_gross(&self) -> Decimal {
        self.lines
            .iter()
            .filter(|line| line.source == "third_party_cost")
            .map(|line| line.remaining_receivable_gross)
            .sum::<Decimal>()
            .round_cents()
    }

    pub fn billable_gross(&self) -> Decimal {
        (self.service_uninvoiced_gross()
            + self
                .lines
                .iter()
                .filter(|line| line.source == "third_party_cost" && line.billable_now)
                .map(|line| line.remaining_receivable_gross)
                .sum::<Decimal>())
        .round_cents()
    }

    pub fn uninvoiced_gross(&self) -> Decimal {
        (self.service_uninvoiced_gross() + self.third_party_uninvoiced_gross() + self.draft_gross)
            .round_cents()
    }

    pub fn statement_uninvoiced_gross(&self) -> Decimal {
        (self.service_uninvoiced_gross() + self.draft_gross - self.draft_external_gross)
            .round_cents()
    }

    pub(super) fn is_balanced(&self) -> bool {
        is_zero_money(self.balance_gross())
            && is_zero_money(self.uninvoiced_gross())
            && is_zero_money(self.to_credit_gross())
    }

    pub(super) fn lines_json(&self) -> Value {
        Value::Array(self.lines.iter().map(SettlementLine::to_json).collect())
    }

    pub(super) fn amounts_json(&self) -> Value {
        json!({
            "accrued_net": decimal_to_string(self.accrued_net),
            "accrued_gross": decimal_to_string(self.accrued_gross),
            "invoiced_gross": decimal_to_string(self.invoiced_gross),
            "advance_invoiced_gross": decimal_to_string(self.advance_invoiced_gross),
            "paid_gross": decimal_to_string(self.paid_gross),
            "balance_gross": decimal_to_string(self.balance_gross()),
            "uninvoiced_gross": decimal_to_string(self.uninvoiced_gross()),
            "draft_gross": decimal_to_string(self.draft_gross),
            "billable_gross": decimal_to_string(self.billable_gross()),
            "unmatched_invoiced_gross": decimal_to_string(self.unmatched_invoiced_gross),
            "to_credit_gross": decimal_to_string(self.to_credit_gross()),
            "undelivered_lines": self.undelivered_lines.iter().map(SettlementLine::to_json).collect::<Vec<_>>(),
        })
    }

    pub(crate) fn preview_json(&self) -> Value {
        json!({
            "id": self.order_id,
            "order_number": self.order_number,
            "status": self.order_status,
            "currency": self.currency,
            "accrued_net": decimal_to_string(self.accrued_net),
            "accrued_gross": decimal_to_string(self.accrued_gross),
            "invoiced_gross": decimal_to_string(self.invoiced_gross),
            "advance_invoiced_gross": decimal_to_string(self.advance_invoiced_gross),
            "paid_gross": decimal_to_string(self.paid_gross),
            "balance_gross": decimal_to_string(self.balance_gross()),
            "uninvoiced_gross": decimal_to_string(self.uninvoiced_gross()),
            "draft_gross": decimal_to_string(self.draft_gross),
            "billable_gross": decimal_to_string(self.billable_gross()),
            "unmatched_invoiced_gross": decimal_to_string(self.unmatched_invoiced_gross),
            "to_credit_gross": decimal_to_string(self.to_credit_gross()),
            "undelivered_lines": self.undelivered_lines.iter().map(SettlementLine::to_json).collect::<Vec<_>>(),
            "lines": self.lines_json(),
            "cancelled_lines": self.cancelled_lines.iter().map(SettlementLine::to_json).collect::<Vec<_>>(),
            "pending_overage_gross": decimal_to_string(self.pending_overage_gross),
            "warnings": self.warnings,
        })
    }
}

pub(crate) async fn compute_order_settlement(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<Option<OrderSettlement>, sqlx::Error> {
    let Some(order) = sqlx::query(
        r#"SELECT o.id, o.order_number, o.status,
                  COALESCE(o.patient_id, source_lead.converted_patient_id) AS patient_id,
                  UPPER(o.currency) AS currency
           FROM orders o
           LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let currency = order
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());

    let service_rows = sqlx::query(
        r#"SELECT service.id,
                  COALESCE(NULLIF(BTRIM(service.agency_service_name_snapshot), ''), service.description)
                      AS description,
                  service.description AS raw_description,
                  service.agency_service_unit_label_snapshot AS unit_label,
                  service.status, service.quantity,
                  service.delivered_at IS NOT NULL AS delivered,
                  (service.approved_at IS NOT NULL OR service.approved_by IS NOT NULL)
                      AS approved_stage,
                  service.unit_price_snapshot AS unit_price,
                  service.vat_rate_snapshot AS vat_rate,
                  service.discount_percent,
                  service.is_cost_passthrough,
                  UPPER(service.currency) AS currency,
                  COALESCE(catalog.due_in_full_on_termination, false) AS due_in_full
           FROM order_leistungen service
           LEFT JOIN agency_service_catalog catalog ON catalog.id = service.agency_service_id
           WHERE service.order_id = $1
             -- «Erfasst, nicht berechnen» (order basket, 2026-12-01): work the
             -- patient is never billed for accrues nothing and reaches no
             -- settlement invoice.
             AND (service.patient_billable OR service.status = 'cancelled')
           ORDER BY service.created_at, service.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?;

    let invoiced_lines = sqlx::query_scalar::<_, Value>(
        r#"SELECT item.value
           FROM invoices invoice
           CROSS JOIN LATERAL jsonb_array_elements(
               CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                    THEN invoice.line_items ELSE '[]'::jsonb END
           ) WITH ORDINALITY AS item(value, position)
           WHERE invoice.order_id = $1
             AND invoice.invoice_type <> 'advance'
             AND invoice.status <> 'cancelled'
             AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
             AND (
                 COALESCE(item.value ->> 'quote_line_index', '') !~ '^[0-9]+$'
                 OR NOT invoice_quote_line_credited(
                     invoice.id,
                     (item.value ->> 'quote_line_index')::INTEGER
                 )
             )
             AND (
                 COALESCE(NULLIF(item.value ->> 'line_gross', '')::NUMERIC, 0) <= 0
                 OR COALESCE(NULLIF(item.value ->> 'line_gross', '')::NUMERIC, 0) > COALESCE((
                     SELECT SUM(
                         CASE WHEN credit.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                         * COALESCE(NULLIF(credit_line.value ->> 'line_gross', '')::NUMERIC, 0)
                     )
                     FROM invoice_credit_note_transactions credit
                     CROSS JOIN LATERAL jsonb_array_elements(
                         CASE WHEN jsonb_typeof(credit.line_items) = 'array'
                              THEN credit.line_items ELSE '[]'::jsonb END
                     ) AS credit_line(value)
                     WHERE credit.invoice_id = invoice.id
                       AND NULLIF(credit_line.value ->> 'invoice_line_index', '')::INTEGER
                           = (item.position - 1)::INTEGER
                 ), 0)
             )
           ORDER BY invoice.issued_at, invoice.created_at, invoice.id, item.position"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?
    .iter()
    .map(InvoicedLine::from_json)
    .collect::<Vec<_>>();
    let service_keys = service_rows
        .iter()
        .map(|row| {
            let is_cost_passthrough = row
                .try_get::<bool, _>("is_cost_passthrough")
                .unwrap_or(false);
            ServiceKey {
                id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
                names: ["description", "raw_description"]
                    .iter()
                    .filter_map(|column| row.try_get::<Option<String>, _>(*column).ok().flatten())
                    .map(|name| normalize_name(&name))
                    .collect(),
                quantity: row
                    .try_get::<Decimal, _>("quantity")
                    .unwrap_or(Decimal::ZERO),
                unit_price: row
                    .try_get::<Decimal, _>("unit_price")
                    .unwrap_or(Decimal::ZERO),
                vat_rate: if is_cost_passthrough {
                    Decimal::ZERO
                } else {
                    row.try_get::<Decimal, _>("vat_rate")
                        .unwrap_or(Decimal::ZERO)
                },
            }
        })
        .collect::<Vec<_>>();
    let invoiced_quantities = attribute_invoiced_lines(&service_keys, &invoiced_lines);

    let open_billed_by_service = sqlx::query(
        r#"WITH billed AS (
               SELECT invoice.id AS invoice_id,
                      (item.position - 1)::INTEGER AS line_index,
                      item.value ->> 'source_order_leistung_id' AS service_id,
                      COALESCE(NULLIF(item.value ->> 'line_gross', '')::NUMERIC, 0) AS gross
               FROM invoices invoice
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                        THEN invoice.line_items ELSE '[]'::jsonb END
               ) WITH ORDINALITY AS item(value, position)
               WHERE invoice.order_id = $1
                 AND invoice.released_at IS NOT NULL
                 AND invoice.status <> 'cancelled'
                 AND invoice.invoice_type <> 'advance'
                 AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
                 AND COALESCE(item.value ->> 'source_order_leistung_id', '') <> ''
           ), credited AS (
               SELECT credit.invoice_id,
                      NULLIF(line.value ->> 'invoice_line_index', '')::INTEGER AS line_index,
                      SUM(
                          CASE WHEN credit.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                          * COALESCE(NULLIF(line.value ->> 'line_gross', '')::NUMERIC, 0)
                      ) AS gross
               FROM invoice_credit_note_transactions credit
               JOIN invoices invoice ON invoice.id = credit.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(credit.line_items) = 'array'
                        THEN credit.line_items ELSE '[]'::jsonb END
               ) AS line(value)
               WHERE invoice.order_id = $1
               GROUP BY credit.invoice_id, 2
           )
           SELECT billed.service_id,
                  SUM(GREATEST(billed.gross - COALESCE(credited.gross, 0), 0)) AS open_gross
           FROM billed
           LEFT JOIN credited
             ON credited.invoice_id = billed.invoice_id
            AND credited.line_index = billed.line_index
           GROUP BY billed.service_id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter_map(|row| {
        let service_id = row
            .try_get::<Option<String>, _>("service_id")
            .ok()
            .flatten()
            .and_then(|value| Uuid::parse_str(&value).ok())?;
        Some((
            service_id,
            row.try_get::<Decimal, _>("open_gross")
                .unwrap_or(Decimal::ZERO),
        ))
    })
    .collect::<BTreeMap<_, _>>();

    let mut lines = Vec::new();
    let mut cancelled_lines = Vec::new();
    let mut undelivered_lines = Vec::new();
    let mut warnings = Vec::new();
    let mut accrued_net = Decimal::ZERO;
    let mut accrued_gross = Decimal::ZERO;

    for row in service_rows {
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let due_in_full = row.try_get::<bool, _>("due_in_full").unwrap_or(false);
        let reached_delivery = row.try_get::<bool, _>("delivered").unwrap_or(false)
            || row.try_get::<bool, _>("approved_stage").unwrap_or(false);
        let accrued = matches!(status.as_str(), "delivered" | "approved")
            || (status == "invoiced" && (reached_delivery || due_in_full))
            || (status == "planned" && due_in_full);
        let undelivered = status == "invoiced" && !accrued;
        let cancelled = status == "cancelled" || (status == "planned" && !due_in_full);
        if !accrued && !cancelled && !undelivered {
            continue;
        }
        let quantity = row
            .try_get::<Decimal, _>("quantity")
            .unwrap_or(Decimal::ZERO);
        let unit_price = row
            .try_get::<Decimal, _>("unit_price")
            .unwrap_or(Decimal::ZERO);
        let is_cost_passthrough = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false);
        let vat_rate = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            row.try_get::<Decimal, _>("vat_rate")
                .unwrap_or(Decimal::ZERO)
        };
        if quantity <= Decimal::ZERO
            || unit_price < Decimal::ZERO
            || vat_rate < Decimal::ZERO
            || vat_rate > Decimal::new(100, 0)
        {
            warnings.push("order_service_amount_invalid");
            continue;
        }
        if row.try_get::<String, _>("currency").unwrap_or_default() != currency {
            warnings.push("order_service_currency_mismatch");
            continue;
        }
        let discount_percent = if is_cost_passthrough {
            Decimal::ZERO
        } else {
            row.try_get::<Decimal, _>("discount_percent")
                .unwrap_or(Decimal::ZERO)
        };
        let (net, vat, gross) =
            compute_invoice_line_parts(quantity, unit_price, vat_rate, discount_percent);
        let allocated = row
            .try_get::<Uuid, _>("id")
            .ok()
            .and_then(|id| invoiced_quantities.by_service.get(&id).copied())
            .unwrap_or(Decimal::ZERO);
        let line = SettlementLine {
            source: "order_service",
            order_leistung_id: row.try_get::<Uuid, _>("id").ok(),
            external_invoice_id: None,
            description: row.try_get::<String, _>("description").unwrap_or_default(),
            unit_label: row
                .try_get::<Option<String>, _>("unit_label")
                .unwrap_or_default(),
            quantity,
            unit_price,
            vat_rate,
            discount_percent,
            net,
            vat,
            gross,
            status: status.clone(),
            due_in_full,
            is_cost_passthrough,
            uninvoiced_quantity: if status == "invoiced" && !accrued {
                Decimal::ZERO
            } else {
                (quantity - allocated).max(Decimal::ZERO)
            },
            remaining_receivable_gross: Decimal::ZERO,
            billable_now: false,
            source_document_id: None,
            source_invoice_date: None,
        };
        if accrued {
            accrued_net += net;
            accrued_gross += gross;
            lines.push(line);
        } else if undelivered {
            let open_billed = line
                .order_leistung_id
                .and_then(|id| open_billed_by_service.get(&id).copied())
                .unwrap_or(Decimal::ZERO)
                .round_cents();
            if open_billed > Decimal::ZERO {
                undelivered_lines.push(SettlementLine {
                    gross: open_billed,
                    ..line
                });
            }
        } else {
            cancelled_lines.push(line);
        }
    }

    let external_rows = sqlx::query(
        r#"SELECT external.id, external.status, external.paid_by, external.external_invoice_number,
                  external.invoice_date, external.source_document_id,
                  UPPER(external.currency) AS currency,
                  GREATEST(external.patient_receivable_gross - waiver.waived_gross, 0)
                      AS patient_receivable_gross,
                  COALESCE(NULLIF(BTRIM(provider.name), ''), external.supplier_name, 'Provider')
                      AS provider_name,
                  settlement.remaining_provider_liability_gross,
                  GREATEST(
                      external.patient_receivable_gross - waiver.waived_gross
                      - receivable.allocated_receivable_gross,
                      0
                  ) AS remaining_receivable_gross
           FROM external_invoices external
           LEFT JOIN providers provider ON provider.id = external.provider_id
           LEFT JOIN order_leistungen linked_service ON linked_service.id = external.order_leistung_id
           LEFT JOIN agency_service_catalog linked_catalog
             ON linked_catalog.id = linked_service.agency_service_id
           JOIN external_invoice_provider_settlement_balances settlement
             ON settlement.external_invoice_id = external.id
           JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = external.id
           CROSS JOIN LATERAL (
               SELECT COALESCE(SUM(active_waiver.amount_gross), 0) AS waived_gross
               FROM external_invoice_rebilling_waivers active_waiver
               WHERE active_waiver.external_invoice_id = external.id
                 AND active_waiver.reversed_at IS NULL
           ) waiver
           WHERE external.order_id = $1
             AND external.invoice_scope = 'patient_order'
             AND external.status <> 'cancelled'
             AND external.patient_receivable_gross - waiver.waived_gross > 0
             AND NOT COALESCE(
                 linked_service.status IN ('delivered', 'approved', 'invoiced')
                 OR (linked_service.status = 'planned'
                     AND COALESCE(linked_catalog.due_in_full_on_termination, false)),
                 false
             )
           ORDER BY external.invoice_date NULLS LAST, external.created_at, external.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?;
    for row in external_rows {
        if row.try_get::<String, _>("currency").unwrap_or_default() != currency {
            warnings.push("external_invoice_currency_mismatch");
            continue;
        }
        let gross = row
            .try_get::<Decimal, _>("patient_receivable_gross")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let remaining_receivable = row
            .try_get::<Decimal, _>("remaining_receivable_gross")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let billable_now = status == "paid"
            && row.try_get::<String, _>("paid_by").unwrap_or_default() == "agency"
            && row
                .try_get::<Decimal, _>("remaining_provider_liability_gross")
                .unwrap_or(Decimal::ZERO)
                == Decimal::ZERO
            && remaining_receivable > Decimal::ZERO;
        accrued_net += gross;
        accrued_gross += gross;
        lines.push(SettlementLine {
            source: "third_party_cost",
            order_leistung_id: None,
            external_invoice_id: row.try_get::<Uuid, _>("id").ok(),
            description: format!(
                "{} · {}",
                row.try_get::<String, _>("provider_name")
                    .unwrap_or_else(|_| "Provider".to_string()),
                row.try_get::<String, _>("external_invoice_number")
                    .unwrap_or_default()
            ),
            unit_label: Some("invoice".to_string()),
            quantity: Decimal::ONE,
            unit_price: gross,
            vat_rate: Decimal::ZERO,
            discount_percent: Decimal::ZERO,
            net: gross,
            vat: Decimal::ZERO,
            gross,
            status,
            due_in_full: false,
            is_cost_passthrough: true,
            uninvoiced_quantity: Decimal::ZERO,
            remaining_receivable_gross: remaining_receivable,
            billable_now,
            source_document_id: row
                .try_get::<Option<Uuid>, _>("source_document_id")
                .unwrap_or_default(),
            source_invoice_date: row
                .try_get::<Option<NaiveDate>, _>("invoice_date")
                .unwrap_or_default(),
        });
    }

    let overage_rows = sqlx::query(
        r#"SELECT consumption.overage_quantity,
                  consumption.unit_price_net_snapshot AS unit_price,
                  consumption.vat_rate_snapshot AS vat_rate,
                  consumption.invoice_id IS NULL AS unbilled,
                  package.name AS package_name,
                  COALESCE(NULLIF(item.description, ''), catalog.service_name, package.name,
                           'Mehrverbrauch') AS item_description,
                  COALESCE(NULLIF(item.unit_label, ''), 'unit') AS unit_label
           FROM service_package_consumptions consumption
           JOIN patient_service_packages patient_package
             ON patient_package.id = consumption.patient_service_package_id
           JOIN service_packages package ON package.id = patient_package.package_id
           LEFT JOIN service_package_items item ON item.id = consumption.package_item_id
           LEFT JOIN agency_service_catalog catalog ON catalog.id = item.agency_service_id
           WHERE COALESCE(consumption.order_id, patient_package.order_id) = $1
             AND consumption.overage_quantity > 0
             AND consumption.approval_status = 'approved'
             AND consumption.unit_price_net_snapshot > 0
           ORDER BY consumption.created_at, consumption.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *conn)
    .await?;
    let pending_overage_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(line.net + ROUND(line.net * line.vat_rate / 100, 2)), 0)
           FROM (
               SELECT ROUND(consumption.overage_quantity * consumption.unit_price_net_snapshot, 2) AS net,
                      consumption.vat_rate_snapshot AS vat_rate
               FROM service_package_consumptions consumption
               JOIN patient_service_packages patient_package
                 ON patient_package.id = consumption.patient_service_package_id
               WHERE COALESCE(consumption.order_id, patient_package.order_id) = $1
                 AND consumption.overage_quantity > 0
                 AND consumption.approval_status = 'pending'
           ) line"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;
    for row in overage_rows {
        let quantity = row
            .try_get::<Decimal, _>("overage_quantity")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        let unit_price = row
            .try_get::<Decimal, _>("unit_price")
            .unwrap_or(Decimal::ZERO)
            .round_cents();
        let vat_rate = row
            .try_get::<Decimal, _>("vat_rate")
            .unwrap_or(Decimal::ZERO)
            .round_commercial(2);
        let (net, vat, gross) =
            compute_invoice_line_parts(quantity, unit_price, vat_rate, Decimal::ZERO);
        accrued_net += net;
        accrued_gross += gross;
        lines.push(SettlementLine {
            source: "package_overage",
            order_leistung_id: None,
            external_invoice_id: None,
            description: package_overage_description(
                &row.try_get::<String, _>("package_name").unwrap_or_default(),
                &row.try_get::<String, _>("item_description")
                    .unwrap_or_default(),
            ),
            unit_label: row
                .try_get::<Option<String>, _>("unit_label")
                .unwrap_or_default(),
            quantity,
            unit_price,
            vat_rate,
            discount_percent: Decimal::ZERO,
            net,
            vat,
            gross,
            status: "approved".to_string(),
            due_in_full: false,
            is_cost_passthrough: false,
            uninvoiced_quantity: if row.try_get::<bool, _>("unbilled").unwrap_or(false) {
                quantity
            } else {
                Decimal::ZERO
            },
            remaining_receivable_gross: Decimal::ZERO,
            billable_now: false,
            source_document_id: None,
            source_invoice_date: None,
        });
    }

    let invoiced_gross = sqlx::query_scalar::<_, Decimal>(
        r#"WITH credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0)
                          AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
               GROUP BY transaction.invoice_id
           )
           SELECT COALESCE(SUM(GREATEST(invoice.total_gross - COALESCE(credits.amount_gross, 0), 0)), 0)
           FROM invoices invoice
           LEFT JOIN credits ON credits.invoice_id = invoice.id
           WHERE invoice.order_id = $1
             AND invoice.invoice_type <> 'advance'
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;

    let advance_invoiced_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(GREATEST(total_gross - credited_amount, 0)), 0)
           FROM invoices
           WHERE order_id = $1
             AND invoice_type = 'advance'
             AND status IN ('sent', 'partially_paid', 'paid', 'overdue')"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;

    let paid_gross = sqlx::query_scalar::<_, Decimal>(
        r#"WITH payments AS (
               SELECT COALESCE(SUM(CASE WHEN transaction.transaction_type = 'payment'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0)
                          AS amount
               FROM invoice_payment_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND invoice.status <> 'cancelled'
           ), refunds AS (
               SELECT COALESCE(SUM(CASE WHEN transaction.transaction_type = 'refund'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0)
                          AS amount
               FROM invoice_refund_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND invoice.status <> 'cancelled'
           )
           SELECT payments.amount - refunds.amount FROM payments CROSS JOIN refunds"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;

    let draft_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(GREATEST(total_gross - credited_amount, 0)), 0)
           FROM invoices
           WHERE order_id = $1
             AND invoice_type <> 'advance'
             AND status = 'draft'"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;
    let draft_external_gross = sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
           JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = allocation.external_invoice_id
           WHERE invoice.order_id = $1
             AND invoice.invoice_type <> 'advance'
             AND invoice.status = 'draft'
             AND invoice.updated_at >= allocation.created_at
             AND allocation.reversed_at IS NULL
             AND receivable.patient_receivable_gross + receivable.waived_receivable_gross > 0"#,
    )
    .bind(order_id)
    .fetch_one(&mut *conn)
    .await?;
    if invoiced_quantities.unmatched_gross > Decimal::ZERO {
        warnings.push("unmatched_invoice_lines");
    }

    Ok(Some(OrderSettlement {
        order_id,
        order_number: order
            .try_get::<String, _>("order_number")
            .unwrap_or_default(),
        order_status: order.try_get::<String, _>("status").unwrap_or_default(),
        patient_id: order
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        currency,
        accrued_net: accrued_net.round_cents(),
        accrued_gross: accrued_gross.round_cents(),
        invoiced_gross: invoiced_gross.round_cents(),
        advance_invoiced_gross: advance_invoiced_gross.round_cents(),
        paid_gross: paid_gross.round_cents(),
        draft_gross: draft_gross.round_cents(),
        draft_external_gross: draft_external_gross.round_cents(),
        unmatched_invoiced_gross: invoiced_quantities.unmatched_gross.round_cents(),
        lines,
        cancelled_lines,
        undelivered_lines,
        pending_overage_gross: pending_overage_gross.round_cents(),
        warnings,
    }))
}

pub(crate) async fn preview_open_orders(
    state: &AppState,
    contract_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let mut transaction = state.db.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *transaction)
        .await?;
    let order_ids = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM orders
           WHERE contract_id = $1 AND status IN ('active', 'paused')
             AND intake_state <> 'draft'
             AND phase <> 'followup'
           ORDER BY created_at, order_number"#,
    )
    .bind(contract_id)
    .fetch_all(&mut *transaction)
    .await?;
    let mut previews = Vec::with_capacity(order_ids.len());
    for order_id in order_ids {
        if let Some(settlement) = compute_order_settlement(&mut transaction, order_id).await? {
            let mut preview = settlement.preview_json();
            let appointments = crate::routes::appointments::order_appointments_to_cancel_preview(
                &mut transaction,
                order_id,
            )
            .await?;
            preview["cancelled_appointments"] = json!(
                appointments
                    .into_iter()
                    .map(|(id, date, time_start)| json!({
                        "id": id,
                        "date": date,
                        "time_start": time_start.map(|time| time.format("%H:%M").to_string()),
                    }))
                    .collect::<Vec<_>>()
            );
            previews.push(preview);
        }
    }
    transaction.commit().await?;
    Ok(previews)
}
