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
    AMOUNT_OUT_OF_RANGE, KIND_KOSTENUEBERNAHME, KIND_SERVICE, KOSTENUEBERNAHME_PREFIX,
    OUTLAY_SUBCONTRACTOR, check_performer, check_whole_piece_quantity, decimal_input,
    double_option, failed, load_provider_name, maximum_amount, note_input, outlay_kind_input,
    parse_day, period, quantity_input, require_basket_role, unprocessable, writable_order,
};
use super::basket_documents::check_document;
use super::{client_terms, coded_err, err, line_tax};
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::CommercialRounding;

#[derive(Deserialize)]
pub(super) struct CreateBasketItemRequest {
    #[serde(default)]
    request_id: Option<Uuid>,
    kind: String,
    #[serde(default)]
    agency_service_id: Option<Uuid>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    quantity: Option<Value>,
    #[serde(default)]
    unit_price: Option<Value>,
    #[serde(default)]
    service_date: Option<String>,
    #[serde(default)]
    service_date_to: Option<String>,
    #[serde(default)]
    amount_gross: Option<Value>,
    #[serde(default)]
    paid_on: Option<String>,
    #[serde(default)]
    outlay_kind: Option<String>,
    #[serde(default)]
    document_id: Option<Uuid>,
    #[serde(default)]
    supplier_name: Option<String>,
    #[serde(default)]
    provider_id: Option<Uuid>,
    #[serde(default)]
    external_invoice_number: Option<String>,
    #[serde(default)]
    invoice_date: Option<String>,
    #[serde(default)]
    invoice_note: Option<String>,
    #[serde(default)]
    patient_billable: Option<bool>,
    #[serde(default)]
    not_billable_reason: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    performed_by: Option<Option<Uuid>>,
}

async fn existing_request(
    state: &AppState,
    order_id: Uuid,
    reference: &str,
) -> Result<Option<Value>, axum::response::Response> {
    sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        r#"SELECT line.id,
                  (SELECT external.id FROM external_invoices external
                    WHERE external.order_leistung_id = line.id AND external.status <> 'cancelled'
                    ORDER BY external.created_at LIMIT 1)
           FROM order_leistungen line
           WHERE line.order_id = $1 AND line.client_reference = $2"#,
    )
    .bind(order_id)
    .bind(reference)
    .fetch_optional(&state.db)
    .await
    .map(|found| {
        found.map(|(id, external_invoice_id)| {
            json!({ "id": id, "external_invoice_id": external_invoice_id, "duplicate": true })
        })
    })
    .map_err(|error| failed(error, "check basket request id"))
}

struct CatalogPrice {
    price_version_id: Option<Uuid>,
    unit_price: Decimal,
    vat_rate: Decimal,
    tax_profile_id: Option<Uuid>,
    name: String,
    unit_label: String,
    currency: String,
}

async fn catalog_price(
    state: &AppState,
    agency_service_id: Uuid,
    day: NaiveDate,
) -> Result<Option<CatalogPrice>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT price.id AS price_version_id,
                  COALESCE(price.unit_price, catalog.unit_price) AS unit_price,
                  UPPER(COALESCE(price.currency, catalog.currency)) AS currency,
                  COALESCE(price.vat_rate, catalog.vat_rate) AS vat_rate,
                  catalog.tax_profile_id,
                  catalog.service_name,
                  catalog.unit_label
           FROM agency_service_catalog catalog
           LEFT JOIN LATERAL (
               SELECT version.id, version.unit_price, version.currency, version.vat_rate
               FROM agency_service_price_versions version
               WHERE version.agency_service_id = catalog.id
                 AND version.valid_from <= $2
                 AND (version.valid_to IS NULL OR version.valid_to >= $2)
               ORDER BY version.valid_from DESC, version.created_at DESC
               LIMIT 1
           ) price ON true
           WHERE catalog.id = $1
             AND catalog.is_active"#,
    )
    .bind(agency_service_id)
    .bind(day)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.map(|row| CatalogPrice {
        price_version_id: row
            .try_get::<Option<Uuid>, _>("price_version_id")
            .unwrap_or_default(),
        unit_price: row.try_get::<Decimal, _>("unit_price").unwrap_or_default(),
        vat_rate: row.try_get::<Decimal, _>("vat_rate").unwrap_or_default(),
        tax_profile_id: row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .unwrap_or_default(),
        name: row.try_get::<String, _>("service_name").unwrap_or_default(),
        unit_label: row.try_get::<String, _>("unit_label").unwrap_or_default(),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
    }))
}

pub(super) async fn create_basket_item<D: super::OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    body: Result<Json<CreateBasketItemRequest>, JsonRejection>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    let body = match gmed_mod_finance_ops::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let (patient_id, order_currency) = match writable_order(&state, &auth, order_id, &deps).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reference = body.request_id.map(|id| format!("basket:{id}"));
    if let Some(reference) = reference.as_deref() {
        match existing_request(&state, order_id, reference).await {
            Ok(Some(existing)) => return (StatusCode::OK, Json(existing)).into_response(),
            Ok(None) => {}
            Err(response) => return response,
        }
    }
    let today = gmed_doc_engine::app_time::today();
    let invoice_note = match note_input(body.invoice_note.as_deref(), "invoice_note") {
        Ok(value) => value,
        Err(message) => return unprocessable(&message),
    };
    let patient_billable = body.patient_billable.unwrap_or(true);
    let not_billable_reason = if patient_billable {
        None
    } else {
        match note_input(body.not_billable_reason.as_deref(), "not_billable_reason") {
            Ok(value) => value,
            Err(message) => return unprocessable(&message),
        }
    };

    let item = match body.kind.trim() {
        KIND_SERVICE => match service_item(&state, &body, today, &order_currency).await {
            Ok(item) => item,
            Err(response) => return response,
        },
        KIND_KOSTENUEBERNAHME => match outlay_item(&state, &body, today).await {
            Ok(item) => item,
            Err(response) => return response,
        },
        _ => return unprocessable("kind must be service or kostenuebernahme"),
    };
    if let Some(document_id) = item.document_id
        && let Err(response) = check_document(
            &state,
            &auth,
            document_id,
            patient_id,
            order_id,
            None,
            &deps,
        )
        .await
    {
        return response;
    }
    let performed_by = match body.performed_by {
        None => Some(auth.user_id),
        Some(chosen) => chosen,
    };
    if let Some(Some(chosen)) = body.performed_by
        && let Err(response) = check_performer(&state, chosen).await
    {
        return response;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin basket item"),
    };
    let terms_before = match client_terms::lock_before(&mut tx, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock order terms for a basket item"),
    };
    let profile = match line_tax::resolve(
        &mut tx,
        None,
        item.pass_through,
        item.catalog_tax_profile_id,
        item.vat_rate,
    )
    .await
    {
        Ok(Ok(profile)) => profile,
        Ok(Err(message)) => return unprocessable(message),
        Err(error) => return failed(error, "resolve the tax profile of a basket item"),
    };
    let (tax_profile_id, vat_source, vat_rate) = match profile {
        Some(profile) => (Some(profile.id), "tax_profile", profile.vat_rate),
        None if item.pass_through => (None, "manual", Decimal::ZERO),
        None if item.agency_service_id.is_some() => (None, "catalog", item.vat_rate),
        None => (None, "manual", item.vat_rate),
    };
    let inserted = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, agency_service_id, agency_service_price_version_id,
               description, quantity, unit_price, currency, vat_rate,
               is_cost_passthrough, tax_profile_id, vat_source, external_document_id,
               client_reference, status, delivered_at, service_date, service_date_to,
               invoice_note, basket_added_by, basket_added_at, outlay_kind,
               patient_billable, not_billable_reason, performed_by, provider_id
           ) VALUES (
               $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
               'delivered', now(), $15, $16, $17, $18, now(), $19, $20, $21, $22, $23
           )
           ON CONFLICT (order_id, client_reference) DO NOTHING
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(item.agency_service_id)
    .bind(item.price_version_id)
    .bind(&item.description)
    .bind(item.quantity)
    .bind(item.unit_price)
    .bind(&order_currency)
    .bind(vat_rate)
    .bind(item.pass_through)
    .bind(tax_profile_id)
    .bind(vat_source)
    .bind(item.document_id)
    .bind(reference.as_deref())
    .bind(item.service_date)
    .bind(item.service_date_to)
    .bind(invoice_note.as_deref())
    .bind(auth.user_id)
    .bind(item.outlay_kind)
    .bind(patient_billable)
    .bind(not_billable_reason.as_deref())
    .bind(performed_by)
    .bind(item.provider_id)
    .fetch_optional(&mut *tx)
    .await;
    let line_id = match inserted {
        Ok(Some(id)) => id,
        Ok(None) => {
            drop(tx);
            let existing = match reference.as_deref() {
                Some(reference) => existing_request(&state, order_id, reference)
                    .await
                    .ok()
                    .flatten(),
                None => None,
            };
            return (
                StatusCode::OK,
                Json(existing.unwrap_or_else(|| json!({ "id": null, "duplicate": true }))),
            )
                .into_response();
        }
        Err(error) => return failed(error, "insert basket item"),
    };

    let mut external_invoice_id = None;
    if item.pass_through {
        match insert_outlay_supplier_invoice(
            &mut tx,
            &auth,
            order_id,
            patient_id,
            line_id,
            &item,
            &order_currency,
        )
        .await
        {
            Ok(id) => external_invoice_id = Some(id),
            Err(response) => return response,
        }
    }
    if let Err(error) = super::sync_order_total_estimated(&mut tx, order_id).await {
        return failed(error, "sync order total for a basket item");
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
        return failed(error, "keep the order signature for a basket item");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "add_order_basket_item",
            Some(auth.user_id),
            "order_leistung",
            Some(line_id),
            json!({
                "order_id": order_id,
                "kind": if item.pass_through { KIND_KOSTENUEBERNAHME } else { KIND_SERVICE },
                "description": &item.description,
                "agency_service_id": item.agency_service_id,
                "quantity": item.quantity.to_string(),
                "unit_price": item.unit_price.to_string(),
                "vat_rate": vat_rate.to_string(),
                "service_date": item.service_date.map(|day| day.to_string()),
                "service_date_to": item.service_date_to.map(|day| day.to_string()),
                "outlay_kind": item.outlay_kind,
                "patient_billable": patient_billable,
                "performed_by": performed_by,
                "document_id": item.document_id,
                "provider_id": item.provider_id,
                "external_invoice_id": external_invoice_id,
            }),
        ),
    )
    .await
    {
        return failed(error, "audit basket item");
    }
    if let Err(error) = tx.commit().await {
        if let Some(response) =
            gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance_response(
                &error,
            )
        {
            return response;
        }
        if error
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation())
        {
            return err(
                StatusCode::CONFLICT,
                "This invoice number or source document has already been imported",
            );
        }
        return failed(error, "commit basket item");
    }
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_added",
        order_id,
        json!({
            "leistung_id": line_id,
            "description": &item.description,
            "is_cost_passthrough": item.pass_through,
            "basket": true,
        }),
    )
    .await;
    (
        StatusCode::CREATED,
        Json(json!({
            "id": line_id,
            "external_invoice_id": external_invoice_id,
            "signature_reset": false,
        })),
    )
        .into_response()
}

struct NewItem {
    pass_through: bool,
    agency_service_id: Option<Uuid>,
    price_version_id: Option<Uuid>,
    catalog_tax_profile_id: Option<Uuid>,
    description: String,
    quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
    service_date: Option<NaiveDate>,
    service_date_to: Option<NaiveDate>,
    outlay_kind: Option<&'static str>,
    document_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    supplier_name: Option<String>,
    external_invoice_number: Option<String>,
    invoice_date: Option<NaiveDate>,
}

async fn service_item(
    state: &AppState,
    body: &CreateBasketItemRequest,
    today: NaiveDate,
    order_currency: &str,
) -> Result<NewItem, axum::response::Response> {
    let Some(agency_service_id) = body.agency_service_id else {
        return Err(unprocessable("Choose the catalogue service"));
    };
    if body.amount_gross.is_some() || body.outlay_kind.is_some() || body.provider_id.is_some() {
        return Err(unprocessable(
            "A service takes quantity and unit price, not an outlay amount or provider",
        ));
    }
    let day =
        parse_day(body.service_date.as_deref(), "service_date").map_err(|m| unprocessable(&m))?;
    let until = parse_day(body.service_date_to.as_deref(), "service_date_to")
        .map_err(|m| unprocessable(&m))?;
    let (service_date, service_date_to) = period(day, until, today).map_err(unprocessable)?;
    let quantity = quantity_input(body.quantity.as_ref(), "quantity")
        .map_err(|m| unprocessable(&m))?
        .unwrap_or(Decimal::ONE)
        .round_commercial(4);
    if quantity <= Decimal::ZERO || quantity > Decimal::new(1_000_000, 0) {
        return Err(unprocessable("Service quantity must be greater than zero"));
    }
    let catalog = match catalog_price(state, agency_service_id, service_date).await {
        Ok(Some(catalog)) => catalog,
        Ok(None) => {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "agency_service_no_active_price",
                "The catalogue service is not active",
            ));
        }
        Err(error) => return Err(failed(error, "price a basket service")),
    };
    if catalog.currency != order_currency {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "agency_service_currency_mismatch",
            "Agency service currency must match order currency",
        ));
    }
    check_whole_piece_quantity(Some(&catalog.unit_label), quantity)?;
    let unit_price = decimal_input(body.unit_price.as_ref(), "unit price")
        .map_err(|m| unprocessable(&m))?
        .unwrap_or(catalog.unit_price)
        .round_cents();
    if unit_price > maximum_amount() || quantity * unit_price > maximum_amount() {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            AMOUNT_OUT_OF_RANGE,
            "Service quantity or price is outside the supported amount range",
        ));
    }
    let description = body
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| catalog.name.trim().to_string());
    if description.is_empty() || description.chars().count() > 500 {
        return Err(unprocessable("Service description is required"));
    }
    Ok(NewItem {
        pass_through: false,
        agency_service_id: Some(agency_service_id),
        price_version_id: catalog.price_version_id,
        catalog_tax_profile_id: catalog.tax_profile_id,
        description,
        quantity,
        unit_price,
        vat_rate: catalog.vat_rate.round_commercial(2),
        service_date: Some(service_date),
        service_date_to,
        outlay_kind: None,
        document_id: None,
        provider_id: None,
        supplier_name: None,
        external_invoice_number: None,
        invoice_date: None,
    })
}

async fn outlay_item(
    state: &AppState,
    body: &CreateBasketItemRequest,
    today: NaiveDate,
) -> Result<NewItem, axum::response::Response> {
    if body.agency_service_id.is_some() || body.unit_price.is_some() {
        return Err(unprocessable(
            "A Kostenübernahme has an individual amount, no catalogue price",
        ));
    }
    let what = body
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| unprocessable("Describe the paid invoice"))?;
    if what.chars().count() > 400 {
        return Err(unprocessable("The description is too long"));
    }
    let Some(outlay_kind) =
        outlay_kind_input(body.outlay_kind.as_deref()).map_err(unprocessable)?
    else {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outlay_kind_required",
            "Choose whether the patient's invoice or a subcontractor's invoice was paid",
        ));
    };
    let amount = decimal_input(body.amount_gross.as_ref(), "amount")
        .map_err(|m| unprocessable(&m))?
        .map(|amount| amount.round_cents())
        .filter(|amount| *amount > Decimal::ZERO)
        .ok_or_else(|| unprocessable("The amount must be greater than zero"))?;
    if amount > maximum_amount() {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            AMOUNT_OUT_OF_RANGE,
            "The amount is outside the supported range",
        ));
    }
    let paid_on = parse_day(body.paid_on.as_deref(), "paid_on").map_err(|m| unprocessable(&m))?;
    if paid_on.is_some_and(|day| day > today) {
        return Err(unprocessable("The payment date cannot lie in the future"));
    }
    let invoice_date =
        parse_day(body.invoice_date.as_deref(), "invoice_date").map_err(|m| unprocessable(&m))?;
    if invoice_date.is_some_and(|day| day > today) {
        return Err(unprocessable("The invoice date cannot lie in the future"));
    }
    let text =
        |value: &Option<String>, max: usize| -> Result<Option<String>, axum::response::Response> {
            match value
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
            {
                None => Ok(None),
                Some(text) if text.chars().count() > max => {
                    Err(unprocessable("A text field is too long"))
                }
                Some(text) => Ok(Some(text.to_string())),
            }
        };
    let mut supplier_name = text(&body.supplier_name, 500)?;
    if let Some(provider_id) = body.provider_id {
        let provider_name = load_provider_name(state, provider_id).await?;
        if supplier_name.is_none() {
            supplier_name = Some(provider_name);
        }
    }
    Ok(NewItem {
        pass_through: true,
        agency_service_id: None,
        price_version_id: None,
        catalog_tax_profile_id: None,
        description: format!("{KOSTENUEBERNAHME_PREFIX}{what}"),
        quantity: Decimal::ONE,
        unit_price: amount,
        vat_rate: Decimal::ZERO,
        service_date: paid_on,
        service_date_to: None,
        outlay_kind: Some(outlay_kind),
        document_id: body.document_id,
        provider_id: body.provider_id,
        supplier_name,
        external_invoice_number: text(&body.external_invoice_number, 120)?,
        invoice_date,
    })
}

#[allow(clippy::too_many_arguments)]
async fn insert_outlay_supplier_invoice(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Uuid,
    line_id: Uuid,
    item: &NewItem,
    currency: &str,
) -> Result<Uuid, axum::response::Response> {
    let number = item
        .external_invoice_number
        .clone()
        .unwrap_or_else(|| format!("KU-{}", &line_id.simple().to_string()[..12]));
    let what = item
        .description
        .strip_prefix(KOSTENUEBERNAHME_PREFIX)
        .unwrap_or(&item.description)
        .to_string();
    let supplier = item
        .supplier_name
        .clone()
        .unwrap_or_else(|| what.chars().take(500).collect::<String>());
    let invoice_date = item.invoice_date.or_else(|| {
        item.service_date
            .filter(|day| *day <= gmed_doc_engine::app_time::today())
    });
    let id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, order_leistung_id, provider_id,
               external_invoice_number, invoice_date,
               amount_net, amount_vat, amount_gross, currency, status, paid_by,
               service_delivered, notes, received_at, created_by, source_document_id,
               supplier_name
           ) VALUES (
               $1, $2, $3, $4, $5, $6, $7, 0, $7, $8, 'received', 'unpaid',
               true, $9, now(), $10, $11, $12
           )
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(line_id)
    .bind(item.provider_id)
    .bind(&number)
    .bind(invoice_date)
    .bind(item.unit_price)
    .bind(currency)
    .bind(format!(
        "Kostenübernahme ({}): {what}",
        match item.outlay_kind {
            Some(OUTLAY_SUBCONTRACTOR) => "Subunternehmer",
            _ => "Rechnung des Patienten, von GMED bezahlt",
        }
    ))
    .bind(auth.user_id)
    .bind(item.document_id)
    .bind(supplier)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        if error
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation())
        {
            return err(
                StatusCode::CONFLICT,
                "This invoice number or source document has already been imported",
            );
        }
        failed(error, "insert Kostenübernahme supplier invoice")
    })?;
    match gmed_mod_invoices::invoices::sync_external_invoice_accounting_entries_tx(
        tx,
        id,
        Some(auth.user_id),
    )
    .await
    {
        Ok(None) => {}
        Ok(Some(available)) => {
            return Err(
                gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance(
                    available,
                ),
            );
        }
        Err(error) => {
            return Err(failed(
                error,
                "sync Kostenübernahme supplier invoice ledger",
            ));
        }
    }
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "create_external_invoice",
            Some(auth.user_id),
            "order",
            Some(order_id),
            json!({
                "external_invoice_id": id,
                "external_invoice_number": number,
                "order_leistung_id": line_id,
                "provider_id": item.provider_id,
                "source_document_id": item.document_id,
                "status": "received",
                "paid_by": "unpaid",
                "service_delivered": true,
                "amount_gross": item.unit_price.to_string(),
                "origin": "order_basket",
            }),
        ),
    )
    .await
    .map_err(|error| failed(error, "audit Kostenübernahme supplier invoice"))?;
    Ok(id)
}
