use super::*;

#[allow(clippy::result_large_err)]
pub(super) fn validate_update_fields_for_role(
    auth: &AuthUser,
    body: &UpdateConciergeServiceRequest,
) -> Result<(), axum::response::Response> {
    if auth.role.has_full_access() || auth.role == Role::PatientManager {
        return Ok(());
    }

    if auth.role == Role::Concierge {
        if body.provider_id.is_present()
            || body.provider_service_id.is_present()
            || body.assigned_concierge_id.is_present()
            || body.service_kind.is_some()
            || body.taxonomy_node_id.is_present()
            || body.title.is_some()
            || body.quantity.is_some()
            || body.unit_price.is_present()
            || body.billing_status.is_some()
            || body.billing_notes.is_present()
            || body.currency.is_some()
        {
            return Err(err(
                StatusCode::FORBIDDEN,
                "Concierge can only update operational service fields",
            ));
        }
        return Ok(());
    }

    if auth.role == Role::Billing {
        if body.provider_id.is_present()
            || body.provider_service_id.is_present()
            || body.assigned_concierge_id.is_present()
            || body.service_kind.is_some()
            || body.taxonomy_node_id.is_present()
            || body.title.is_some()
            || body.status.is_some()
            || body.booking_reference.is_present()
            || body.vendor_name.is_present()
            || body.vendor_contact.is_present()
            || body.service_address.is_present()
            || body.starts_at.is_present()
            || body.ends_at.is_present()
            || body.cost_estimate.is_present()
            || body.quantity.is_some()
            || body.unit_price.is_present()
            || body.service_notes.is_present()
            || body.patient_visible_note.is_present()
            || body.details.is_some()
            || body.currency.is_some()
        {
            return Err(err(
                StatusCode::FORBIDDEN,
                "Billing can only update cost handoff and billing fields",
            ));
        }
        return Ok(());
    }

    Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
}

pub(super) fn is_valid_key_action(value: &str) -> bool {
    matches!(value, "received" | "stored" | "handed_over" | "returned")
}

pub(super) fn is_valid_key_transition(current: Option<&str>, next: &str) -> bool {
    matches!(
        (current, next),
        (None, "received")
            | (Some("received"), "stored" | "handed_over" | "returned")
            | (Some("stored"), "handed_over" | "returned")
            | (Some("handed_over"), "returned")
            | (Some("returned"), "received")
    )
}

pub(super) fn is_key_service_row(row: &sqlx::postgres::PgRow) -> bool {
    let searchable = [
        row.try_get::<String, _>("title").unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_code")
            .unwrap_or_default()
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_name_de")
            .unwrap_or_default()
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("taxonomy_node_name_ru")
            .unwrap_or_default()
            .unwrap_or_default(),
    ]
    .join(" ")
    .to_lowercase();

    ["key", "schlüssel", "schluessel", "ключ"]
        .iter()
        .any(|marker| searchable.contains(marker))
}

pub(super) fn is_valid_partner_channel(value: &str) -> bool {
    matches!(
        value,
        "phone" | "email" | "messaging" | "in_person" | "other"
    )
}

pub(super) fn is_valid_partner_outcome(value: &str) -> bool {
    matches!(
        value,
        "no_answer"
            | "reached"
            | "quote_requested"
            | "quote_received"
            | "follow_up_needed"
            | "booking_requested"
            | "booking_confirmed"
            | "declined"
            | "cancelled"
    )
}

pub(super) async fn ensure_patient_access<D: ConciergeServicesDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    match can_access_service(state, auth, patient_id, None, deps).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

pub(super) async fn can_read_service<D: ConciergeServicesDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    assigned_concierge_id: Option<Uuid>,
    deps: &D,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::CeoAssistant {
        return deps.has_patient_access(state, auth, patient_id).await;
    }
    can_access_service(state, auth, patient_id, assigned_concierge_id, deps).await
}

pub(super) async fn can_access_service<D: ConciergeServicesDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    assigned_concierge_id: Option<Uuid>,
    deps: &D,
) -> Result<bool, axum::response::Response> {
    if auth.role.has_full_access() {
        return Ok(true);
    }

    let admitted = if auth.role == Role::Billing
        || (auth.role == Role::Concierge && assigned_concierge_id == Some(auth.user_id))
    {
        true
    } else if !access::requires_patient_assignment(auth.role) {
        false
    } else {
        access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate concierge service access");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate concierge service access",
                )
            })?
    };
    if !admitted {
        return Ok(false);
    }

    Ok(!deps
        .patient_denied_by_explicit_rule(state, auth, patient_id, false)
        .await?)
}

pub(super) fn parse_optional_datetime(
    value: Option<&str>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::DateTime::parse_from_rfc3339(raw)
            .map(|value| Some(value.with_timezone(&chrono::Utc)))
            .map_err(|_| "Invalid datetime (RFC3339)"),
        _ => Ok(None),
    }
}

pub(super) fn provider_postal_address(provider: &sqlx::postgres::PgRow) -> String {
    let text = |column: &str| {
        normalize_optional_text(
            provider
                .try_get::<Option<String>, _>(column)
                .unwrap_or_default()
                .as_deref(),
        )
    };
    let city = [text("address_zip"), text("address_city")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    [
        text("address_supplement"),
        text("address_street"),
        normalize_optional_text(Some(&city)),
        text("address_country"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

pub(super) const BOOKING_REFERENCE_MAX_CHARS: usize = 160;

pub(super) const VENDOR_TEXT_MAX_CHARS: usize = 255;

pub(super) const SERVICE_NOTE_MAX_CHARS: usize = 10_000;

pub(super) const NOTE_FOR_PATIENT_MAX_CHARS: usize = 4_000;

pub(super) const BILLING_NOTE_MAX_CHARS: usize = 4_000;

pub(super) const PATIENT_NOTE_MAX_CHARS: usize = 4_000;

pub(super) fn overlong_service_text(
    texts: &[(&'static str, Option<&str>, Option<&str>, usize)],
) -> Option<axum::response::Response> {
    texts.iter().find_map(|&(field, value, stored, max_chars)| {
        let value = value?.trim();
        if stored.is_some_and(|stored| stored.trim() == value) || value.chars().count() <= max_chars
        {
            return None;
        }
        Some(
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({
                    "error": "concierge_service_text_too_long",
                    "message": format!("{field} must not exceed {max_chars} characters"),
                    "field": field,
                    "max_length": max_chars,
                })),
            )
                .into_response(),
        )
    })
}

pub(super) fn parse_optional_text_patch(
    value: &NullablePatchValue,
    existing: Option<String>,
    field: &'static str,
) -> Result<Option<String>, &'static str> {
    match value {
        NullablePatchValue::Missing => Ok(existing),
        NullablePatchValue::Null => Ok(None),
        NullablePatchValue::Value(serde_json::Value::String(value)) => {
            Ok(normalize_optional_text(Some(value)))
        }
        NullablePatchValue::Value(_) => match field {
            "booking_reference" => Err("booking_reference must be text or null"),
            "vendor_name" => Err("vendor_name must be text or null"),
            "vendor_contact" => Err("vendor_contact must be text or null"),
            "service_address" => Err("service_address must be text or null"),
            "service_notes" => Err("service_notes must be text or null"),
            "patient_visible_note" => Err("patient_visible_note must be text or null"),
            "billing_notes" => Err("billing_notes must be text or null"),
            _ => Err("field must be text or null"),
        },
    }
}

pub(super) fn parse_optional_datetime_patch(
    value: &NullablePatchValue,
    existing: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, &'static str> {
    match value {
        NullablePatchValue::Missing => Ok(existing),
        NullablePatchValue::Null => Ok(None),
        NullablePatchValue::Value(serde_json::Value::String(value)) => {
            parse_optional_datetime(Some(value))
        }
        NullablePatchValue::Value(_) => Err("datetime field must be RFC3339 text or null"),
    }
}

pub(super) fn normalize_positive_number(
    value: Option<f64>,
    default_value: f64,
    field: &'static str,
) -> Result<f64, &'static str> {
    let value = value.unwrap_or(default_value);
    if !value.is_finite() || value <= 0.0 {
        return match field {
            "quantity" => Err("quantity must be greater than zero"),
            _ => Err("value must be greater than zero"),
        };
    }
    if field == "quantity" && value.fract().abs() > f64::EPSILON {
        return Err("quantity must be a whole number");
    }
    Ok(value)
}

pub(super) fn normalize_optional_non_negative(
    value: Option<f64>,
    field: &'static str,
) -> Result<Option<f64>, &'static str> {
    let Some(value) = value else {
        return Ok(None);
    };
    if !value.is_finite() || value < 0.0 {
        return match field {
            "unit_price" => Err("unit_price must be non-negative"),
            _ => Err("value must be non-negative"),
        };
    }
    Ok(Some(value))
}

pub(super) fn parse_optional_non_negative_patch(
    value: &NullablePatchValue,
    existing: Option<f64>,
    field: &'static str,
) -> Result<Option<f64>, &'static str> {
    match value {
        NullablePatchValue::Missing => Ok(existing),
        NullablePatchValue::Null => Ok(None),
        NullablePatchValue::Value(serde_json::Value::Number(value)) => match value.as_f64() {
            Some(value) => normalize_optional_non_negative(Some(value), field),
            None => Err("value must be numeric or null"),
        },
        NullablePatchValue::Value(_) => Err("value must be numeric or null"),
    }
}

pub(super) fn parse_optional_uuid_patch(
    value: &NullablePatchValue,
    existing: Option<Uuid>,
    field: &'static str,
) -> Result<Option<Uuid>, &'static str> {
    match value {
        NullablePatchValue::Missing => Ok(existing),
        NullablePatchValue::Null => Ok(None),
        NullablePatchValue::Value(serde_json::Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Uuid::parse_str(trimmed).map(Some).map_err(|_| match field {
                    "provider_id" => "provider_id must be a valid UUID or null",
                    "provider_service_id" => "provider_service_id must be a valid UUID or null",
                    "assigned_concierge_id" => "assigned_concierge_id must be a valid UUID or null",
                    "taxonomy_node_id" => "taxonomy_node_id must be a valid UUID or null",
                    _ => "field must be a valid UUID or null",
                })
            }
        }
        NullablePatchValue::Value(_) => match field {
            "provider_id" => Err("provider_id must be a valid UUID or null"),
            "provider_service_id" => Err("provider_service_id must be a valid UUID or null"),
            "assigned_concierge_id" => Err("assigned_concierge_id must be a valid UUID or null"),
            "taxonomy_node_id" => Err("taxonomy_node_id must be a valid UUID or null"),
            _ => Err("field must be a valid UUID or null"),
        },
    }
}

pub(super) fn round_money(value: f64) -> f64 {
    money::round_cents_f64(value)
}

pub(super) fn is_valid_service_kind(value: &str) -> bool {
    matches!(
        value,
        "hotel"
            | "transfer"
            | "vip_terminal"
            | "flight"
            | "chauffeur"
            | "translation_support"
            | "other"
    )
}

pub(super) fn is_valid_service_status(value: &str) -> bool {
    matches!(
        value,
        "planned" | "booked" | "confirmed" | "in_service" | "completed" | "cancelled"
    )
}

pub(super) fn is_allowed_service_status_transition(
    current: &str,
    next: &str,
    can_reopen: bool,
) -> bool {
    if current == next {
        return true;
    }

    matches!(
        (current, next),
        ("planned", "in_service" | "cancelled")
            | ("booked", "cancelled")
            | ("confirmed", "in_service" | "cancelled")
            | ("in_service", "completed" | "cancelled")
    ) || (can_reopen
        && matches!(
            (current, next),
            ("completed", "in_service") | ("cancelled", "planned")
        ))
}

pub(super) fn is_valid_billing_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "ready" | "billed" | "settled" | "waived" | "reversed"
    )
}

pub(super) fn service_kind_for_taxonomy(code: &str) -> Option<&'static str> {
    match code {
        "nonmedical_hotels" | "nonmedical_private_accommodation" => Some("hotel"),
        "nonmedical_chauffeur" => Some("chauffeur"),
        "nonmedical_ground_transport" | "nonmedical_car_rental" => Some("transfer"),
        "nonmedical_aviation" | "nonmedical_business_aviation" => Some("flight"),
        "nonmedical_restaurants"
        | "nonmedical_cafe"
        | "nonmedical_bars"
        | "nonmedical_catering"
        | "nonmedical_private_cook"
        | "nonmedical_gastronomy_nutrition"
        | "nonmedical_culture"
        | "nonmedical_spa_wellness"
        | "nonmedical_wellness_freizeit"
        | "nonmedical_sport"
        | "nonmedical_nightclubs"
        | "nonmedical_legal"
        | "nonmedical_admin_legal"
        | "nonmedical_government_offices" => Some("other"),
        _ => None,
    }
}

pub(super) fn derive_service_kind(
    taxonomy_code: Option<&str>,
    category: Option<&str>,
    title: &str,
) -> String {
    if let Some(kind) = taxonomy_code.and_then(service_kind_for_taxonomy) {
        return kind.to_string();
    }
    let category = category.unwrap_or_default().trim().to_lowercase();
    if is_valid_service_kind(&category) {
        return category;
    }
    let normalized = format!("{category} {}", title.to_lowercase());
    let words = normalized
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    let has_word = |candidates: &[&str]| words.iter().any(|word| candidates.contains(word));
    let air_ticket = has_word(&["ticket", "tickets"])
        && has_word(&["air", "plane", "airline", "airlines", "boarding"]);

    if has_word(&["vip"]) && normalized.contains("terminal") {
        "vip_terminal".to_string()
    } else if normalized.contains("flight") || air_ticket {
        "flight".to_string()
    } else if normalized.contains("chauffeur") || normalized.contains("driver") {
        "chauffeur".to_string()
    } else if normalized.contains("transfer") || normalized.contains("airport") {
        "transfer".to_string()
    } else if normalized.contains("hotel") {
        "hotel".to_string()
    } else if normalized.contains("translation") {
        "translation_support".to_string()
    } else {
        "other".to_string()
    }
}

pub(super) fn normalize_optional_text(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(super) fn can_patient_cancel_service(row: &sqlx::postgres::PgRow) -> bool {
    row.try_get::<String, _>("request_source")
        .map(|value| value == "patient_portal")
        .unwrap_or(false)
        && row
            .try_get::<String, _>("status")
            .map(|value| value == "planned")
            .unwrap_or(false)
        && row
            .try_get::<Option<String>, _>("booking_reference")
            .unwrap_or_default()
            .is_none()
}

pub(super) fn build_portal_service_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let (details_kind, details) = details::details_json(row);
    serde_json::json!({
        "details_kind": details_kind,
        "details": details,
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
        "appointment_title": row.try_get::<Option<String>, _>("appointment_title").unwrap_or_default(),
        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "provider_service_id": row.try_get::<Option<Uuid>, _>("provider_service_id").unwrap_or_default(),
        "provider_service_name": row.try_get::<Option<String>, _>("provider_service_name").unwrap_or_default(),
        "assigned_concierge_name": row.try_get::<Option<String>, _>("assigned_concierge_name").unwrap_or_default(),
        "service_kind": row.try_get::<String, _>("service_kind").unwrap_or_default(),
        "taxonomy_node_id": row.try_get::<Option<Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
        "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
        "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
        "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
        "title": row.try_get::<String, _>("title").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "booking_reference": row.try_get::<Option<String>, _>("booking_reference").unwrap_or_default(),
        "vendor_name": row.try_get::<Option<String>, _>("vendor_name").unwrap_or_default(),
        "service_address": row.try_get::<Option<String>, _>("service_address").unwrap_or_default(),
        "starts_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "ends_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "patient_note": row.try_get::<Option<String>, _>("patient_request_note").unwrap_or_default(),
        "patient_budget": row.try_get::<Option<rust_decimal::Decimal>, _>("patient_budget").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "patient_visible_note": row.try_get::<Option<String>, _>("patient_visible_note").unwrap_or_default(),
        "request_source": row.try_get::<String, _>("request_source").unwrap_or_else(|_| "staff".to_string()),
        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "can_cancel": can_patient_cancel_service(row),
    })
}

pub(super) fn build_service_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let patient_name = format!(
        "{} {}",
        row.try_get::<String, _>("first_name").unwrap_or_default(),
        row.try_get::<String, _>("last_name").unwrap_or_default()
    );

    let mut service = serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
        "patient_name": patient_name,
        "patient_pid": row.try_get::<String, _>("patient_code").unwrap_or_default(),
        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
        "appointment_title": row.try_get::<Option<String>, _>("appointment_title").unwrap_or_default(),
        "order_id": row.try_get::<Option<Uuid>, _>("linked_order_id").unwrap_or_default(),
        "order_number": row.try_get::<Option<String>, _>("linked_order_number").unwrap_or_default(),
        "order_linked_directly": row.try_get::<Option<Uuid>, _>("direct_order_id").unwrap_or_default().is_some(),
        "task_eligible": row.try_get::<bool, _>("task_eligible").unwrap_or(false),
        "linked_task_id": row.try_get::<Option<Uuid>, _>("linked_task_id").unwrap_or_default(),
        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "provider_service_id": row.try_get::<Option<Uuid>, _>("provider_service_id").unwrap_or_default(),
        "provider_service_name": row.try_get::<Option<String>, _>("provider_service_name").unwrap_or_default(),
        "assigned_concierge_id": row.try_get::<Option<Uuid>, _>("assigned_concierge_id").unwrap_or_default(),
        "assigned_concierge_name": row.try_get::<Option<String>, _>("assigned_concierge_name").unwrap_or_default(),
        "service_kind": row.try_get::<String, _>("service_kind").unwrap_or_default(),
        "taxonomy_node_id": row.try_get::<Option<Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
        "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
        "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
        "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
        "title": row.try_get::<String, _>("title").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "booking_reference": row.try_get::<Option<String>, _>("booking_reference").unwrap_or_default(),
        "vendor_name": row.try_get::<Option<String>, _>("vendor_name").unwrap_or_default(),
        "vendor_contact": row.try_get::<Option<String>, _>("vendor_contact").unwrap_or_default(),
        "service_address": row.try_get::<Option<String>, _>("service_address").unwrap_or_default(),
        "starts_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "ends_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("ends_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "cost_estimate": row.try_get::<Option<rust_decimal::Decimal>, _>("cost_estimate").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "actual_cost": row.try_get::<Option<rust_decimal::Decimal>, _>("actual_cost").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "quantity": row.try_get::<rust_decimal::Decimal, _>("quantity").map(|value| value.round_commercial(2).normalize().to_string()).unwrap_or_else(|_| "1".to_string()),
        "unit_price": row.try_get::<Option<rust_decimal::Decimal>, _>("unit_price").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "billing_status": row.try_get::<String, _>("billing_status").unwrap_or_default(),
        "key_status": row.try_get::<Option<String>, _>("key_status").unwrap_or_default(),
        "key_responsible_user_id": row.try_get::<Option<Uuid>, _>("key_responsible_user_id").unwrap_or_default(),
        "key_responsible_user_name": row.try_get::<Option<String>, _>("key_responsible_user_name").unwrap_or_default(),
        "key_status_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("key_status_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "service_notes": row.try_get::<Option<String>, _>("service_notes").unwrap_or_default(),
        "patient_note": row.try_get::<Option<String>, _>("patient_request_note").unwrap_or_default(),
        "patient_budget": row.try_get::<Option<rust_decimal::Decimal>, _>("patient_budget").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "patient_visible_note": row.try_get::<Option<String>, _>("patient_visible_note").unwrap_or_default(),
        "billing_notes": row.try_get::<Option<String>, _>("billing_notes").unwrap_or_default(),
        "request_source": row.try_get::<String, _>("request_source").unwrap_or_else(|_| "staff".to_string()),
        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "billed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("billed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "billing_reversed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("billing_reversed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "billing_reversal_reason": row.try_get::<Option<String>, _>("billing_reversal_reason").unwrap_or_default(),
        "billing_reversal_order_leistung_id": row.try_get::<Option<Uuid>, _>("billing_reversal_order_leistung_id").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    });
    let (details_kind, details) = details::details_json(row);
    if let Some(object) = service.as_object_mut() {
        object.insert("details_kind".to_string(), details_kind);
        object.insert("details".to_string(), details);
    }
    service
}

#[derive(Clone, Copy, Default)]
pub(super) struct ServiceRedaction {
    pub(super) medical_appointment: bool,
    pub(super) medical_provider: bool,
    /// The concierge reads the logistics of a medical visit (owner decisions
    /// 2026-12-19 and 2026-12-20), so the name of a service bound to one and
    /// the name of that visit stay readable for this role. Notes and details
    /// of the service stay closed and unchangeable as for the other roles.
    pub(super) medical_appointment_named: bool,
}

/// Whether the role reads the names on a service bound to an appointment of
/// this type. Only the concierge, only the type `medical`.
pub(super) fn reads_medical_appointment_service_names(
    role: Role,
    appointment_type: Option<&str>,
) -> bool {
    role == Role::Concierge && appointment_type == Some("medical")
}

impl ServiceRedaction {
    pub(super) fn hides_appointment_names(self) -> bool {
        self.medical_appointment && !self.medical_appointment_named
    }

    pub(super) fn hides_notes(self) -> bool {
        self.medical_appointment || self.medical_provider
    }
}

pub(super) fn visible_patch<'a>(
    patch: &'a NullablePatchValue,
    hidden: bool,
    unchanged: &'a NullablePatchValue,
) -> &'a NullablePatchValue {
    if hidden { unchanged } else { patch }
}

pub(super) fn service_redaction_for_role(
    row: &sqlx::postgres::PgRow,
    role: Role,
) -> ServiceRedaction {
    if role.can_see_medical_data() {
        return ServiceRedaction::default();
    }
    let has_appointment = row
        .try_get::<Option<Uuid>, _>("appointment_id")
        .unwrap_or_default()
        .is_some();
    let appointment_type = row
        .try_get::<Option<String>, _>("linked_appointment_type")
        .unwrap_or_default();
    let has_provider = row
        .try_get::<Option<Uuid>, _>("provider_id")
        .unwrap_or_default()
        .is_some();
    let provider_type = row
        .try_get::<Option<String>, _>("linked_provider_type")
        .unwrap_or_default();
    ServiceRedaction {
        medical_appointment: has_appointment && appointment_type.as_deref() != Some("non_medical"),
        medical_provider: has_provider && provider_type.as_deref() != Some("non_medical"),
        medical_appointment_named: has_appointment
            && reads_medical_appointment_service_names(role, appointment_type.as_deref()),
    }
}

pub(super) fn build_service_json_for_role(
    row: &sqlx::postgres::PgRow,
    role: Role,
) -> serde_json::Value {
    let mut value = build_service_json(row);
    let redaction = service_redaction_for_role(row, role);

    let Some(service) = value.as_object_mut() else {
        return value;
    };
    service.insert(
        "title_redacted".to_string(),
        serde_json::Value::Bool(redaction.hides_appointment_names() || redaction.medical_provider),
    );
    if redaction.hides_appointment_names() {
        service.insert(
            "title".to_string(),
            serde_json::Value::String("Service request".to_string()),
        );
        service.insert("appointment_title".to_string(), serde_json::Value::Null);
    }

    if redaction.hides_notes() {
        for field in [
            "service_notes",
            "patient_note",
            "patient_visible_note",
            "details_kind",
        ] {
            service.insert(field.to_string(), serde_json::Value::Null);
        }
        service.insert("details".to_string(), serde_json::json!({}));
    }

    if redaction.medical_provider {
        service.insert(
            "title".to_string(),
            serde_json::Value::String("Service request".to_string()),
        );
        for field in [
            "provider_id",
            "provider_name",
            "provider_service_id",
            "provider_service_name",
            "vendor_name",
            "vendor_contact",
            "booking_reference",
            "service_address",
            "taxonomy_node_id",
            "taxonomy_node_code",
            "taxonomy_node_name_de",
            "taxonomy_node_name_ru",
        ] {
            service.insert(field.to_string(), serde_json::Value::Null);
        }
    }

    value
}

pub(super) fn build_service_json_for_actor(
    row: &sqlx::postgres::PgRow,
    auth: &AuthUser,
) -> serde_json::Value {
    let mut value = build_service_json_for_role(row, auth.role);
    let state = service_tasks::ServiceTaskState::from_row(row);
    let task_eligible = row.try_get::<bool, _>("task_eligible").unwrap_or(false);
    let mut allowed_statuses = if state.linked_task_id.is_none() && !task_eligible {
        standalone_allowed_statuses(auth, &state.service_status)
    } else {
        service_tasks::allowed_service_statuses(auth, &state.facts())
    };
    if state.service_status != "completed" && completion_blocking_start(row).is_some() {
        allowed_statuses.retain(|status| status != "completed");
    }
    let has_posted_receipt = row
        .try_get::<bool, _>("has_posted_receipt")
        .unwrap_or(false);
    let receipt_locked = has_posted_receipt && service_tasks::posted_receipt_locks(auth.role);
    if receipt_locked && state.service_status != "cancelled" {
        allowed_statuses.retain(|status| status != "cancelled");
    }
    if let Some(service) = value.as_object_mut() {
        service.insert(
            "has_posted_receipt".to_string(),
            serde_json::json!(has_posted_receipt),
        );
        service.insert(
            "linked_task_status".to_string(),
            serde_json::json!(
                row.try_get::<Option<String>, _>("linked_task_status")
                    .unwrap_or_default()
            ),
        );
        service.insert(
            "allowed_statuses".to_string(),
            serde_json::json!(allowed_statuses),
        );
        service.insert(
            "allowed_billing_statuses".to_string(),
            serde_json::json!(service_tasks::allowed_billing_statuses(
                auth.role,
                &state.service_status,
                &state.billing_status,
            )),
        );
        service.insert(
            "financial_locked".to_string(),
            serde_json::json!(
                service_tasks::is_financially_locked(&state.billing_status) || receipt_locked
            ),
        );
        service.insert(
            "booking_decision_required_at".to_string(),
            serde_json::json!(
                row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(
                    "booking_decision_required_at"
                )
                .unwrap_or_default()
                .map(|value| value.to_rfc3339())
            ),
        );
        service.insert(
            "linked_appointment_status".to_string(),
            serde_json::json!(
                row.try_get::<Option<String>, _>("linked_appointment_status")
                    .unwrap_or_default()
            ),
        );
    }
    value
}

pub(super) fn completion_blocking_start(
    row: &sqlx::postgres::PgRow,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let starts_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
        .ok()
        .flatten()?;
    service_tasks::completion_precedes_start(starts_at, app_time::today()).then_some(starts_at)
}

pub(super) fn standalone_allowed_statuses(auth: &AuthUser, current: &str) -> Vec<String> {
    let mut allowed = vec![current.to_string()];
    if !matches!(
        auth.role,
        Role::Ceo | Role::PatientManager | Role::Concierge
    ) {
        return allowed;
    }
    let can_reopen = matches!(auth.role, Role::Ceo | Role::PatientManager);
    for target in ["planned", "in_service", "completed", "cancelled"] {
        if target != current && is_allowed_service_status_transition(current, target, can_reopen) {
            allowed.push(target.to_string());
        }
    }
    allowed
}

pub(super) fn build_key_event_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "task_id": row.try_get::<Uuid, _>("task_id").unwrap_or_default(),
        "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
        "action": row.try_get::<String, _>("action").unwrap_or_default(),
        "responsible_user_id": row.try_get::<Uuid, _>("responsible_user_id").unwrap_or_default(),
        "responsible_user_name": row.try_get::<String, _>("responsible_user_name").unwrap_or_default(),
        "occurred_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("occurred_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
        "recorded_by": row.try_get::<Uuid, _>("recorded_by").unwrap_or_default(),
        "recorded_by_name": row.try_get::<String, _>("recorded_by_name").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

pub(super) fn build_partner_interaction_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "task_id": row.try_get::<Uuid, _>("task_id").unwrap_or_default(),
        "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
        "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
        "channel": row.try_get::<String, _>("channel").unwrap_or_default(),
        "direction": row.try_get::<String, _>("direction").unwrap_or_default(),
        "outcome": row.try_get::<String, _>("outcome").unwrap_or_default(),
        "occurred_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("occurred_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "contact_person": row.try_get::<Option<String>, _>("contact_person").unwrap_or_default(),
        "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
        "quoted_cost": row.try_get::<Option<rust_decimal::Decimal>, _>("quoted_cost").unwrap_or_default().map(|value| value.round_cents().to_string()),
        "quoted_currency": row.try_get::<Option<String>, _>("quoted_currency").unwrap_or_default(),
        "applied_as_cost_estimate_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("applied_as_cost_estimate_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "applied_by": row.try_get::<Option<Uuid>, _>("applied_by").unwrap_or_default(),
        "applied_by_name": row.try_get::<Option<String>, _>("applied_by_name").unwrap_or_default(),
        "recorded_by": row.try_get::<Uuid, _>("recorded_by").unwrap_or_default(),
        "recorded_by_name": row.try_get::<String, _>("recorded_by_name").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

pub(super) async fn load_patient_label(state: &AppState, patient_id: Uuid) -> Option<String> {
    sqlx::query(
        r#"SELECT patient_id, trim(concat_ws(' ', first_name, last_name)) AS patient_name
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|row| {
        let pid = row.try_get::<String, _>("patient_id").unwrap_or_default();
        let name = row.try_get::<String, _>("patient_name").unwrap_or_default();
        if pid.is_empty() {
            name
        } else if name.is_empty() {
            pid
        } else {
            format!("{pid} · {name}")
        }
    })
}
