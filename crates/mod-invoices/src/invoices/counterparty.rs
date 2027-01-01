use std::collections::HashMap;

use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::{
    InvoiceCreationSnapshot, InvoicesDeps, JsonBody, MoneyInput, can_manage_invoice_finance,
    compute_invoice_line_parts, decimal_to_string, document_terms, ensure_invoice_access,
    ensure_patient_access, err, line_comments, load_invoice_detail, normalize_optional,
    parse_optional_date, payer, read_json_body, write_invoice_audit_tx,
};
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
use gmed_shared::money::{self, CommercialRounding};

pub(super) const COUNTERPARTY_LINE_SOURCE: &str = "counterparty_manual";

const VALID_ENTITY_TYPES: &[&str] = &[
    "provider",
    "provider_doctor",
    "provider_staff",
    "lead",
    "interpreter",
    "insurance_provider",
    "patient",
    "custom",
];

const VALID_LANGUAGES: &[&str] = &["de", "en", "ru"];

#[derive(Debug, Deserialize)]
pub(super) struct CounterpartyLineItemInput {
    pub description: String,
    pub service_date: Option<String>,
    pub quantity: Option<MoneyInput>,
    pub unit: Option<String>,
    #[serde(alias = "unit_price")]
    pub unit_price_net: MoneyInput,
    pub tax_profile_id: Option<Uuid>,
    pub vat_rate: Option<MoneyInput>,
    pub vat_category: Option<String>,
    pub discount_percent: Option<MoneyInput>,
    pub comment: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct CreateCounterpartyInvoiceRequest {
    pub request_id: Option<Uuid>,
    #[serde(alias = "recipient_provider_id")]
    pub provider_id: Option<Uuid>,
    #[serde(alias = "recipient_provider_doctor_id")]
    pub provider_doctor_id: Option<Uuid>,
    pub payer_patient_id: Option<Uuid>,
    #[serde(alias = "recipient_entity_type")]
    pub entity_type: Option<String>,
    #[serde(alias = "recipient_entity_id")]
    pub entity_id: Option<Uuid>,
    #[serde(alias = "payer_contact_name")]
    pub contact_name: Option<String>,
    #[serde(alias = "payer_contact_email")]
    pub contact_email: Option<String>,
    #[serde(alias = "payer_contact_phone")]
    pub contact_phone: Option<String>,
    #[serde(alias = "payer_contact_is_organisation")]
    pub contact_is_organisation: Option<bool>,
    #[serde(alias = "payer_address_supplement")]
    pub address_supplement: Option<String>,
    #[serde(alias = "payer_address_street")]
    pub address_street: Option<String>,
    #[serde(alias = "payer_address_zip")]
    pub address_zip: Option<String>,
    #[serde(alias = "payer_address_city")]
    pub address_city: Option<String>,
    #[serde(alias = "payer_address_country")]
    pub address_country: Option<String>,
    #[serde(alias = "payer_vat_id")]
    pub vat_id: Option<String>,
    #[serde(alias = "payer_tax_number")]
    pub tax_number: Option<String>,
    #[serde(alias = "payer_buyer_reference")]
    pub buyer_reference: Option<String>,
    pub currency: Option<String>,
    pub due_date: Option<String>,
    pub service_date_from: Option<String>,
    pub service_date_to: Option<String>,
    pub recipient_language: Option<String>,
    pub notes: Option<String>,
    pub internal_note: Option<String>,
    pub related_order_id: Option<Uuid>,
    /// Money that arrived before the invoice, also before there was an order.
    pub payment_received: Option<document_terms::ReceivedPaymentInput>,
    pub line_items: Vec<CounterpartyLineItemInput>,
}

pub(super) const ZERO_TOTAL_RELEASE: &str = "counterparty_invoice_zero_total";

#[derive(Debug, Deserialize)]
pub(super) struct UpdateRelatedOrderRequest {
    #[serde(deserialize_with = "Option::deserialize")]
    pub related_order_id: Option<Uuid>,
}

async fn related_order_exists(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM orders WHERE id = $1)")
        .bind(order_id)
        .fetch_one(conn)
        .await
}

#[derive(Debug, Deserialize)]
pub(super) struct RecipientDirectoryQuery {
    pub search: Option<String>,
    pub entity_type: Option<String>,
    pub limit: Option<i64>,
}

struct LoadedTaxProfile {
    vat_rate: Decimal,
    vat_category: String,
}

fn normalize_currency(raw: Option<&str>) -> Result<String, &'static str> {
    let code = raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("EUR")
        .to_ascii_uppercase();
    if code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_uppercase()) {
        Ok(code)
    } else {
        Err("Currency must be a three-letter ISO code")
    }
}

pub(super) fn normalize_recipient_language(
    raw: Option<&str>,
) -> Result<Option<String>, &'static str> {
    let Some(value) = normalize_optional(raw) else {
        return Ok(None);
    };
    let lower = value.to_ascii_lowercase();
    if VALID_LANGUAGES.contains(&lower.as_str()) {
        Ok(Some(lower))
    } else {
        Err("recipient_language must be one of de, en, ru")
    }
}

pub(super) fn normalize_entity_type(raw: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(value) = normalize_optional(raw) else {
        return Ok(None);
    };
    let lower = value.to_ascii_lowercase();
    if VALID_ENTITY_TYPES.contains(&lower.as_str()) {
        Ok(Some(lower))
    } else {
        Err("Invalid recipient entity_type")
    }
}

fn normalize_vat_category(raw: Option<&str>, vat_rate: Decimal) -> Result<String, &'static str> {
    if let Some(value) = normalize_optional(raw) {
        let lower = value.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "standard" | "reduced" | "exempt" | "reverse_charge" | "pass_through"
        ) {
            return Ok(lower);
        }
        return Err("Invalid vat_category");
    }
    if vat_rate == Decimal::ZERO {
        Ok("exempt".to_string())
    } else if vat_rate == Decimal::from(7) {
        Ok("reduced".to_string())
    } else {
        Ok("standard".to_string())
    }
}

pub(super) async fn build_counterparty_line_items(
    conn: &mut PgConnection,
    items: &[CounterpartyLineItemInput],
) -> Result<InvoiceCreationSnapshot, axum::response::Response> {
    if items.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "At least one line item is required",
        ));
    }
    if items.len() > 200 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many line items (maximum 200)",
        ));
    }

    let profile_ids: Vec<Uuid> = items
        .iter()
        .filter_map(|item| item.tax_profile_id)
        .collect();
    let mut profiles: HashMap<Uuid, LoadedTaxProfile> = HashMap::new();
    if !profile_ids.is_empty() {
        let rows = sqlx::query(
            r#"SELECT id, vat_rate, vat_category
               FROM tax_profiles
               WHERE id = ANY($1)"#,
        )
        .bind(&profile_ids)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| {
            tracing::error!(%error, "load tax profiles for counterparty invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load tax profiles",
            )
        })?;
        for row in rows {
            let id: Uuid = row.try_get("id").unwrap_or_default();
            profiles.insert(
                id,
                LoadedTaxProfile {
                    vat_rate: row.try_get("vat_rate").unwrap_or(Decimal::ZERO),
                    vat_category: row
                        .try_get::<String, _>("vat_category")
                        .unwrap_or_else(|_| "standard".to_string()),
                },
            );
        }
    }

    let mut total_net = Decimal::ZERO;
    let mut total_vat = Decimal::ZERO;
    let mut total_gross = Decimal::ZERO;
    let mut built_lines = Vec::with_capacity(items.len());

    for item in items {
        let description = item.description.trim();
        if description.is_empty() || description.chars().count() > 500 {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Each line item requires a description (1 to 500 characters)",
            ));
        }

        let service_date = match parse_optional_date(item.service_date.as_deref()) {
            Ok(value) => value,
            Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
        };

        let quantity = match item.quantity.as_ref() {
            Some(input) => match input.parse_decimal() {
                Some(value) if value > Decimal::ZERO => value.round_commercial(2),
                _ => {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Line quantity must be greater than zero",
                    ));
                }
            },
            None => Decimal::ONE,
        };

        let unit_price_net = match item.unit_price_net.parse_decimal() {
            Some(value) if value >= Decimal::ZERO => value.round_commercial(2),
            _ => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Line unit price must be zero or positive",
                ));
            }
        };

        let discount_percent = match item.discount_percent.as_ref() {
            Some(input) => match input
                .parse_decimal()
                .and_then(money::valid_discount_percent)
            {
                Some(value) => value,
                None => {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Discount must be between 0 and 100 % with at most two decimals",
                    ));
                }
            },
            None => Decimal::ZERO,
        };

        let (vat_rate, vat_category, is_cost_passthrough, tax_profile_id) =
            if let Some(profile_id) = item.tax_profile_id {
                let Some(profile) = profiles.get(&profile_id) else {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Selected tax profile does not exist",
                    ));
                };
                let is_passthrough = profile.vat_category == "pass_through";
                let billed_rate =
                    money::billed_vat_rate(is_passthrough, profile.vat_rate).round_commercial(2);
                (
                    billed_rate,
                    profile.vat_category.clone(),
                    is_passthrough,
                    Some(profile_id),
                )
            } else {
                let raw_rate = match item.vat_rate.as_ref() {
                    Some(input) => match input.parse_decimal() {
                        Some(value) if value >= Decimal::ZERO && value <= Decimal::ONE_HUNDRED => {
                            value.round_commercial(2)
                        }
                        _ => {
                            return Err(err(
                                StatusCode::UNPROCESSABLE_ENTITY,
                                "VAT rate must be between 0 and 100 %",
                            ));
                        }
                    },
                    None => Decimal::ZERO,
                };
                let category = match normalize_vat_category(item.vat_category.as_deref(), raw_rate)
                {
                    Ok(value) => value,
                    Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
                };
                let is_passthrough = category == "pass_through";
                let billed_rate =
                    if is_passthrough || category == "exempt" || category == "reverse_charge" {
                        Decimal::ZERO
                    } else {
                        raw_rate
                    };
                (billed_rate, category, is_passthrough, None)
            };

        let comment = match line_comments::normalize_line_comment(item.comment.as_deref()) {
            Ok(value) => value,
            Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
        };

        let unit = normalize_optional(item.unit.as_deref());
        let discount_amount =
            money::line_discount_amount(quantity, unit_price_net, discount_percent);
        let (line_net, line_vat, line_gross) =
            compute_invoice_line_parts(quantity, unit_price_net, vat_rate, discount_percent);

        total_net += line_net;
        total_vat += line_vat;
        total_gross += line_gross;

        let mut line = serde_json::Map::new();
        line.insert("source".into(), json!(COUNTERPARTY_LINE_SOURCE));
        line.insert("description".into(), json!(description));
        line.insert("quantity".into(), json!(decimal_to_string(quantity)));
        if let Some(unit) = unit {
            line.insert("unit".into(), json!(unit));
        }
        line.insert(
            "unit_price".into(),
            json!(decimal_to_string(unit_price_net)),
        );
        line.insert("vat_rate".into(), json!(decimal_to_string(vat_rate)));
        line.insert("vat_category".into(), json!(vat_category));
        line.insert("is_cost_passthrough".into(), json!(is_cost_passthrough));
        if let Some(profile_id) = tax_profile_id {
            line.insert("tax_profile_id".into(), json!(profile_id));
        }
        if discount_percent > Decimal::ZERO {
            line.insert(
                "discount_percent".into(),
                json!(decimal_to_string(discount_percent)),
            );
            line.insert(
                "discount_amount".into(),
                json!(decimal_to_string(discount_amount)),
            );
        }
        line.insert("line_net".into(), json!(decimal_to_string(line_net)));
        line.insert("line_vat".into(), json!(decimal_to_string(line_vat)));
        line.insert("line_gross".into(), json!(decimal_to_string(line_gross)));
        if let Some(day) = service_date {
            line.insert("service_date".into(), json!(day.to_string()));
        }
        if let Some(comment) = comment {
            line.insert("comment".into(), json!(comment));
        }
        built_lines.push(Value::Object(line));
    }

    Ok(InvoiceCreationSnapshot {
        total_net: total_net.round_cents(),
        total_vat: total_vat.round_cents(),
        total_gross: total_gross.round_cents(),
        line_items: Value::Array(built_lines),
        allocations: Vec::new(),
        consumption_ids: Vec::new(),
    })
}

struct ResolvedRecipientPrefill {
    contact_name: Option<String>,
    contact_email: Option<String>,
    contact_phone: Option<String>,
    contact_is_organisation: Option<bool>,
    address_street: Option<String>,
    address_zip: Option<String>,
    address_city: Option<String>,
    address_country: Option<String>,
    entity_type: Option<String>,
    entity_id: Option<Uuid>,
}

async fn resolve_crm_entity_prefill(
    conn: &mut PgConnection,
    entity_type: &str,
    entity_id: Uuid,
) -> Result<Option<ResolvedRecipientPrefill>, sqlx::Error> {
    match entity_type {
        "lead" => {
            let row = sqlx::query(
                r#"SELECT first_name, last_name, email, phone, country
                   FROM leads
                   WHERE id = $1"#,
            )
            .bind(entity_id)
            .fetch_optional(&mut *conn)
            .await?;
            Ok(row.map(|row| {
                let name = [
                    row.try_get::<Option<String>, _>("first_name")
                        .unwrap_or_default(),
                    row.try_get::<Option<String>, _>("last_name")
                        .unwrap_or_default(),
                ]
                .into_iter()
                .flatten()
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
                ResolvedRecipientPrefill {
                    contact_name: (!name.is_empty()).then_some(name),
                    contact_email: normalize_optional(
                        row.try_get::<Option<String>, _>("email")
                            .unwrap_or_default()
                            .as_deref(),
                    ),
                    contact_phone: normalize_optional(
                        row.try_get::<Option<String>, _>("phone")
                            .unwrap_or_default()
                            .as_deref(),
                    ),
                    contact_is_organisation: Some(false),
                    address_street: None,
                    address_zip: None,
                    address_city: None,
                    address_country: normalize_optional(
                        row.try_get::<Option<String>, _>("country")
                            .unwrap_or_default()
                            .as_deref(),
                    ),
                    entity_type: Some("lead".to_string()),
                    entity_id: Some(entity_id),
                }
            }))
        }
        "interpreter" => {
            let row = sqlx::query(
                r#"SELECT name, email
                   FROM users
                   WHERE id = $1
                     AND role IN ('interpreter', 'teamlead_interpreter')"#,
            )
            .bind(entity_id)
            .fetch_optional(&mut *conn)
            .await?;
            Ok(row.map(|row| ResolvedRecipientPrefill {
                contact_name: normalize_optional(
                    row.try_get::<Option<String>, _>("name")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                contact_email: normalize_optional(
                    row.try_get::<Option<String>, _>("email")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                contact_phone: None,
                contact_is_organisation: Some(false),
                address_street: None,
                address_zip: None,
                address_city: None,
                address_country: None,
                entity_type: Some("interpreter".to_string()),
                entity_id: Some(entity_id),
            }))
        }
        "provider_staff" => {
            let row = sqlx::query(
                r#"SELECT s.display_name, pr.email, pr.address_street, pr.address_zip,
                          pr.address_city, pr.address_country
                   FROM provider_staff s
                   LEFT JOIN providers pr ON pr.id = s.provider_id
                   WHERE s.id = $1"#,
            )
            .bind(entity_id)
            .fetch_optional(&mut *conn)
            .await?;
            Ok(row.map(|row| ResolvedRecipientPrefill {
                contact_name: normalize_optional(
                    row.try_get::<Option<String>, _>("display_name")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                contact_email: normalize_optional(
                    row.try_get::<Option<String>, _>("email")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                contact_phone: None,
                contact_is_organisation: Some(false),
                address_street: normalize_optional(
                    row.try_get::<Option<String>, _>("address_street")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                address_zip: normalize_optional(
                    row.try_get::<Option<String>, _>("address_zip")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                address_city: normalize_optional(
                    row.try_get::<Option<String>, _>("address_city")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                address_country: normalize_optional(
                    row.try_get::<Option<String>, _>("address_country")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                entity_type: Some("provider_staff".to_string()),
                entity_id: Some(entity_id),
            }))
        }
        "insurance_provider" => {
            let row = sqlx::query("SELECT name FROM insurance_providers WHERE id = $1")
                .bind(entity_id)
                .fetch_optional(&mut *conn)
                .await?;
            Ok(row.map(|row| ResolvedRecipientPrefill {
                contact_name: normalize_optional(
                    row.try_get::<Option<String>, _>("name")
                        .unwrap_or_default()
                        .as_deref(),
                ),
                contact_email: None,
                contact_phone: None,
                contact_is_organisation: Some(true),
                address_street: None,
                address_zip: None,
                address_city: None,
                address_country: None,
                entity_type: Some("insurance_provider".to_string()),
                entity_id: Some(entity_id),
            }))
        }
        _ => Ok(None),
    }
}

pub(super) async fn create_counterparty_invoice<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: JsonBody<CreateCounterpartyInvoiceRequest>,
    deps: D,
) -> axum::response::Response {
    const FAILED: &str = "Failed to create counterparty invoice";
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };

    let currency = match normalize_currency(body.currency.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let recipient_language = match normalize_recipient_language(body.recipient_language.as_deref())
    {
        Ok(value) => value.or_else(|| Some("de".to_string())),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut entity_type = match normalize_entity_type(body.entity_type.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut entity_id = body.entity_id;
    let received_payment = match body.payment_received.as_ref() {
        Some(input) => {
            match document_terms::parse_received_payment(input, gmed_doc_engine::app_time::today())
            {
                Ok(value) => Some(value),
                Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
            }
        }
        None => None,
    };

    let due_date = match parse_optional_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let service_date_from = match parse_optional_date(body.service_date_from.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut service_date_to = match parse_optional_date(body.service_date_to.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if service_date_from.is_some() && service_date_to.is_none() {
        service_date_to = service_date_from;
    }
    if let (Some(from), Some(to)) = (service_date_from, service_date_to)
        && from > to
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "service_date_from cannot be after service_date_to",
        );
    }

    let mut provider_id = body.provider_id;
    let mut provider_doctor_id = body.provider_doctor_id;
    let mut payer_patient_id = body.payer_patient_id;

    if let (Some(etype), Some(eid)) = (entity_type.as_deref(), entity_id) {
        match etype {
            "provider" if provider_id.is_none() => provider_id = Some(eid),
            "provider_doctor" if provider_doctor_id.is_none() => provider_doctor_id = Some(eid),
            "patient" if payer_patient_id.is_none() => payer_patient_id = Some(eid),
            _ => {}
        }
    }

    let linked_count = usize::from(provider_id.is_some())
        + usize::from(provider_doctor_id.is_some())
        + usize::from(payer_patient_id.is_some());
    if linked_count > 1 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Specify at most one of provider_id, provider_doctor_id, or payer_patient_id",
        );
    }
    for patient_id in [
        payer_patient_id,
        entity_id.filter(|_| entity_type.as_deref() == Some("patient")),
    ]
    .into_iter()
    .flatten()
    {
        if let Err(response) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
            return response;
        }
    }

    let mut contact_name = normalize_optional(body.contact_name.as_deref());
    let mut contact_email = normalize_optional(body.contact_email.as_deref());
    let mut contact_phone = normalize_optional(body.contact_phone.as_deref());
    let mut contact_is_organisation = body.contact_is_organisation;
    let mut address_supplement = normalize_optional(body.address_supplement.as_deref());
    let mut address_street = normalize_optional(body.address_street.as_deref());
    let mut address_zip = normalize_optional(body.address_zip.as_deref());
    let mut address_city = normalize_optional(body.address_city.as_deref());
    let mut address_country = normalize_optional(body.address_country.as_deref());
    let vat_id = normalize_optional(body.vat_id.as_deref());
    let tax_number = normalize_optional(body.tax_number.as_deref());
    let buyer_reference = normalize_optional(body.buyer_reference.as_deref());
    let notes = normalize_optional(body.notes.as_deref());
    let internal_note = normalize_optional(body.internal_note.as_deref());

    if let Some(ref email) = contact_email
        && !payer::is_plausible_email(email)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Recipient email address is invalid",
        );
    }
    if internal_note
        .as_deref()
        .is_some_and(|value| value.chars().count() > 4000)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Internal note must be at most 4000 characters",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, "begin create counterparty invoice");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };

    if let Some(request_id) = body.request_id {
        match sqlx::query_scalar::<_, Uuid>("SELECT id FROM invoices WHERE request_id = $1")
            .bind(request_id)
            .fetch_optional(&mut *transaction)
            .await
        {
            Ok(Some(existing_id)) => {
                drop(transaction);
                return match load_invoice_detail(&state, existing_id, &auth, &deps).await {
                    Ok(Some(invoice)) => (StatusCode::OK, Json(invoice)).into_response(),
                    Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                    Err(response) => response,
                };
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %request_id, "check counterparty invoice request_id");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    }

    if let Some(pid) = provider_id {
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
            .bind(pid)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "provider".to_string());
                entity_id.get_or_insert(pid);
                contact_is_organisation.get_or_insert(true);
            }
            Ok(false) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found");
            }
            Err(error) => {
                tracing::error!(%error, %pid, "verify recipient provider");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else if let Some(did) = provider_doctor_id {
        match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM provider_doctors WHERE id = $1)",
        )
        .bind(did)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "provider_doctor".to_string());
                entity_id.get_or_insert(did);
                contact_is_organisation.get_or_insert(false);
            }
            Ok(false) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Provider doctor not found",
                );
            }
            Err(error) => {
                tracing::error!(%error, %did, "verify recipient provider doctor");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else if let Some(ppid) = payer_patient_id {
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(ppid)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "patient".to_string());
                entity_id.get_or_insert(ppid);
                contact_is_organisation.get_or_insert(false);
            }
            Ok(false) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Patient not found");
            }
            Err(error) => {
                tracing::error!(%error, %ppid, "verify recipient patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else if let (Some(etype), Some(eid)) = (entity_type.as_deref(), entity_id)
        && matches!(
            etype,
            "lead" | "interpreter" | "provider_staff" | "insurance_provider"
        )
    {
        match resolve_crm_entity_prefill(&mut transaction, etype, eid).await {
            Ok(Some(prefill)) => {
                if contact_name.is_none() {
                    contact_name = prefill.contact_name;
                }
                if contact_email.is_none() {
                    contact_email = prefill.contact_email;
                }
                if contact_phone.is_none() {
                    contact_phone = prefill.contact_phone;
                }
                if contact_is_organisation.is_none() {
                    contact_is_organisation = prefill.contact_is_organisation;
                }
                if address_street.is_none() {
                    address_street = prefill.address_street;
                }
                if address_zip.is_none() {
                    address_zip = prefill.address_zip;
                }
                if address_city.is_none() {
                    address_city = prefill.address_city;
                }
                if address_country.is_none() {
                    address_country = prefill.address_country;
                }
                entity_type = prefill.entity_type;
                entity_id = prefill.entity_id;
            }
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selected recipient entity was not found",
                );
            }
            Err(error) => {
                tracing::error!(%error, etype, %eid, "load CRM recipient entity");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else {
        entity_type.get_or_insert_with(|| "custom".to_string());
    }

    if provider_id.is_none()
        && provider_doctor_id.is_none()
        && payer_patient_id.is_none()
        && contact_name.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A recipient (provider, doctor, patient, CRM entity, or contact name) is required",
        );
    }

    if let Some(order_id) = body.related_order_id {
        match related_order_exists(&mut transaction, order_id).await {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Linked order was not found",
                );
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "load order of counterparty invoice");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    }

    // Money a patient sent before there was an order: the invoice is the patient's
    // own, so that what is left of it stands on the patient's balance.
    let own_patient_id = payer_patient_id.filter(|_| received_payment.is_some());
    let invoice_scope = if own_patient_id.is_some() {
        payer_patient_id = None;
        entity_type = None;
        entity_id = None;
        contact_name = None;
        contact_email = None;
        contact_phone = None;
        contact_is_organisation = None;
        address_supplement = None;
        address_street = None;
        address_zip = None;
        address_city = None;
        address_country = None;
        if body.related_order_id.is_some() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "A patient's prepayment invoice names no order",
            );
        }
        "patient"
    } else {
        "counterparty"
    };

    let snapshot = match build_counterparty_line_items(&mut transaction, &body.line_items).await {
        Ok(snapshot) => snapshot,
        Err(response) => return response,
    };

    let invoice_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoices (
               invoice_scope, patient_id, order_id, quote_id, related_order_id,
               invoice_number, invoice_type, status, currency,
               due_date, total_net, total_vat, total_gross,
               line_items, notes, internal_note,
               service_period_from, service_period_to,
               portal_visible, hide_amounts_from_patient,
               line_items_visible_to_patient, pdf_visible_to_patient,
               payer_patient_id, recipient_provider_id, recipient_provider_doctor_id,
               recipient_entity_type, recipient_entity_id,
               payer_contact_name, payer_contact_email, payer_contact_phone,
               payer_contact_is_organisation,
               payer_address_supplement, payer_address_street, payer_address_zip, payer_address_city, payer_address_country,
               payer_vat_id, payer_tax_number, payer_buyer_reference,
               recipient_language, request_id, created_by
           )
           VALUES (
               $32, $33, NULL, NULL, $31,
               NULL, 'final', 'draft', $1,
               $2, $3, $4, $5,
               $6, $7, $8,
               $9, $10,
               $33::uuid IS NOT NULL, false, $33::uuid IS NOT NULL, $33::uuid IS NOT NULL,
               $11, $12, $13,
               $14, $15,
               $16, $17, $18,
               $19,
               $30, $20, $21, $22, $23,
               $24, $25, $26,
               $27, $28, $29
           )
           RETURNING id"#,
    )
    .bind(&currency)
    .bind(due_date)
    .bind(snapshot.total_net)
    .bind(snapshot.total_vat)
    .bind(snapshot.total_gross)
    .bind(&snapshot.line_items)
    .bind(&notes)
    .bind(&internal_note)
    .bind(service_date_from)
    .bind(service_date_to)
    .bind(payer_patient_id)
    .bind(provider_id)
    .bind(provider_doctor_id)
    .bind(&entity_type)
    .bind(entity_id)
    .bind(&contact_name)
    .bind(&contact_email)
    .bind(&contact_phone)
    .bind(contact_is_organisation)
    .bind(&address_street)
    .bind(&address_zip)
    .bind(&address_city)
    .bind(&address_country)
    .bind(&vat_id)
    .bind(&tax_number)
    .bind(&buyer_reference)
    .bind(&recipient_language)
    .bind(body.request_id)
    .bind(auth.user_id)
    .bind(&address_supplement)
    .bind(body.related_order_id)
    .bind(invoice_scope)
    .bind(own_patient_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(id) => id,
        Err(error) => {
            if let sqlx::Error::Database(ref db_error) = error
                && db_error.constraint() == Some("uq_invoices_request_id")
                && let Some(request_id) = body.request_id
            {
                drop(transaction);
                if let Ok(Some(existing_id)) =
                    sqlx::query_scalar::<_, Uuid>("SELECT id FROM invoices WHERE request_id = $1")
                        .bind(request_id)
                        .fetch_optional(&state.db)
                        .await
                {
                    return match load_invoice_detail(&state, existing_id, &auth, &deps).await {
                        Ok(Some(invoice)) => (StatusCode::OK, Json(invoice)).into_response(),
                        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
                        Err(response) => response,
                    };
                }
            }
            if let Some(response) = super::invoice_line_profile_conflict(&error) {
                return response;
            }
            tracing::error!(%error, "insert counterparty invoice");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };

    if received_payment.is_some() {
        let stored = async {
            let mut terms = document_terms::load(&mut transaction, invoice_id).await?;
            terms.received_payment = received_payment.clone();
            document_terms::store(&mut transaction, invoice_id, &terms).await
        }
        .await;
        if let Err(error) = stored {
            tracing::error!(%error, %invoice_id, "note payment received before counterparty invoice");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }

    if let Err(error) = write_invoice_audit_tx(
        &mut transaction,
        auth.user_id,
        "create_counterparty_invoice",
        invoice_id,
        json!({
            "invoice_scope": invoice_scope,
            "patient_id": own_patient_id,
            "currency": currency,
            "total_gross": decimal_to_string(snapshot.total_gross),
            "recipient_provider_id": provider_id,
            "recipient_provider_doctor_id": provider_doctor_id,
            "payer_patient_id": payer_patient_id,
            "recipient_entity_type": entity_type,
            "recipient_entity_id": entity_id,
            "related_order_id": body.related_order_id,
            "payment_received": received_payment
                .as_ref()
                .map(document_terms::ReceivedPayment::to_json),
            "request_id": body.request_id,
        }),
    )
    .await
    {
        tracing::error!(%error, %invoice_id, "audit counterparty invoice creation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit counterparty invoice");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.created",
        invoice_id,
        json!({
            "invoice_scope": invoice_scope,
            "patient_id": own_patient_id,
            "currency": currency,
            "total_gross": decimal_to_string(snapshot.total_gross),
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => (StatusCode::CREATED, Json(invoice)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

pub(super) async fn update_counterparty_related_order<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<UpdateRelatedOrderRequest>,
    deps: D,
) -> axum::response::Response {
    const FAILED: &str = "Failed to update the order link of the invoice";
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };

    if let Err(response) = ensure_invoice_access(&state, &auth, invoice_id, None, &deps).await {
        return response;
    }

    let mut transaction = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "begin counterparty invoice order link");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let current = match sqlx::query(
        "SELECT invoice_scope, related_order_id FROM invoices WHERE id = $1 FOR UPDATE",
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load counterparty invoice order link");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if current
        .try_get::<String, _>("invoice_scope")
        .unwrap_or_default()
        != "counterparty"
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a counterparty invoice can be linked to an order this way",
        );
    }
    let previous = current
        .try_get::<Option<Uuid>, _>("related_order_id")
        .unwrap_or_default();

    if previous != body.related_order_id {
        if let Some(order_id) = body.related_order_id {
            match related_order_exists(&mut transaction, order_id).await {
                Ok(true) => {}
                Ok(false) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Linked order was not found",
                    );
                }
                Err(error) => {
                    tracing::error!(%error, %order_id, "load order of counterparty invoice");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
                }
            }
        }
        if let Err(error) = sqlx::query("UPDATE invoices SET related_order_id = $2 WHERE id = $1")
            .bind(invoice_id)
            .bind(body.related_order_id)
            .execute(&mut *transaction)
            .await
        {
            tracing::error!(%error, %invoice_id, "update counterparty invoice order link");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
        if let Err(error) = write_invoice_audit_tx(
            &mut transaction,
            auth.user_id,
            "update_counterparty_invoice_order_link",
            invoice_id,
            json!({
                "previous_related_order_id": previous,
                "related_order_id": body.related_order_id,
            }),
        )
        .await
        {
            tracing::error!(%error, %invoice_id, "audit counterparty invoice order link");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
        if let Err(error) = transaction.commit().await {
            tracing::error!(%error, %invoice_id, "commit counterparty invoice order link");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

fn clinic_address_supplement(clinic: Option<&str>, supplement: Option<&str>) -> Option<String> {
    let clinic = clinic.map(str::trim).filter(|value| !value.is_empty());
    let supplement = supplement.map(str::trim).filter(|value| !value.is_empty());
    match (clinic, supplement) {
        (Some(clinic), Some(supplement))
            if supplement.to_lowercase().contains(&clinic.to_lowercase()) =>
        {
            Some(supplement.to_string())
        }
        (Some(clinic), Some(supplement)) => Some(format!("{clinic}, {supplement}")),
        (Some(clinic), None) => Some(clinic.to_string()),
        (None, supplement) => supplement.map(str::to_string),
    }
}

pub(super) async fn search_recipient_directory<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<RecipientDirectoryQuery>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let entity_type = match normalize_entity_type(query.entity_type.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let search_pattern =
        normalize_optional(query.search.as_deref()).map(|value| format!("%{}%", value.trim()));
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let include = |kind: &str| entity_type.as_deref().is_none_or(|wanted| wanted == kind);

    let patient_shown = match deps.patient_not_denied_sql(&state, &auth, "id").await {
        Ok(sql) => sql,
        Err(response) => return response,
    };

    let db = &state.db;
    let pattern = &search_pattern;

    // Wave 1 (up to 4 concurrent pool checkouts): provider, provider_doctor, patient, lead.
    let providers_fut = async {
        if !include("provider") {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            r#"SELECT id, name, legal_name, email, phone, tax_id,
                      address_supplement, address_street, address_zip, address_city, address_country
               FROM providers
               WHERE archived_at IS NULL
                 AND ($1::text IS NULL
                      OR name ILIKE $1
                      OR COALESCE(legal_name, '') ILIKE $1
                      OR COALESCE(email, '') ILIKE $1
                      OR COALESCE(address_city, '') ILIKE $1)
               ORDER BY name
               LIMIT $2"#,
        )
        .bind(pattern)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "search provider recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to search recipients",
            )
        })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let provider_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let name = row.try_get::<String, _>("name").unwrap_or_default();
            let legal_name = normalize_optional(
                row.try_get::<Option<String>, _>("legal_name")
                    .unwrap_or_default()
                    .as_deref(),
            );
            let raw_tax_id = normalize_optional(
                row.try_get::<Option<String>, _>("tax_id")
                    .unwrap_or_default()
                    .as_deref(),
            );
            let is_vat_id = raw_tax_id.as_deref().is_some_and(|v| {
                let bytes = v.as_bytes();
                bytes.len() >= 4 && bytes[0].is_ascii_alphabetic() && bytes[1].is_ascii_alphabetic()
            });
            out.push(json!({
                "entity_type": "provider",
                "entity_id": provider_id,
                "provider_id": provider_id,
                "display_name": legal_name.clone().unwrap_or_else(|| name.clone()),
                "subtitle": legal_name.filter(|l| l != &name).map(|_| name),
                "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "phone": row.try_get::<Option<String>, _>("phone").unwrap_or_default(),
                "address_supplement": row.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
                "address_street": row.try_get::<Option<String>, _>("address_street").unwrap_or_default(),
                "address_zip": row.try_get::<Option<String>, _>("address_zip").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "tax_id": raw_tax_id,
                "vat_id": if is_vat_id { raw_tax_id.clone() } else { None },
                "tax_number": if is_vat_id { None } else { raw_tax_id },
                "is_organisation": true,
            }));
        }
        Ok::<Vec<Value>, axum::response::Response>(out)
    };

    let doctors_fut = async {
        if !include("provider_doctor") {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            r#"SELECT pd.id, pd.provider_id, pd.title, pd.name, pd.display_name, pd.email, pd.phone,
                      pr.name AS provider_name,
                      COALESCE(NULLIF(BTRIM(pd.address_supplement), ''), pr.address_supplement)
                          AS address_supplement,
                      pr.address_street, pr.address_zip, pr.address_city, pr.address_country
               FROM provider_doctors pd
               JOIN providers pr ON pr.id = pd.provider_id
               WHERE pr.archived_at IS NULL
                 AND ($1::text IS NULL
                      OR pd.name ILIKE $1
                      OR COALESCE(pd.display_name, '') ILIKE $1
                      OR COALESCE(pd.email, '') ILIKE $1
                      OR pr.name ILIKE $1
                      -- With the title, dots left out: "Dr Hans" finds
                      -- "Prof. Dr." Hans (QA 2026-12-08 T5-17).
                      OR replace(concat_ws(' ', pd.title, pd.name, pd.display_name), '.', '')
                         ILIKE replace($1, '.', ''))
               ORDER BY COALESCE(pd.display_name, pd.name)
               LIMIT $2"#,
        )
        .bind(pattern)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "search doctor recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to search recipients",
            )
        })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let title = normalize_optional(
                row.try_get::<Option<String>, _>("title")
                    .unwrap_or_default()
                    .as_deref(),
            );
            let raw_name = normalize_optional(
                row.try_get::<Option<String>, _>("display_name")
                    .unwrap_or_default()
                    .as_deref(),
            )
            .unwrap_or_else(|| row.try_get::<String, _>("name").unwrap_or_default());
            let display_name = match title {
                Some(t) if !raw_name.to_lowercase().starts_with(&t.to_lowercase()) => {
                    format!("{t} {raw_name}")
                }
                _ => raw_name,
            };
            let doctor_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let provider_name = row
                .try_get::<Option<String>, _>("provider_name")
                .unwrap_or_default();
            let address_supplement = clinic_address_supplement(
                provider_name.as_deref(),
                row.try_get::<Option<String>, _>("address_supplement")
                    .unwrap_or_default()
                    .as_deref(),
            );
            out.push(json!({
                "entity_type": "provider_doctor",
                "entity_id": doctor_id,
                "provider_doctor_id": doctor_id,
                "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
                "display_name": display_name,
                "subtitle": provider_name,
                "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "phone": row.try_get::<Option<String>, _>("phone").unwrap_or_default(),
                "address_supplement": address_supplement,
                "address_street": row.try_get::<Option<String>, _>("address_street").unwrap_or_default(),
                "address_zip": row.try_get::<Option<String>, _>("address_zip").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "is_organisation": false,
            }));
        }
        Ok::<Vec<Value>, axum::response::Response>(out)
    };

    let patients_fut = async {
        if !include("patient") {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT id, patient_id AS patient_pid, title, first_name, last_name,
                      email, phone_primary,
                      address_supplement, address_street, address_zip, address_city, address_country
               FROM patients
               WHERE {patient_shown}
                 AND ($1::text IS NULL
                      OR patient_id ILIKE $1
                      OR concat_ws(' ', first_name, last_name) ILIKE $1
                      OR COALESCE(email, '') ILIKE $1
                      OR replace(concat_ws(' ', title, first_name, last_name), '.', '')
                         ILIKE replace($1, '.', ''))
               ORDER BY last_name, first_name
               LIMIT $2"#
        )))
        .bind(pattern)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "search patient recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to search recipients",
            )
        })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let name = [
                row.try_get::<Option<String>, _>("title")
                    .unwrap_or_default(),
                row.try_get::<Option<String>, _>("first_name")
                    .unwrap_or_default(),
                row.try_get::<Option<String>, _>("last_name")
                    .unwrap_or_default(),
            ]
            .into_iter()
            .flatten()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
            let patient_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let patient_pid = row
                .try_get::<Option<String>, _>("patient_pid")
                .unwrap_or_default();
            out.push(json!({
                "entity_type": "patient",
                "entity_id": patient_id,
                "payer_patient_id": patient_id,
                "patient_pid": patient_pid,
                "display_name": name,
                "subtitle": patient_pid,
                "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "phone": row.try_get::<Option<String>, _>("phone_primary").unwrap_or_default(),
                "address_supplement": row.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
                "address_street": row.try_get::<Option<String>, _>("address_street").unwrap_or_default(),
                "address_zip": row.try_get::<Option<String>, _>("address_zip").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "is_organisation": false,
            }));
        }
        Ok::<Vec<Value>, axum::response::Response>(out)
    };

    let leads_fut = async {
        if !include("lead") {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            r#"SELECT id, first_name, last_name, email, phone, country, qualification_status
               FROM leads
               -- A converted lead is offered as its patient; archived and
               -- deleted (anonymised) requests are no recipients.
               WHERE qualification_status NOT IN ('archived', 'deleted', 'converted')
                 AND ($1::text IS NULL
                      OR concat_ws(' ', first_name, last_name) ILIKE $1
                      OR COALESCE(email, '') ILIKE $1)
               ORDER BY created_at DESC
               LIMIT $2"#,
        )
        .bind(pattern)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "search lead recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to search recipients",
            )
        })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let name = [
                row.try_get::<Option<String>, _>("first_name")
                    .unwrap_or_default(),
                row.try_get::<Option<String>, _>("last_name")
                    .unwrap_or_default(),
            ]
            .into_iter()
            .flatten()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
            out.push(json!({
                "entity_type": "lead",
                "entity_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "display_name": name,
                "subtitle": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "phone": row.try_get::<Option<String>, _>("phone").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("country").unwrap_or_default(),
                "is_organisation": false,
            }));
        }
        Ok::<Vec<Value>, axum::response::Response>(out)
    };

    let (providers, doctors, patients, leads) = match tokio::try_join!(
        Box::pin(providers_fut),
        Box::pin(doctors_fut),
        Box::pin(patients_fut),
        Box::pin(leads_fut),
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };

    // Wave 2 (up to 3 concurrent pool checkouts): interpreter, provider_staff, insurance_provider.
    let interpreters_fut = async {
        if !include("interpreter") {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            r#"SELECT id, name, email, role
               FROM users
               WHERE is_active = true
                 AND role IN ('interpreter', 'teamlead_interpreter')
                 AND ($1::text IS NULL OR name ILIKE $1 OR email ILIKE $1)
               ORDER BY name
               LIMIT $2"#,
        )
        .bind(pattern)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "search interpreter recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to search recipients",
            )
        })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(json!({
                "entity_type": "interpreter",
                "entity_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "display_name": row.try_get::<String, _>("name").unwrap_or_default(),
                "subtitle": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "is_organisation": false,
            }));
        }
        Ok::<Vec<Value>, axum::response::Response>(out)
    };

    let provider_staff_fut = async {
        if !include("provider_staff") {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            r#"SELECT s.id, s.display_name, s.role, pr.name AS provider_name,
                      pr.email, pr.address_supplement,
                      pr.address_street, pr.address_zip, pr.address_city, pr.address_country
               FROM provider_staff s
               JOIN providers pr ON pr.id = s.provider_id
               WHERE s.is_active = true
                 AND pr.archived_at IS NULL
                 AND ($1::text IS NULL OR s.display_name ILIKE $1 OR pr.name ILIKE $1)
               ORDER BY s.display_name
               LIMIT $2"#,
        )
        .bind(pattern)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "search provider staff recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to search recipients",
            )
        })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let provider_name = row
                .try_get::<Option<String>, _>("provider_name")
                .unwrap_or_default();
            let address_supplement = clinic_address_supplement(
                provider_name.as_deref(),
                row.try_get::<Option<String>, _>("address_supplement")
                    .unwrap_or_default()
                    .as_deref(),
            );
            out.push(json!({
                "entity_type": "provider_staff",
                "entity_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "display_name": row.try_get::<String, _>("display_name").unwrap_or_default(),
                "subtitle": provider_name,
                "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "address_supplement": address_supplement,
                "address_street": row.try_get::<Option<String>, _>("address_street").unwrap_or_default(),
                "address_zip": row.try_get::<Option<String>, _>("address_zip").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "is_organisation": false,
            }));
        }
        Ok::<Vec<Value>, axum::response::Response>(out)
    };

    let insurances_fut = async {
        if !include("insurance_provider") {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            r#"SELECT id, name
               FROM insurance_providers
               WHERE is_active = true
                 AND ($1::text IS NULL OR name ILIKE $1)
               ORDER BY name
               LIMIT $2"#,
        )
        .bind(pattern)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "search insurance provider recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to search recipients",
            )
        })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(json!({
                "entity_type": "insurance_provider",
                "entity_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "display_name": row.try_get::<String, _>("name").unwrap_or_default(),
                "is_organisation": true,
            }));
        }
        Ok::<Vec<Value>, axum::response::Response>(out)
    };

    let (interpreters, provider_staff, insurances) = match tokio::try_join!(
        Box::pin(interpreters_fut),
        Box::pin(provider_staff_fut),
        Box::pin(insurances_fut),
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };

    let mut results = Vec::with_capacity(
        providers.len()
            + doctors.len()
            + patients.len()
            + leads.len()
            + interpreters.len()
            + provider_staff.len()
            + insurances.len(),
    );
    results.extend(providers);
    results.extend(doctors);
    results.extend(patients);
    results.extend(leads);
    results.extend(interpreters);
    results.extend(provider_staff);
    results.extend(insurances);

    Json(json!({ "items": results })).into_response()
}

#[cfg(test)]
mod tests {
    use super::clinic_address_supplement;

    #[test]
    fn a_person_at_a_clinic_is_addressed_at_the_clinic() {
        assert_eq!(
            clinic_address_supplement(Some("Charité"), Some("Haus 3")).as_deref(),
            Some("Charité, Haus 3")
        );
        assert_eq!(
            clinic_address_supplement(Some("Charité "), None).as_deref(),
            Some("Charité")
        );
        assert_eq!(
            clinic_address_supplement(Some("Charité"), Some("c/o CHARITÉ, Haus 3")).as_deref(),
            Some("c/o CHARITÉ, Haus 3")
        );
        assert_eq!(
            clinic_address_supplement(None, Some(" Haus 3 ")).as_deref(),
            Some("Haus 3")
        );
        assert_eq!(clinic_address_supplement(Some(" "), Some("")), None);
    }
}
