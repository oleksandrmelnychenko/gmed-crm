use axum::{
    Json,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::{coded_err, err};
use gmed_domain::access::capabilities::Capability;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::{self, CommercialRounding};

pub(super) use super::basket_create::create_basket_item;
pub(super) use super::basket_mutations::{
    delete_basket_item, split_basket_item, update_basket_item,
};

pub const KIND_SERVICE: &str = "service";
pub const KIND_KOSTENUEBERNAHME: &str = "kostenuebernahme";
pub const OUTLAY_PATIENT_INVOICE: &str = "patient_invoice";
pub const OUTLAY_SUBCONTRACTOR: &str = "subcontractor";
pub const KOSTENUEBERNAHME_PREFIX: &str = "Kostenübernahme: ";
const NOTE_MAX_CHARS: usize = 300;
pub const BASKET_ITEM_INVOICED: &str = "basket_item_invoiced";
pub(super) const AMOUNT_OUT_OF_RANGE: &str = "basket_amount_out_of_range";
const ORDER_SERVICE_WHOLE_QUANTITY: &str = "order_service_whole_quantity";

pub const LINE_BILLED_SQL: &str = r#"(
    EXISTS (
        SELECT 1 FROM invoice_order_line_allocations allocation
        JOIN invoices invoice ON invoice.id = allocation.invoice_id
        WHERE allocation.order_leistung_id = line.id
          AND invoice.status <> 'cancelled'
          AND invoice.invoice_type <> 'advance'
          AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
    ) OR EXISTS (
        SELECT 1 FROM invoices invoice
        WHERE (invoice.order_id = line.order_id OR invoice.patient_id = line.patient_id)
          AND invoice.status <> 'cancelled'
          AND invoice.invoice_type <> 'advance'
          AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
          AND invoice.line_items @> jsonb_build_array(
              jsonb_build_object('source_order_leistung_id', line.id::text))
    )
)"#;

pub const LINE_BILLED_QUANTITY_SQL: &str = r#"COALESCE((
    SELECT SUM(billing.quantity)
    FROM invoice_service_billings billing
    JOIN invoices invoice ON invoice.id = billing.invoice_id
    WHERE billing.order_leistung_id = line.id
      AND billing.order_id = line.order_id
      AND billing.quantity > 0
      AND invoice.status <> 'cancelled'
      AND invoice.invoice_type <> 'advance'
      AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
      AND (billing.quote_line_index IS NULL
           OR NOT invoice_quote_line_credited(invoice.id, billing.quote_line_index))
), 0)"#;

pub fn open_quantity(quantity: Decimal, on_invoice: bool, billed: Decimal) -> Decimal {
    if !on_invoice {
        quantity
    } else if billed > Decimal::ZERO && billed < quantity {
        quantity - billed
    } else {
        Decimal::ZERO
    }
}

pub(super) const OUTLAY_SUPPLIER_INVOICE_SETTLED: &str = "basket_outlay_supplier_invoice_settled";

pub(super) fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

pub const BASKET_QUANTITY_ABOVE_DELIVERED: &str = "basket_quantity_above_delivered";

pub(super) fn require_basket_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::OrdersEconomics)
}

pub(super) fn decimal_input(
    value: Option<&Value>,
    subject: &str,
) -> Result<Option<Decimal>, String> {
    let invalid = || format!("Invalid {subject}");
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => money::parse_non_negative_amount(text)
            .map(Some)
            .ok_or_else(invalid),
        Some(Value::Number(number)) => number
            .to_string()
            .parse::<Decimal>()
            .ok()
            .filter(|amount| !amount.is_sign_negative())
            .map(Some)
            .ok_or_else(invalid),
        Some(_) => Err(invalid()),
    }
}

pub(super) fn quantity_input(
    value: Option<&Value>,
    subject: &str,
) -> Result<Option<Decimal>, String> {
    if let Some(Value::String(text)) = value {
        let text = text.trim();
        if !text.contains(',') && text.matches('.').count() == 1 {
            return text
                .parse::<Decimal>()
                .ok()
                .filter(|quantity| !quantity.is_sign_negative())
                .map(Some)
                .ok_or_else(|| format!("Invalid {subject}"));
        }
    }
    decimal_input(value, subject)
}

pub(super) fn parse_day(raw: Option<&str>, field: &str) -> Result<Option<NaiveDate>, String> {
    match raw.map(str::trim).filter(|raw| !raw.is_empty()) {
        None => Ok(None),
        Some(raw) => NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| format!("Invalid {field} (YYYY-MM-DD)")),
    }
}

pub(super) fn note_input(raw: Option<&str>, field: &str) -> Result<Option<String>, String> {
    gmed_mod_invoices::invoices::line_comments::normalize_line_comment(raw)
        .map_err(|_| format!("{field} is longer than {NOTE_MAX_CHARS} characters"))
}

pub(super) fn outlay_kind_input(raw: Option<&str>) -> Result<Option<&'static str>, &'static str> {
    match raw.map(str::trim).filter(|raw| !raw.is_empty()) {
        None => Ok(None),
        Some(OUTLAY_PATIENT_INVOICE) => Ok(Some(OUTLAY_PATIENT_INVOICE)),
        Some(OUTLAY_SUBCONTRACTOR) => Ok(Some(OUTLAY_SUBCONTRACTOR)),
        Some(_) => Err("outlay_kind must be patient_invoice or subcontractor"),
    }
}

pub(super) fn period(
    day: Option<NaiveDate>,
    until: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<(NaiveDate, Option<NaiveDate>), &'static str> {
    let day = day.unwrap_or(today);
    if day > today {
        return Err("The service date cannot lie in the future");
    }
    match until {
        Some(until) if until < day => Err("The end of the period lies before its first day"),
        Some(until) if until == day => Ok((day, None)),
        until => Ok((day, until)),
    }
}

pub(super) fn unprocessable(message: &str) -> axum::response::Response {
    err(StatusCode::UNPROCESSABLE_ENTITY, message)
}

pub(super) fn failed(error: impl std::fmt::Display, context: &str) -> axum::response::Response {
    tracing::error!(error = %error, "{context}");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
}

pub(super) fn maximum_amount() -> Decimal {
    Decimal::new(999_999_999_999, 2)
}

pub fn line_amounts(
    quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
    discount: Decimal,
    pass_through: bool,
) -> money::LineAmounts {
    money::line_amounts(
        quantity,
        unit_price,
        money::billed_vat_rate(pass_through, vat_rate),
        discount,
    )
}

#[derive(Default)]
struct Sums {
    net: Decimal,
    vat: Decimal,
    gross: Decimal,
}

impl Sums {
    fn add(&mut self, amounts: money::LineAmounts) {
        self.net += amounts.net;
        self.vat += amounts.vat;
        self.gross += amounts.gross;
    }

    fn json(&self) -> Value {
        json!({
            "net": money::money_string(self.net.round_cents()),
            "vat": money::money_string(self.vat.round_cents()),
            "gross": money::money_string(self.gross.round_cents()),
        })
    }
}

pub(super) async fn list_basket<D: super::OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersView) {
        return response;
    }
    if let Err(response) = super::require_full_order_read(&auth) {
        return response;
    }
    match super::can_access_order_preparation_with_deps(&state, &auth, order_id, None, &deps).await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let (order_currency, order_created_on) = match sqlx::query_as::<_, (String, NaiveDate)>(
        r#"SELECT UPPER(currency), (created_at AT TIME ZONE 'Europe/Berlin')::date
           FROM orders WHERE id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "load order currency for basket"),
    };

    let load_staff = require_basket_role(&auth).is_ok();

    let rows_fut = async {
        let sql = format!(
            r#"SELECT line.id, line.description, line.quantity, line.unit_price_snapshot AS unit_price,
                      line.vat_rate_snapshot AS vat_rate, line.discount_percent, line.is_cost_passthrough,
                      line.status, line.service_date, {appointment_day} AS appointment_day,
                      line.service_date_to, line.invoice_note,
                      line.outlay_kind, line.patient_billable, line.not_billable_reason,
                      line.external_document_id, line.basket_added_at, line.basket_added_by,
                      line.agency_service_id, line.delivered_at, line.approved_at,
                      line.source_interpreter_report_id, line.source_medical_appointment_id,
                      line.source_service_group_id, UPPER(line.currency) AS currency,
                      COALESCE(NULLIF(BTRIM(line.agency_service_name_snapshot), ''), catalog.service_name) AS service_name,
                      COALESCE(line.agency_service_unit_label_snapshot, catalog.unit_label) AS unit_label,
                      profile.vat_category,
                      doc.original_filename AS document_filename,
                      doc.auto_name AS document_auto_name,
                      doc.mime_type AS document_mime_type,
                      added_by.name AS added_by_name,
                      line.performed_by, performer.name AS performed_by_name,
                      line.provider_id, provider.name AS provider_name,
                      {billed} AS on_invoice,
                      {billed_quantity} AS billed_quantity,
                      EXISTS (
                          SELECT 1 FROM quotes quote
                          WHERE quote.order_id = line.order_id
                            AND quote.status NOT IN ('superseded', 'rejected', 'expired')
                            AND quote.line_items @> jsonb_build_array(
                                jsonb_build_object('source_order_leistung_id', line.id::text))
                      ) AS quoted,
                      (SELECT external.id FROM external_invoices external
                        WHERE external.order_leistung_id = line.id AND external.status <> 'cancelled'
                        ORDER BY external.created_at LIMIT 1) AS external_invoice_id
               FROM order_leistungen line
               LEFT JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
               LEFT JOIN tax_profiles profile ON profile.id = line.tax_profile_id
               LEFT JOIN documents doc ON doc.id = line.external_document_id
               LEFT JOIN users added_by ON added_by.id = line.basket_added_by
               LEFT JOIN users performer ON performer.id = line.performed_by
               LEFT JOIN providers provider ON provider.id = line.provider_id
               WHERE line.order_id = $1
                 AND line.status IN ('delivered', 'approved')
                 AND line.billing_waived_at IS NULL
               ORDER BY {rendered_day},
                        line.created_at, line.id"#,
            appointment_day = gmed_ops_core::service_day::appointment_day_sql("line"),
            rendered_day = gmed_ops_core::service_day::rendered_day_sql("line"),
            billed = LINE_BILLED_SQL,
            billed_quantity = LINE_BILLED_QUANTITY_SQL,
        );
        sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(order_id)
            .fetch_all(&state.db)
            .await
            .map_err(|error| failed(error, "list order basket"))
    };

    let concierge_vat_rate_fut = async {
        match sqlx::query_scalar::<_, Decimal>(
            r#"SELECT vat_rate
               FROM tax_profiles
               WHERE is_default AND is_active
                 AND valid_from <= CURRENT_DATE
                 AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)
               ORDER BY valid_from DESC
               LIMIT 1"#,
        )
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(rate)) => Ok(rate.round_commercial(2)),
            Ok(None) => Ok(Decimal::from(19)),
            Err(error) => Err(failed(error, "load default tax profile for basket")),
        }
    };

    let concierge_rows_fut = async {
        sqlx::query(
            r#"SELECT cs.id, cs.title, cs.quantity, cs.unit_price, UPPER(cs.currency) AS currency,
                      cs.starts_at, cs.completed_at, cs.billing_notes, cs.assigned_concierge_id,
                      u.name AS assigned_concierge_name,
                      EXISTS (
                          SELECT 1
                          FROM invoice_concierge_service_lines link
                          JOIN invoices invoice ON invoice.id = link.invoice_id
                          WHERE link.concierge_service_id = cs.id
                            AND invoice.status <> 'cancelled'
                            AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                      ) AS on_invoice
               FROM concierge_services cs
               LEFT JOIN appointments a ON a.id = cs.appointment_id
               LEFT JOIN users u ON u.id = cs.assigned_concierge_id
               WHERE COALESCE(cs.order_id, a.order_id) = $1
                 AND cs.billing_status = 'ready'
                 AND cs.status <> 'cancelled'
                 AND NOT EXISTS (
                     SELECT 1
                     FROM concierge_receipt_services crs
                     JOIN external_invoice_patient_invoice_allocations alloc
                       ON alloc.external_invoice_id = crs.external_invoice_id
                      AND alloc.reversed_at IS NULL
                     JOIN invoices inv ON inv.id = alloc.patient_invoice_id
                     WHERE crs.concierge_service_id = cs.id
                       AND inv.status <> 'cancelled'
                       AND NOT (inv.total_gross > 0 AND COALESCE(inv.credited_amount, 0) >= inv.total_gross)
                 )
               ORDER BY COALESCE(cs.starts_at, cs.completed_at, cs.created_at), cs.id"#,
        )
        .bind(order_id)
        .fetch_all(&state.db)
        .await
        .map_err(|error| failed(error, "list basket concierge services"))
    };

    let receipt_rows_fut = async {
        sqlx::query(
            r#"SELECT external.id, external.external_invoice_number,
                      COALESCE(external.invoice_date, receipt.expense_date) AS receipt_date,
                      COALESCE(NULLIF(BTRIM(service.title), ''), NULLIF(BTRIM(task.title), ''))
                          AS description,
                      COALESCE(NULLIF(BTRIM(receipt.vendor_name), ''), NULLIF(BTRIM(provider.name), ''),
                               external.supplier_name) AS vendor_name,
                      external.amount_gross, UPPER(external.currency) AS currency, external.paid_by,
                      service.id AS concierge_service_id,
                      receivable.remaining_receivable_gross, receivable.waived_receivable_gross,
                      receivable.order_service_billed, receivable.concierge_sale_billed,
                      rebilling.invoice_id AS rebilling_invoice_id,
                      rebilling.invoice_number AS rebilling_invoice_number,
                      rebilling.invoice_status AS rebilling_invoice_status,
                      sale.invoice_id AS sale_invoice_id,
                      sale.invoice_number AS sale_invoice_number,
                      sale.invoice_status AS sale_invoice_status
               FROM external_invoices external
               JOIN concierge_expense_submissions receipt
                 ON receipt.id = external.source_concierge_expense_id
               LEFT JOIN tasks task ON task.id = receipt.task_id
               LEFT JOIN concierge_services service
                 ON service.id = COALESCE(receipt.concierge_service_id, task.concierge_service_id)
               LEFT JOIN providers provider ON provider.id = external.provider_id
               JOIN external_invoice_receivable_balances receivable
                 ON receivable.external_invoice_id = external.id
               LEFT JOIN LATERAL (
                   SELECT invoice.id AS invoice_id, invoice.invoice_number,
                          invoice.status AS invoice_status
                   FROM external_invoice_patient_invoice_allocations allocation
                   JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
                   WHERE allocation.external_invoice_id = external.id
                     AND allocation.reversed_at IS NULL
                     AND invoice.status <> 'cancelled'
                   ORDER BY allocation.created_at DESC
                   LIMIT 1
               ) rebilling ON true
               LEFT JOIN LATERAL (
                   SELECT invoice.id AS invoice_id, invoice.invoice_number,
                          invoice.status AS invoice_status
                   FROM invoice_concierge_service_lines link
                   JOIN invoices invoice ON invoice.id = link.invoice_id
                   WHERE link.concierge_service_id = service.id
                     AND invoice.status <> 'cancelled'
                     AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                   ORDER BY link.created_at DESC
                   LIMIT 1
               ) sale ON true
               WHERE external.order_id = $1
                 AND external.source_concierge_expense_id IS NOT NULL
                 AND external.status <> 'cancelled'
               ORDER BY COALESCE(external.invoice_date, receipt.expense_date), external.created_at, external.id"#,
        )
        .bind(order_id)
        .fetch_all(&state.db)
        .await
        .map_err(|error| failed(error, "list basket concierge receipts"))
    };

    let staff_fut = async {
        if load_staff {
            sqlx::query(
                r#"SELECT id, name, role FROM users
                   WHERE is_active AND role <> 'patient'
                   ORDER BY name, id"#,
            )
            .fetch_all(&state.db)
            .await
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        json!({
                            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                            "name": row.try_get::<String, _>("name").unwrap_or_default(),
                            "role": row.try_get::<String, _>("role").unwrap_or_default(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .map_err(|error| failed(error, "list basket performers"))
        } else {
            Ok(Vec::new())
        }
    };

    let (rows, concierge_vat_rate, concierge_rows, receipt_rows, staff) = match tokio::try_join!(
        Box::pin(rows_fut),
        Box::pin(concierge_vat_rate_fut),
        Box::pin(concierge_rows_fut),
        Box::pin(receipt_rows_fut),
        Box::pin(staff_fut),
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    let mut items = Vec::with_capacity(rows.len());
    let mut services = Sums::default();
    let mut outlays = Sums::default();
    let mut outlays_patient_invoice = Sums::default();
    let mut outlays_subcontractor = Sums::default();
    let mut internal = Sums::default();
    let mut currency = order_currency.clone();
    for row in rows {
        let quantity = row.try_get::<Decimal, _>("quantity").unwrap_or_default();
        let unit_price = row.try_get::<Decimal, _>("unit_price").unwrap_or_default();
        let vat_rate = row.try_get::<Decimal, _>("vat_rate").unwrap_or_default();
        let discount = row
            .try_get::<Decimal, _>("discount_percent")
            .unwrap_or_default();
        let pass_through = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false);
        let billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
        let outlay_kind = row
            .try_get::<Option<String>, _>("outlay_kind")
            .unwrap_or_default();
        let amounts = line_amounts(quantity, unit_price, vat_rate, discount, pass_through);
        if let Ok(value) = row.try_get::<String, _>("currency") {
            currency = value;
        }
        let on_invoice = row.try_get::<bool, _>("on_invoice").unwrap_or(false);
        let billed_quantity = row
            .try_get::<Decimal, _>("billed_quantity")
            .unwrap_or_default();
        let open = open_quantity(quantity, on_invoice, billed_quantity);
        let open_amounts = line_amounts(open, unit_price, vat_rate, discount, pass_through);
        if !billable {
            internal.add(open_amounts);
        } else if pass_through {
            outlays.add(open_amounts);
            match outlay_kind.as_deref() {
                Some(OUTLAY_PATIENT_INVOICE) => outlays_patient_invoice.add(open_amounts),
                Some(OUTLAY_SUBCONTRACTOR) => outlays_subcontractor.add(open_amounts),
                _ => {}
            }
        } else {
            services.add(open_amounts);
        }
        let basket_added_at = row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("basket_added_at")
            .unwrap_or_default();
        let source = if basket_added_at.is_some() {
            "basket"
        } else if row
            .try_get::<Option<Uuid>, _>("source_interpreter_report_id")
            .unwrap_or_default()
            .is_some()
        {
            "interpreter_report"
        } else if row
            .try_get::<Option<Uuid>, _>("source_medical_appointment_id")
            .unwrap_or_default()
            .is_some()
            || row
                .try_get::<Option<Uuid>, _>("source_service_group_id")
                .unwrap_or_default()
                .is_some()
        {
            "appointment"
        } else {
            "order"
        };
        let undated_outlay = pass_through && basket_added_at.is_some();
        let service_date = row
            .try_get::<Option<NaiveDate>, _>("appointment_day")
            .unwrap_or_default()
            .or_else(|| {
                row.try_get::<Option<NaiveDate>, _>("service_date")
                    .unwrap_or_default()
            })
            .or_else(|| {
                if undated_outlay {
                    return None;
                }
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("delivered_at")
                    .unwrap_or_default()
                    .map(gmed_doc_engine::app_time::date_of)
            });
        items.push(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "kind": if pass_through { KIND_KOSTENUEBERNAHME } else { KIND_SERVICE },
            "source": source,
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "description": row.try_get::<String, _>("description").unwrap_or_default(),
            "agency_service_id": row.try_get::<Option<Uuid>, _>("agency_service_id").unwrap_or_default(),
            "service_name": row.try_get::<Option<String>, _>("service_name").unwrap_or_default(),
            "unit_label": row.try_get::<Option<String>, _>("unit_label").unwrap_or_default(),
            "service_date": service_date.map(|day| day.to_string()),
            "service_date_to": row.try_get::<Option<NaiveDate>, _>("service_date_to").unwrap_or_default().map(|day| day.to_string()),
            "quantity": money::money_string(quantity.round_commercial(2)),
            "unit_price": money::money_string(unit_price),
            "discount_percent": money::money_string(discount),
            "vat_rate": money::money_string(money::billed_vat_rate(pass_through, vat_rate)),
            "vat_category": row.try_get::<Option<String>, _>("vat_category").unwrap_or_default(),
            "net": money::money_string(amounts.net),
            "vat": money::money_string(amounts.vat),
            "gross": money::money_string(amounts.gross),
            "is_cost_passthrough": pass_through,
            "outlay_kind": outlay_kind,
            "invoice_note": row.try_get::<Option<String>, _>("invoice_note").unwrap_or_default(),
            "patient_billable": billable,
            "not_billable_reason": row.try_get::<Option<String>, _>("not_billable_reason").unwrap_or_default(),
            "document_id": row.try_get::<Option<Uuid>, _>("external_document_id").unwrap_or_default(),
            "document_name": row.try_get::<Option<String>, _>("document_auto_name").unwrap_or_default()
                .or_else(|| row.try_get::<Option<String>, _>("document_filename").unwrap_or_default()),
            "document_mime_type": row.try_get::<Option<String>, _>("document_mime_type").unwrap_or_default(),
            "external_invoice_id": row.try_get::<Option<Uuid>, _>("external_invoice_id").unwrap_or_default(),
            "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
            "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
            "added_by": row.try_get::<Option<Uuid>, _>("basket_added_by").unwrap_or_default(),
            "performed_by": row.try_get::<Option<Uuid>, _>("performed_by").unwrap_or_default(),
            "performed_by_name": row.try_get::<Option<String>, _>("performed_by_name").unwrap_or_default(),
            "added_by_name": row.try_get::<Option<String>, _>("added_by_name").unwrap_or_default(),
            "added_at": basket_added_at,
            "on_invoice": on_invoice,
            "billed_quantity": money::money_string(billed_quantity.round_commercial(2)),
            "open_quantity": money::money_string(open.round_commercial(2)),
            "open_gross": money::money_string(open_amounts.gross),
            "quoted": row.try_get::<bool, _>("quoted").unwrap_or(false),
            "editable": !on_invoice,
            "basket_item": basket_added_at.is_some(),
        }));
    }

    let mut concierge_awaiting_price = Vec::new();
    for row in concierge_rows {
        let quantity = row
            .try_get::<Decimal, _>("quantity")
            .unwrap_or(Decimal::ONE);
        let on_invoice = row.try_get::<bool, _>("on_invoice").unwrap_or(false);
        let item_currency = row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| order_currency.clone());
        let service_date = row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
            .unwrap_or_default()
            .or_else(|| {
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at")
                    .unwrap_or_default()
            })
            .map(gmed_doc_engine::app_time::date_of);
        let Some(unit_price) = row
            .try_get::<Option<Decimal>, _>("unit_price")
            .unwrap_or_default()
            .filter(|price| *price > Decimal::ZERO)
        else {
            if !on_invoice {
                concierge_awaiting_price.push(json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "description": row.try_get::<String, _>("title").unwrap_or_default(),
                    "service_date": service_date.map(|d| d.format("%Y-%m-%d").to_string()),
                    "quantity": quantity.normalize().to_string(),
                    "currency": item_currency,
                    "performed_by_name": row.try_get::<Option<String>, _>("assigned_concierge_name").unwrap_or_default(),
                    "state": "awaiting_price",
                }));
            }
            continue;
        };
        let currency_mismatch = item_currency != order_currency;
        let amounts = line_amounts(
            quantity,
            unit_price,
            concierge_vat_rate,
            Decimal::ZERO,
            false,
        );
        if !on_invoice && !currency_mismatch {
            services.add(amounts);
        }
        let title = row.try_get::<String, _>("title").unwrap_or_default();
        items.push(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "kind": KIND_SERVICE,
            "source": "concierge_service",
            "status": "delivered",
            "description": title,
            "agency_service_id": Option::<Uuid>::None,
            "service_name": Option::<String>::None,
            "unit_label": Option::<String>::None,
            "service_date": service_date.map(|d| d.format("%Y-%m-%d").to_string()),
            "service_date_to": Option::<String>::None,
            "quantity": quantity.normalize().to_string(),
            "unit_price": money::money_string(unit_price),
            "discount_percent": "0.00",
            "vat_rate": money::money_string(concierge_vat_rate),
            "vat_category": Option::<String>::None,
            "currency": item_currency,
            "currency_mismatch": currency_mismatch,
            "net": money::money_string(amounts.net),
            "vat": money::money_string(amounts.vat),
            "gross": money::money_string(amounts.gross),
            "is_cost_passthrough": false,
            "outlay_kind": Option::<String>::None,
            "invoice_note": row.try_get::<Option<String>, _>("billing_notes").unwrap_or_default(),
            "patient_billable": true,
            "not_billable_reason": Option::<String>::None,
            "document_id": Option::<Uuid>::None,
            "document_name": Option::<String>::None,
            "external_invoice_id": Option::<Uuid>::None,
            "provider_id": Option::<Uuid>::None,
            "provider_name": Option::<String>::None,
            "added_by": Option::<Uuid>::None,
            "performed_by": row.try_get::<Option<Uuid>, _>("assigned_concierge_id").unwrap_or_default(),
            "performed_by_name": row.try_get::<Option<String>, _>("assigned_concierge_name").unwrap_or_default(),
            "added_by_name": Option::<String>::None,
            "added_at": Option::<chrono::DateTime<chrono::Utc>>::None,
            "on_invoice": on_invoice,
            "quoted": false,
            "editable": false,
            "basket_item": false,
        }));
    }

    let concierge_receipts = receipt_rows
        .iter()
        .map(|row| {
            let rebilling_invoice = row
                .try_get::<Option<Uuid>, _>("rebilling_invoice_id")
                .unwrap_or_default();
            let sale_billed = row
                .try_get::<bool, _>("concierge_sale_billed")
                .unwrap_or(false);
            let remaining = row
                .try_get::<Decimal, _>("remaining_receivable_gross")
                .unwrap_or_default();
            let waived = row
                .try_get::<Decimal, _>("waived_receivable_gross")
                .unwrap_or_default();
            let (receipt_state, prefix) = if rebilling_invoice.is_some() {
                ("on_patient_invoice", "rebilling")
            } else if sale_billed {
                ("billed_as_service", "sale")
            } else if row
                .try_get::<bool, _>("order_service_billed")
                .unwrap_or(false)
            {
                ("billed_as_service", "")
            } else if row.try_get::<String, _>("paid_by").unwrap_or_default() == "patient" {
                ("paid_by_patient", "")
            } else if remaining <= Decimal::ZERO && waived > Decimal::ZERO {
                ("not_rebilled", "")
            } else {
                ("awaiting_rebilling", "")
            };
            let invoice_field = |name: &str| -> Option<String> {
                if prefix.is_empty() {
                    return None;
                }
                row.try_get::<Option<String>, _>(format!("{prefix}_invoice_{name}").as_str())
                    .unwrap_or_default()
            };
            let invoice_id = if prefix.is_empty() {
                None
            } else {
                row.try_get::<Option<Uuid>, _>(format!("{prefix}_invoice_id").as_str())
                    .unwrap_or_default()
            };
            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "external_invoice_number": row.try_get::<String, _>("external_invoice_number").unwrap_or_default(),
                "date": row.try_get::<Option<NaiveDate>, _>("receipt_date").unwrap_or_default().map(|day| day.to_string()),
                "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                "vendor_name": row.try_get::<Option<String>, _>("vendor_name").unwrap_or_default(),
                "amount_gross": money::money_string(row.try_get::<Decimal, _>("amount_gross").unwrap_or_default()),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
                "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
                "state": receipt_state,
                "invoice_id": invoice_id,
                "invoice_number": invoice_field("number"),
                "invoice_status": invoice_field("status"),
            })
        })
        .collect::<Vec<_>>();

    let total_gross = (services.gross + outlays.gross).round_cents();
    Json(json!({
        "order_id": order_id,
        "currency": currency,
        "order_created_on": order_created_on.to_string(),
        "items": items,
        "concierge_receipts": concierge_receipts,
        "concierge_awaiting_price": concierge_awaiting_price,
        "staff": staff,
        "sums": {
            "services": services.json(),
            "kostenuebernahme": outlays.json(),
            "kostenuebernahme_patient_invoice": outlays_patient_invoice.json(),
            "kostenuebernahme_subcontractor": outlays_subcontractor.json(),
            "internal": internal.json(),
            "total_gross": money::money_string(total_gross),
        },
    }))
    .into_response()
}

pub(super) async fn writable_order(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    deps: &impl super::OrdersDeps,
) -> Result<(Uuid, String), axum::response::Response> {
    match super::can_access_order(state, auth, order_id, None, deps).await {
        Ok(true) => {}
        Ok(false) => return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(response) => return Err(response),
    }
    let row = sqlx::query(
        "SELECT patient_id, status, UPPER(currency) AS currency FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "load order for the basket"))?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    if status == "cancelled" {
        return Err(super::order_closed_for_new_services());
    }
    let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return Err(unprocessable("patient_required"));
    };
    Ok((
        patient_id,
        row.try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
    ))
}

pub(super) fn check_whole_piece_quantity(
    unit_label: Option<&str>,
    quantity: Decimal,
) -> Result<(), axum::response::Response> {
    if !quantity.fract().is_zero()
        && unit_label.is_some_and(gmed_doc_engine::order_document_texts::is_whole_piece_unit)
    {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            ORDER_SERVICE_WHOLE_QUANTITY,
            "This service is counted in whole units: enter a whole quantity",
        ));
    }
    Ok(())
}

pub(super) fn can_sync_outlay_supplier_receipt(
    invoice_status: &str,
    existing_document_id: Option<Uuid>,
    next_document_id: Option<Uuid>,
) -> bool {
    existing_document_id == next_document_id
        || matches!(invoice_status, "expected" | "received")
        || existing_document_id.is_none()
}

pub(super) async fn check_performer(
    state: &AppState,
    user_id: Uuid,
) -> Result<(), axum::response::Response> {
    let staff = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = $1 AND is_active AND role <> 'patient')",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "validate basket performer"))?;
    if staff {
        Ok(())
    } else {
        Err(unprocessable(
            "The performer must be an active staff member",
        ))
    }
}

pub(super) async fn check_document(
    state: &AppState,
    document_id: Uuid,
    patient_id: Uuid,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    let valid = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM documents
               WHERE id = $1 AND patient_id = $2 AND order_id = $3
                 AND is_medical = false AND file_deleted_at IS NULL
                 AND status <> 'archived'
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| failed(error, "validate basket document"))?;
    if valid {
        Ok(())
    } else {
        Err(unprocessable(
            "The invoice document must belong to the same patient and order",
        ))
    }
}

pub(super) async fn load_provider_name(
    state: &AppState,
    provider_id: Uuid,
) -> Result<String, axum::response::Response> {
    let name = match sqlx::query_scalar::<_, String>("SELECT name FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(name)) => name,
        Ok(None) => return Err(unprocessable("Selected provider does not exist")),
        Err(error) => return Err(failed(error, "check provider for basket outlay")),
    };
    match gmed_ops_core::assignment_eligibility::provider_accepts_new_work(&state.db, provider_id)
        .await
    {
        Ok(Some(false)) => Err(unprocessable(
            gmed_ops_core::assignment_eligibility::INACTIVE_PROVIDER_MESSAGE,
        )),
        Ok(_) => Ok(name),
        Err(error) => Err(failed(error, "check provider status for basket outlay")),
    }
}

const OUTLAY_SUPPLIER_INVOICE_BILLED: &str = "basket_outlay_supplier_invoice_billed";
const OUTLAY_CANCEL_IN_BASKET: &str = "basket_outlay_cancel_in_basket";

pub(super) async fn outlay_supplier_invoice_leave_refusal(
    db: &sqlx::PgPool,
    line_id: Uuid,
) -> Result<Option<axum::response::Response>, sqlx::Error> {
    let sql = format!(
        r#"SELECT line.is_cost_passthrough, line.status,
                  line.basket_added_at IS NOT NULL AS basket_item,
                  {billed} AS billed
           FROM order_leistungen line
           WHERE line.id = $1"#,
        billed = LINE_BILLED_SQL,
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(line_id)
        .fetch_optional(db)
        .await?
    else {
        return Ok(None);
    };
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    if !row
        .try_get::<bool, _>("is_cost_passthrough")
        .unwrap_or(false)
        || status == "cancelled"
    {
        return Ok(None);
    }
    if row.try_get::<bool, _>("billed").unwrap_or(false) {
        return Ok(Some(coded_err(
            StatusCode::CONFLICT,
            OUTLAY_SUPPLIER_INVOICE_BILLED,
            "A patient invoice bills the outlay of this supplier invoice: remove it from the draft or credit the invoice first",
        )));
    }
    if row.try_get::<bool, _>("basket_item").unwrap_or(false)
        && matches!(status.as_str(), "delivered" | "approved")
    {
        return Ok(Some(coded_err(
            StatusCode::CONFLICT,
            OUTLAY_CANCEL_IN_BASKET,
            "A Kostenübernahme is removed in the order basket, together with its supplier invoice",
        )));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_period_ends_on_or_after_its_day_and_starts_no_later_than_today() {
        let today = day("2026-12-01");
        assert_eq!(
            period(Some(day("2026-11-30")), Some(day("2026-12-08")), today),
            Ok((day("2026-11-30"), Some(day("2026-12-08"))))
        );
        assert_eq!(
            period(Some(day("2026-11-30")), Some(day("2026-11-30")), today),
            Ok((day("2026-11-30"), None))
        );
        assert!(period(Some(day("2026-11-30")), Some(day("2026-11-29")), today).is_err());
        assert!(period(Some(day("2026-12-02")), None, today).is_err());
        assert_eq!(period(None, None, today), Ok((today, None)));
    }

    #[test]
    fn amounts_read_numbers_and_german_text() {
        assert_eq!(
            decimal_input(Some(&json!("1.234,56")), "amount").unwrap(),
            Some(Decimal::new(123_456, 2))
        );
        assert_eq!(
            decimal_input(Some(&json!(2.5)), "quantity").unwrap(),
            Some(Decimal::new(25, 1))
        );
        assert_eq!(decimal_input(Some(&json!("")), "quantity").unwrap(), None);
        assert!(decimal_input(Some(&json!("-3")), "quantity").is_err());
        assert!(decimal_input(Some(&json!(-25)), "unit price").is_err());
        assert!(decimal_input(Some(&json!(-0.01)), "unit price").is_err());
        assert_eq!(
            decimal_input(Some(&json!(0)), "unit price").unwrap(),
            Some(Decimal::ZERO)
        );
        assert_eq!(
            quantity_input(Some(&json!("1.255")), "quantity").unwrap(),
            Some(Decimal::new(1255, 3))
        );
        assert_eq!(
            quantity_input(Some(&json!("0.125")), "quantity").unwrap(),
            Some(Decimal::new(125, 3))
        );
        assert_eq!(
            quantity_input(Some(&json!("1,5")), "quantity").unwrap(),
            Some(Decimal::new(15, 1))
        );
        assert!(quantity_input(Some(&json!("-1.5")), "quantity").is_err());
    }

    #[test]
    fn a_note_is_trimmed_and_limited() {
        assert_eq!(note_input(Some("  "), "note").unwrap(), None);
        assert_eq!(
            note_input(Some(" Apotheke "), "note").unwrap(),
            Some("Apotheke".to_string())
        );
        assert!(note_input(Some(&"x".repeat(301)), "note").is_err());
    }

    #[test]
    fn whole_piece_units_reject_fractional_quantities_in_the_basket() {
        for unit in [
            "Stück",
            "pro stück",
            "pcs",
            "piece",
            "pieces",
            "Fahrt",
            "Fahrten",
            "ride",
            "rides",
            "trip",
            "trips",
            "transfer",
            "поездки",
            "Termin",
            "Termine",
            "appointment",
            "appointments",
            "приёмы",
        ] {
            let err = check_whole_piece_quantity(Some(unit), Decimal::new(15, 1)).unwrap_err();
            assert_eq!(err.status(), StatusCode::UNPROCESSABLE_ENTITY, "{unit}");
            assert!(
                check_whole_piece_quantity(Some(unit), Decimal::new(20000, 4)).is_ok(),
                "{unit} must accept whole 2.0000"
            );
        }
        for unit in [
            Some("hour"),
            Some("day"),
            Some("unit"),
            Some("package"),
            Some("Paket"),
            Some("Pauschale"),
            Some("Sitzung"),
            None,
        ] {
            assert!(
                check_whole_piece_quantity(unit, Decimal::new(15, 1)).is_ok(),
                "{unit:?} must allow fractional 1.5"
            );
        }
    }

    #[test]
    fn outlay_receipt_sync_refuses_replacing_a_settled_invoices_existing_receipt() {
        let doc_a = Uuid::new_v4();
        let doc_b = Uuid::new_v4();
        assert!(can_sync_outlay_supplier_receipt(
            "expected",
            None,
            Some(doc_a)
        ));
        assert!(can_sync_outlay_supplier_receipt(
            "received",
            Some(doc_a),
            Some(doc_b)
        ));
        assert!(can_sync_outlay_supplier_receipt(
            "approved",
            None,
            Some(doc_a)
        ));
        assert!(can_sync_outlay_supplier_receipt("paid", None, Some(doc_a)));
        assert!(can_sync_outlay_supplier_receipt(
            "paid",
            Some(doc_a),
            Some(doc_a)
        ));
        assert!(!can_sync_outlay_supplier_receipt(
            "approved",
            Some(doc_a),
            Some(doc_b)
        ));
        assert!(!can_sync_outlay_supplier_receipt(
            "paid",
            Some(doc_a),
            Some(doc_b)
        ));
    }
}
