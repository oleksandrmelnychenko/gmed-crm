use axum::{
    Json,
    extract::{Extension, Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::basket::{
    AMOUNT_OUT_OF_RANGE, BASKET_ITEM_INVOICED, BASKET_QUANTITY_ABOVE_DELIVERED,
    KOSTENUEBERNAHME_PREFIX, LINE_BILLED_QUANTITY_SQL, LINE_BILLED_SQL,
    OUTLAY_SUPPLIER_INVOICE_SETTLED, can_sync_outlay_supplier_receipt, check_performer,
    check_whole_piece_quantity, decimal_input, double_option, failed, load_provider_name,
    maximum_amount, note_input, outlay_kind_input, parse_day, period, quantity_input,
    require_basket_role, unprocessable, writable_order,
};
use super::{client_terms, coded_err, err};
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::{self, CommercialRounding};

#[derive(Deserialize)]
pub(super) struct UpdateBasketItemRequest {
    #[serde(default)]
    service_date: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    service_date_to: Option<Option<String>>,
    #[serde(default)]
    quantity: Option<Value>,
    #[serde(default)]
    unit_price: Option<Value>,
    #[serde(default)]
    amount_gross: Option<Value>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    outlay_kind: Option<String>,
    #[serde(default)]
    discount_percent: Option<Value>,
    #[serde(default, deserialize_with = "double_option")]
    invoice_note: Option<Option<String>>,
    #[serde(default)]
    patient_billable: Option<bool>,
    #[serde(default, deserialize_with = "double_option")]
    not_billable_reason: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    performed_by: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "double_option")]
    provider_id: Option<Option<Uuid>>,
    #[serde(default)]
    document_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct DeleteBasketItemRequest {
    reason: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct SplitBasketItemRequest {
    quantity: Value,
    #[serde(default)]
    remainder: Option<String>,
    #[serde(default)]
    not_billable_reason: Option<String>,
}

struct CurrentLine {
    status: String,
    pass_through: bool,
    basket_item: bool,
    billed: bool,
    billed_quantity: Decimal,
    waived: bool,
    quantity: Decimal,
    unit_price: Decimal,
    discount: Decimal,
    service_date: Option<NaiveDate>,
    service_date_to: Option<NaiveDate>,
    invoice_note: Option<String>,
    outlay_kind: Option<String>,
    patient_billable: bool,
    not_billable_reason: Option<String>,
    description: String,
    performed_by: Option<Uuid>,
    provider_id: Option<Uuid>,
    document_id: Option<Uuid>,
    unit_label: Option<String>,
    quoted: bool,
}

async fn lock_line(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    line_id: Uuid,
) -> Result<CurrentLine, axum::response::Response> {
    let sql = format!(
        r#"SELECT line.status, line.is_cost_passthrough, line.basket_added_at IS NOT NULL AS basket_item,
                  line.billing_waived_at IS NOT NULL AS waived,
                  line.quantity, line.unit_price, line.discount_percent,
                  line.service_date, line.service_date_to, line.invoice_note, line.outlay_kind,
                  line.patient_billable, line.not_billable_reason, line.description,
                  line.performed_by, line.provider_id, line.external_document_id,
                  COALESCE(line.agency_service_unit_label_snapshot, catalog.unit_label) AS unit_label,
                  EXISTS (
                      SELECT 1 FROM quotes quote
                      WHERE quote.order_id = line.order_id
                        AND quote.status NOT IN ('superseded', 'rejected', 'expired')
                        AND quote.line_items @> jsonb_build_array(
                            jsonb_build_object('source_order_leistung_id', line.id::text))
                  ) AS quoted,
                  {billed} AS billed,
                  {billed_quantity} AS billed_quantity
           FROM order_leistungen line
           LEFT JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
           WHERE line.id = $1 AND line.order_id = $2
           FOR UPDATE OF line"#,
        billed = LINE_BILLED_SQL,
        billed_quantity = LINE_BILLED_QUANTITY_SQL,
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(line_id)
        .bind(order_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| failed(error, "lock basket line"))?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Order service not found"));
    };
    Ok(CurrentLine {
        status: row.try_get("status").unwrap_or_default(),
        pass_through: row.try_get("is_cost_passthrough").unwrap_or(false),
        basket_item: row.try_get("basket_item").unwrap_or(false),
        billed: row.try_get("billed").unwrap_or(false),
        billed_quantity: row.try_get("billed_quantity").unwrap_or_default(),
        waived: row.try_get("waived").unwrap_or(false),
        quantity: row.try_get("quantity").unwrap_or_default(),
        unit_price: row.try_get("unit_price").unwrap_or_default(),
        discount: row.try_get("discount_percent").unwrap_or_default(),
        service_date: row.try_get("service_date").unwrap_or_default(),
        service_date_to: row.try_get("service_date_to").unwrap_or_default(),
        invoice_note: row.try_get("invoice_note").unwrap_or_default(),
        outlay_kind: row.try_get("outlay_kind").unwrap_or_default(),
        patient_billable: row.try_get("patient_billable").unwrap_or(true),
        not_billable_reason: row.try_get("not_billable_reason").unwrap_or_default(),
        description: row.try_get("description").unwrap_or_default(),
        performed_by: row.try_get("performed_by").unwrap_or_default(),
        provider_id: row.try_get("provider_id").unwrap_or_default(),
        document_id: row.try_get("external_document_id").unwrap_or_default(),
        unit_label: row.try_get("unit_label").unwrap_or_default(),
        quoted: row.try_get("quoted").unwrap_or(false),
    })
}

fn ensure_open(line: &CurrentLine) -> Result<(), axum::response::Response> {
    if line.status == "invoiced"
        || line.billed
        || line.billed_quantity > Decimal::ZERO
        || line.waived
    {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({
                "error": BASKET_ITEM_INVOICED,
                "message": "An invoice already bills this item: it stays as billed",
            })),
        )
            .into_response());
    }
    if !matches!(line.status.as_str(), "delivered" | "approved") {
        return Err(err(
            StatusCode::CONFLICT,
            "Only a delivered or approved service is in the basket",
        ));
    }
    Ok(())
}

pub(super) async fn update_basket_item<D: super::OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, line_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<UpdateBasketItemRequest>, JsonRejection>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    let body = match gmed_mod_finance_ops::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let changes_terms = body.service_date.is_some()
        || body.service_date_to.is_some()
        || body.quantity.is_some()
        || body.unit_price.is_some()
        || body.amount_gross.is_some()
        || body.description.is_some()
        || body.outlay_kind.is_some()
        || body.provider_id.is_some()
        || body.document_id.is_some();
    let patient_id = match writable_order(&state, &auth, order_id, &deps).await {
        Ok((patient_id, _)) => patient_id,
        Err(response) => return response,
    };
    if let Some(document_id) = body.document_id
        && let Err(response) = super::basket_documents::check_document(
            &state,
            &auth,
            document_id,
            patient_id,
            order_id,
            Some(line_id),
            &deps,
        )
        .await
    {
        return response;
    }
    let today = gmed_doc_engine::app_time::today();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin basket edit"),
    };
    let terms_before = match client_terms::lock_before(&mut tx, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock order terms for a basket edit"),
    };
    let current = match lock_line(&mut tx, order_id, line_id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    if let Err(response) = ensure_open(&current) {
        return response;
    }
    if changes_terms && !current.basket_item {
        return err(
            StatusCode::CONFLICT,
            "Day, quantity and amount change only on items added through the basket",
        );
    }

    if body.document_id.is_some() && !current.pass_through {
        return unprocessable("Only a Kostenübernahme carries the original invoice");
    }

    let clears_day = current.pass_through
        && body
            .service_date
            .as_deref()
            .is_some_and(|raw| raw.trim().is_empty());
    let day = match parse_day(body.service_date.as_deref(), "service_date") {
        Ok(Some(day)) => Some(day),
        Ok(None) if clears_day => None,
        Ok(None) => current.service_date,
        Err(message) => return unprocessable(&message),
    };
    let until = match &body.service_date_to {
        None => current.service_date_to,
        Some(raw) => match parse_day(raw.as_deref(), "service_date_to") {
            Ok(value) => value,
            Err(message) => return unprocessable(&message),
        },
    };
    let (service_date, service_date_to) = if current.basket_item {
        if current.pass_through && day.is_none() && until.is_none() {
            (None, None)
        } else {
            match period(day, until, today) {
                Ok((day, until)) => (Some(day), until),
                Err(message) => return unprocessable(message),
            }
        }
    } else {
        (current.service_date, current.service_date_to)
    };
    let document_id = body.document_id.or(current.document_id);
    let mut quantity = current.quantity;
    let mut unit_price = current.unit_price;
    if current.pass_through {
        if body.quantity.is_some() || body.unit_price.is_some() {
            return unprocessable("A Kostenübernahme changes its amount, not quantity or price");
        }
        match decimal_input(body.amount_gross.as_ref(), "amount") {
            Ok(Some(amount))
                if amount.round_cents() > Decimal::ZERO && amount <= maximum_amount() =>
            {
                unit_price = amount.round_cents();
                quantity = Decimal::ONE;
            }
            Ok(Some(_)) => return unprocessable("The amount must be greater than zero"),
            Ok(None) => {}
            Err(message) => return unprocessable(&message),
        }
    } else {
        if body.amount_gross.is_some() || body.outlay_kind.is_some() {
            return unprocessable("A service changes quantity and price, not an outlay amount");
        }
        match quantity_input(body.quantity.as_ref(), "quantity") {
            Ok(Some(value)) if value > Decimal::ZERO && value <= Decimal::new(1_000_000, 0) => {
                let next_quantity = value.round_commercial(4);
                if next_quantity != current.quantity
                    && let Err(response) =
                        check_whole_piece_quantity(current.unit_label.as_deref(), next_quantity)
                {
                    return response;
                }
                quantity = next_quantity;
            }
            Ok(Some(_)) => return unprocessable("Service quantity must be greater than zero"),
            Ok(None) => {}
            Err(message) => return unprocessable(&message),
        }
        match decimal_input(body.unit_price.as_ref(), "unit price") {
            Ok(Some(value)) if value <= maximum_amount() => unit_price = value.round_cents(),
            Ok(Some(_)) => {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    AMOUNT_OUT_OF_RANGE,
                    "The unit price is outside the supported range",
                );
            }
            Ok(None) => {}
            Err(message) => return unprocessable(&message),
        }
        if quantity * unit_price > maximum_amount() {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                AMOUNT_OUT_OF_RANGE,
                "Service quantity or price is outside the supported amount range",
            );
        }
    }
    let discount = match body.discount_percent.as_ref() {
        None => current.discount,
        Some(value) => match money::discount_percent_input(Some(value)) {
            Ok(value) => value,
            Err(message) => return unprocessable(message),
        },
    };
    if current.pass_through && discount > Decimal::ZERO {
        return unprocessable("A pass-through cost cannot have a discount");
    }
    if current.quoted && discount != current.discount {
        return coded_err(
            StatusCode::CONFLICT,
            "basket_item_quoted_terms",
            "An estimate line bills this service: change its discount in the order services",
        );
    }
    let invoice_note = match &body.invoice_note {
        None => current.invoice_note.clone(),
        Some(raw) => match note_input(raw.as_deref(), "invoice_note") {
            Ok(value) => value,
            Err(message) => return unprocessable(&message),
        },
    };
    let outlay_kind = match body.outlay_kind.as_deref() {
        None => current.outlay_kind.clone(),
        Some(raw) => match outlay_kind_input(Some(raw)) {
            Ok(Some(kind)) => Some(kind.to_string()),
            Ok(None) => {
                return unprocessable("outlay_kind must be patient_invoice or subcontractor");
            }
            Err(message) => return unprocessable(message),
        },
    };
    let description = match body.description.as_deref().map(str::trim) {
        None => current.description.clone(),
        Some("") => return unprocessable("Service description is required"),
        Some(text) if text.chars().count() > 400 => {
            return unprocessable("The description is too long");
        }
        Some(text) if current.pass_through => format!("{KOSTENUEBERNAHME_PREFIX}{text}"),
        Some(text) => text.to_string(),
    };
    let performed_by = match body.performed_by {
        None => current.performed_by,
        Some(None) => None,
        Some(Some(user_id)) if Some(user_id) != current.performed_by => {
            if let Err(response) = check_performer(&state, user_id).await {
                return response;
            }
            Some(user_id)
        }
        Some(Some(user_id)) => Some(user_id),
    };
    let (provider_id, supplier_name_for_invoice) = match body.provider_id {
        None => (current.provider_id, None),
        Some(_) if !current.pass_through => {
            return unprocessable("Only a Kostenübernahme links to a provider");
        }
        Some(None) if current.provider_id.is_some() => {
            let what = description
                .strip_prefix(KOSTENUEBERNAHME_PREFIX)
                .unwrap_or(&description);
            (None, Some(what.chars().take(500).collect::<String>()))
        }
        Some(None) => (None, None),
        Some(Some(pid)) if Some(pid) != current.provider_id => {
            let name = match load_provider_name(&state, pid).await {
                Ok(name) => name,
                Err(response) => return response,
            };
            (Some(pid), Some(name))
        }
        Some(Some(pid)) => (Some(pid), None),
    };
    let patient_billable = body.patient_billable.unwrap_or(current.patient_billable);
    let not_billable_reason = if patient_billable {
        None
    } else {
        match &body.not_billable_reason {
            None => current.not_billable_reason.clone(),
            Some(raw) => match note_input(raw.as_deref(), "not_billable_reason") {
                Ok(value) => value,
                Err(message) => return unprocessable(&message),
            },
        }
    };

    if current.pass_through
        && provider_id.is_some()
        && current.provider_id.is_some()
        && provider_id != current.provider_id
    {
        let settled = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1 FROM external_invoices
                   WHERE order_leistung_id = $1
                     AND status NOT IN ('expected', 'received', 'cancelled')
               )"#,
        )
        .bind(line_id)
        .fetch_one(&mut *tx)
        .await;
        match settled {
            Ok(false) => {}
            Ok(true) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    OUTLAY_SUPPLIER_INVOICE_SETTLED,
                    "The supplier invoice of this outlay is already approved or paid: change its provider there first",
                );
            }
            Err(error) => return failed(error, "check Kostenübernahme supplier invoice"),
        }
        if let Err(error) = sqlx::query(
            r#"UPDATE external_invoices
               SET provider_id = NULL
               WHERE order_leistung_id = $1 AND provider_id IS NOT NULL"#,
        )
        .bind(line_id)
        .execute(&mut *tx)
        .await
        {
            return failed(error, "detach Kostenübernahme supplier invoice provider");
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE order_leistungen
           SET service_date = $2, service_date_to = $3, quantity = $4, unit_price = $5,
               discount_percent = $6, invoice_note = $7, outlay_kind = $8,
               patient_billable = $9, not_billable_reason = $10, description = $11,
               performed_by = $12, provider_id = $13, external_document_id = $14
           WHERE id = $1"#,
    )
    .bind(line_id)
    .bind(service_date)
    .bind(service_date_to)
    .bind(quantity)
    .bind(unit_price)
    .bind(discount)
    .bind(invoice_note.as_deref())
    .bind(outlay_kind.as_deref())
    .bind(patient_billable)
    .bind(not_billable_reason.as_deref())
    .bind(&description)
    .bind(performed_by)
    .bind(provider_id)
    .bind(document_id)
    .execute(&mut *tx)
    .await
    {
        return failed(error, "update basket item");
    }
    if current.pass_through
        && service_date != current.service_date
        && let Err(error) = sqlx::query(
            r#"UPDATE external_invoices
               SET invoice_date = $2
               WHERE order_leistung_id = $1
                 AND status IN ('expected', 'received')
                 AND invoice_date IS NOT DISTINCT FROM $3"#,
        )
        .bind(line_id)
        .bind(service_date)
        .bind(current.service_date)
        .execute(&mut *tx)
        .await
    {
        return failed(error, "move the Kostenübernahme supplier invoice date");
    }
    if current.pass_through && document_id != current.document_id {
        let externals = match sqlx::query_as::<_, (Uuid, String, Option<Uuid>)>(
            r#"SELECT id, status, source_document_id
               FROM external_invoices
               WHERE order_leistung_id = $1 AND status <> 'cancelled'
               FOR UPDATE"#,
        )
        .bind(line_id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                return failed(error, "load Kostenübernahme supplier invoice for receipt");
            }
        };
        for (external_id, status, existing_document_id) in externals {
            if !can_sync_outlay_supplier_receipt(&status, existing_document_id, document_id) {
                return coded_err(
                    StatusCode::CONFLICT,
                    OUTLAY_SUPPLIER_INVOICE_SETTLED,
                    "The supplier invoice of this outlay is already approved or paid: its receipt can no longer be replaced here",
                );
            }
            if existing_document_id == document_id {
                continue;
            }
            let moved = sqlx::query(
                r#"UPDATE external_invoices
                   SET source_document_id = $2
                   WHERE id = $1
                     AND status <> 'cancelled'
                     AND (status IN ('expected', 'received') OR source_document_id IS NULL)"#,
            )
            .bind(external_id)
            .bind(document_id)
            .execute(&mut *tx)
            .await;
            match moved {
                Ok(result) if result.rows_affected() == 1 => {}
                Ok(_) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        OUTLAY_SUPPLIER_INVOICE_SETTLED,
                        "The supplier invoice of this outlay is already approved or paid: its receipt can no longer be replaced here",
                    );
                }
                Err(error) => {
                    if error
                        .as_database_error()
                        .is_some_and(|error| error.is_unique_violation())
                    {
                        return err(
                            StatusCode::CONFLICT,
                            "This invoice number or source document has already been imported",
                        );
                    }
                    return failed(error, "attach the Kostenübernahme receipt");
                }
            }
        }
    }
    if current.pass_through
        && (unit_price != current.unit_price || provider_id != current.provider_id)
    {
        let open = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT id FROM external_invoices
               WHERE order_leistung_id = $1 AND status <> 'cancelled'"#,
        )
        .bind(line_id)
        .fetch_all(&mut *tx)
        .await;
        let ids = match open {
            Ok(ids) => ids,
            Err(error) => return failed(error, "load Kostenübernahme supplier invoice"),
        };
        for external_id in ids {
            let updated = sqlx::query(
                r#"UPDATE external_invoices
                   SET amount_net = $2, amount_vat = 0, amount_gross = $2,
                       provider_id = $3,
                       supplier_name = COALESCE($4, supplier_name)
                   WHERE id = $1 AND status IN ('expected', 'received')"#,
            )
            .bind(external_id)
            .bind(unit_price)
            .bind(provider_id)
            .bind(supplier_name_for_invoice.as_deref())
            .execute(&mut *tx)
            .await;
            match updated {
                Ok(result) if result.rows_affected() == 1 => {}
                Ok(_) => {
                    return coded_err(
                        StatusCode::CONFLICT,
                        OUTLAY_SUPPLIER_INVOICE_SETTLED,
                        "The supplier invoice of this outlay is already approved or paid: change its amount there first",
                    );
                }
                Err(error) => return failed(error, "update Kostenübernahme supplier invoice"),
            }
            match gmed_mod_invoices::invoices::sync_external_invoice_accounting_entries_tx(
                &mut tx,
                external_id,
                Some(auth.user_id),
            )
            .await
            {
                Ok(None) => {}
                Ok(Some(available)) => {
                    return gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance(available);
                }
                Err(error) => return failed(error, "sync Kostenübernahme supplier invoice ledger"),
            }
        }
    }
    if let Err(error) = super::sync_order_total_estimated(&mut tx, order_id).await {
        return failed(error, "sync order total after a basket edit");
    }
    if let Err(error) = client_terms::keep_signature_for_actual(
        &mut tx,
        order_id,
        &terms_before,
        Some(auth.user_id),
        line_id,
        "keep_order_client_signature_on_basket_item",
    )
    .await
    {
        return failed(error, "keep the order signature for a basket edit");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "update_order_basket_item",
            Some(auth.user_id),
            "order_leistung",
            Some(line_id),
            json!({
                "order_id": order_id,
                "previous": {
                    "service_date": current.service_date.map(|day| day.to_string()),
                    "service_date_to": current.service_date_to.map(|day| day.to_string()),
                    "quantity": current.quantity.to_string(),
                    "unit_price": current.unit_price.to_string(),
                    "discount_percent": current.discount.to_string(),
                    "invoice_note": current.invoice_note,
                    "outlay_kind": current.outlay_kind,
                    "patient_billable": current.patient_billable,
                    "not_billable_reason": current.not_billable_reason,
                    "description": current.description,
                    "performed_by": current.performed_by,
                    "provider_id": current.provider_id,
                    "document_id": current.document_id,
                },
                "service_date": service_date.map(|day| day.to_string()),
                "service_date_to": service_date_to.map(|day| day.to_string()),
                "quantity": quantity.to_string(),
                "unit_price": unit_price.to_string(),
                "discount_percent": discount.to_string(),
                "invoice_note": invoice_note,
                "outlay_kind": outlay_kind,
                "patient_billable": patient_billable,
                "not_billable_reason": not_billable_reason,
                "description": description,
                "performed_by": performed_by,
                "provider_id": provider_id,
                "document_id": document_id,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit basket edit");
    }
    if let Err(error) = tx.commit().await {
        return failed(error, "commit basket edit");
    }
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.updated",
        order_id,
        json!({ "action": "update_order_basket_item", "leistung_id": line_id }),
    )
    .await;
    Json(json!({ "id": line_id, "signature_reset": false })).into_response()
}

pub(super) async fn delete_basket_item<D: super::OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, line_id)): Path<(Uuid, Uuid)>,
    body: Option<Json<DeleteBasketItemRequest>>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    let reason = body
        .as_ref()
        .and_then(|Json(body)| body.reason.as_deref())
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .unwrap_or("Aus dem Leistungskorb entfernt")
        .to_string();
    if !gmed_mod_invoices::invoices::service_reversal::is_valid_reason(&reason) {
        return unprocessable("A cancellation reason of 3 to 1000 characters is required");
    }
    if let Err(response) = writable_order(&state, &auth, order_id, &deps).await {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin basket delete"),
    };
    let terms_before = match client_terms::lock_before(&mut tx, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock order terms for a basket delete"),
    };
    let current = match lock_line(&mut tx, order_id, line_id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    if let Err(response) = ensure_open(&current) {
        return response;
    }
    if !current.basket_item {
        return err(
            StatusCode::CONFLICT,
            "Only an item added through the basket is removed here; cancel other services in the order services",
        );
    }
    let externals = match sqlx::query(
        r#"SELECT id, status FROM external_invoices
           WHERE order_leistung_id = $1 AND status <> 'cancelled'
           FOR UPDATE"#,
    )
    .bind(line_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(error, "load basket supplier invoices"),
    };
    let mut cancelled_external = Vec::new();
    for row in externals {
        let external_id: Uuid = row.try_get("id").unwrap_or_default();
        let status: String = row.try_get("status").unwrap_or_default();
        if status == "paid" {
            return coded_err(
                StatusCode::CONFLICT,
                OUTLAY_SUPPLIER_INVOICE_SETTLED,
                "The supplier invoice of this outlay is paid: reverse the payment first",
            );
        }
        match super::external_invoice_active_allocation_count(&mut *tx, external_id).await {
            Ok(0) => {}
            Ok(_) => {
                return err(
                    StatusCode::CONFLICT,
                    super::EXTERNAL_INVOICE_ALLOCATIONS_BLOCK_CANCELLATION,
                );
            }
            Err(error) => return failed(error, "count basket supplier invoice allocations"),
        }
        if let Err(error) =
            sqlx::query("UPDATE external_invoices SET status = 'cancelled' WHERE id = $1")
                .bind(external_id)
                .execute(&mut *tx)
                .await
        {
            tracing::warn!(error = %error, %external_id, "cancel basket supplier invoice");
            return coded_err(
                StatusCode::CONFLICT,
                OUTLAY_SUPPLIER_INVOICE_SETTLED,
                "The supplier invoice of this outlay has payments: reverse them first",
            );
        }
        match gmed_mod_invoices::invoices::sync_external_invoice_accounting_entries_tx(
            &mut tx,
            external_id,
            Some(auth.user_id),
        )
        .await
        {
            Ok(None) => {}
            Ok(Some(available)) => {
                return gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance(available);
            }
            Err(error) => return failed(error, "sync cancelled basket supplier invoice"),
        }
        cancelled_external.push(external_id);
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = $3
           WHERE id = $1"#,
    )
    .bind(line_id)
    .bind(auth.user_id)
    .bind(&reason)
    .execute(&mut *tx)
    .await
    {
        return failed(error, "cancel basket item");
    }
    if let Err(error) = super::sync_order_total_estimated(&mut tx, order_id).await {
        return failed(error, "sync order total after a basket delete");
    }
    if let Err(error) = client_terms::keep_signature_for_actual(
        &mut tx,
        order_id,
        &terms_before,
        Some(auth.user_id),
        line_id,
        "keep_order_client_signature_on_basket_item",
    )
    .await
    {
        return failed(error, "keep the order signature for a basket delete");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "cancel_order_basket_item",
            Some(auth.user_id),
            "order_leistung",
            Some(line_id),
            json!({
                "order_id": order_id,
                "previous_status": current.status,
                "reason": reason,
                "cancelled_external_invoice_ids": cancelled_external,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit basket delete");
    }
    if let Err(error) = tx.commit().await {
        return failed(error, "commit basket delete");
    }
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.updated",
        order_id,
        json!({ "action": "cancel_order_basket_item", "leistung_id": line_id }),
    )
    .await;
    Json(json!({ "id": line_id, "status": "cancelled" })).into_response()
}

pub(super) async fn split_basket_item<D: super::OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, line_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<SplitBasketItemRequest>, JsonRejection>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    let body = match gmed_mod_finance_ops::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let billed = match quantity_input(Some(&body.quantity), "quantity") {
        Ok(Some(value)) if value > Decimal::ZERO => value.round_commercial(4),
        Ok(_) => return unprocessable("The billed quantity must be greater than zero"),
        Err(message) => return unprocessable(&message),
    };
    let remainder_billable = match body.remainder.as_deref().map(str::trim) {
        None | Some("") | Some("open") => true,
        Some("not_billable") => false,
        Some(_) => return unprocessable("remainder must be open or not_billable"),
    };
    let reason = if remainder_billable {
        None
    } else {
        match note_input(body.not_billable_reason.as_deref(), "not_billable_reason") {
            Ok(value) => value,
            Err(message) => return unprocessable(&message),
        }
    };
    if let Err(response) = writable_order(&state, &auth, order_id, &deps).await {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin basket split"),
    };
    let terms_before = match client_terms::lock_before(&mut tx, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock order terms for a basket split"),
    };
    let current = match lock_line(&mut tx, order_id, line_id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    if let Err(response) = ensure_open(&current) {
        return response;
    }
    if !current.patient_billable {
        return err(
            StatusCode::CONFLICT,
            "The item is recorded as not billed to the patient",
        );
    }
    if current.pass_through {
        return unprocessable("A Kostenübernahme is billed at its amount, not in parts");
    }
    if let Err(response) = check_whole_piece_quantity(current.unit_label.as_deref(), billed) {
        return response;
    }
    if billed > current.quantity {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            BASKET_QUANTITY_ABOVE_DELIVERED,
            "The billed quantity is above the delivered quantity",
        );
    }
    if billed == current.quantity {
        return Json(json!({ "id": line_id, "remainder_id": null })).into_response();
    }
    let rest = current.quantity - billed;
    if let Err(error) = sqlx::query("UPDATE order_leistungen SET quantity = $2 WHERE id = $1")
        .bind(line_id)
        .bind(billed)
        .execute(&mut *tx)
        .await
    {
        return failed(error, "reduce basket item to the billed quantity");
    }
    let remainder = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, agency_service_id, agency_service_price_version_id,
               description, quantity, unit_price, currency, vat_rate, discount_percent,
               is_cost_passthrough, tax_profile_id, vat_source, provider_id, doctor_id, notes,
               status, delivered_at, approved_at, approved_by,
               service_date, service_date_to, invoice_note, basket_added_by, basket_added_at,
               performed_by, patient_billable, not_billable_reason, split_from_leistung_id
           )
           SELECT parent.order_id, parent.patient_id, parent.agency_service_id,
                  parent.agency_service_price_version_id, parent.description, $2,
                  parent.unit_price, parent.currency, parent.vat_rate, parent.discount_percent,
                  false, parent.tax_profile_id, parent.vat_source, parent.provider_id,
                  parent.doctor_id, parent.notes,
                  parent.status, COALESCE(parent.delivered_at, now()), parent.approved_at,
                  parent.approved_by,
                  COALESCE(
                      parent.service_date,
                      (SELECT visit.date FROM interpreter_reports report
                         JOIN appointments visit ON visit.id = report.appointment_id
                        WHERE report.id = parent.source_interpreter_report_id),
                      (SELECT visit.date FROM appointments visit
                        WHERE visit.id = parent.source_medical_appointment_id),
                      (parent.delivered_at AT TIME ZONE 'Europe/Berlin')::date
                  ),
                  parent.service_date_to, parent.invoice_note, parent.basket_added_by,
                  parent.basket_added_at, parent.performed_by, $3, $4,
                  COALESCE(parent.split_from_leistung_id, parent.id)
           FROM order_leistungen parent
           WHERE parent.id = $1
           RETURNING id"#,
    )
    .bind(line_id)
    .bind(rest)
    .bind(remainder_billable)
    .bind(reason.as_deref())
    .fetch_one(&mut *tx)
    .await;
    let remainder_id = match remainder {
        Ok(id) => id,
        Err(error) => return failed(error, "insert the rest of a split basket item"),
    };
    if let Err(error) = super::sync_order_total_estimated(&mut tx, order_id).await {
        return failed(error, "sync order total after a basket split");
    }
    if let Err(error) = client_terms::keep_signature_for_actual(
        &mut tx,
        order_id,
        &terms_before,
        Some(auth.user_id),
        line_id,
        "keep_order_client_signature_on_basket_item",
    )
    .await
    {
        return failed(error, "keep the order signature for a basket split");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "split_order_basket_item",
            Some(auth.user_id),
            "order_leistung",
            Some(line_id),
            json!({
                "order_id": order_id,
                "previous_quantity": current.quantity.to_string(),
                "billed_quantity": billed.to_string(),
                "remainder_id": remainder_id,
                "remainder_quantity": rest.to_string(),
                "remainder_patient_billable": remainder_billable,
                "remainder_not_billable_reason": reason,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit basket split");
    }
    if let Err(error) = tx.commit().await {
        return failed(error, "commit basket split");
    }
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.updated",
        order_id,
        json!({ "action": "split_order_basket_item", "leistung_id": line_id }),
    )
    .await;
    Json(json!({ "id": line_id, "remainder_id": remainder_id })).into_response()
}
