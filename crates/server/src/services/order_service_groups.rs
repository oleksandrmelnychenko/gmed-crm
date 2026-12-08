use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::money::CommercialRounding;

#[derive(Debug, Serialize)]
pub struct GeneratedServiceGroupLines {
    pub generated_count: u64,
    pub updated_count: u64,
    pub skipped_duplicate_count: u64,
    pub leistung_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct ServiceGroupLinePreview {
    pub participant_id: Uuid,
    pub provider_id: Uuid,
    pub provider_name: String,
    pub doctor_id: Uuid,
    pub doctor_name: String,
    pub description: String,
    pub quantity: String,
    pub unit_price: String,
    pub currency: String,
    pub vat_rate: String,
    pub existing_leistung_id: Option<Uuid>,
    pub action: String,
}

#[derive(Debug, Serialize)]
pub struct ServiceGroupLinePreviewSummary {
    pub generate_count: u64,
    pub update_count: u64,
    pub skip_duplicate_count: u64,
    pub override_duplicates: bool,
    pub lines: Vec<ServiceGroupLinePreview>,
}

struct ServiceGroupDefaults {
    order_id: Uuid,
    group_title: String,
    agency_service_id: Option<Uuid>,
    agency_service_price_version_id: Option<Uuid>,
    quantity: Decimal,
    unit_price: Decimal,
    currency: String,
    vat_rate: Decimal,
    tax_profile_id: Option<Uuid>,
    vat_source: String,
}

struct ServiceGroupParticipant {
    id: Uuid,
    provider_id: Uuid,
    provider_name: String,
    doctor_id: Uuid,
    doctor_name: String,
    quantity_override: Option<Decimal>,
    unit_price_override: Option<Decimal>,
    description_override: Option<String>,
}

/// German note of a line generated from a multi-doctor service group; the
/// notes travel to the order documents (UI: `service-line-notes.ts`).
pub const SERVICE_GROUP_LINE_NOTE: &str = "Aus der Leistungsgruppe mit mehreren Ärzten erstellt";

/// Why generating the lines of a service group stopped.
#[derive(Debug)]
pub enum ServiceGroupLinesError {
    Database(sqlx::Error),
    /// The lines would change the terms of an order the client signed and
    /// the reset of the signature was not confirmed (409, QA C3-01).
    SignedTermsChange(axum::response::Response),
    /// A completed or cancelled order takes no new planned work (409).
    OrderClosed,
    /// A paused order takes no new planned work either (409, QA T2-34).
    OrderPaused,
    /// Amounts of the group outside the rules of a service line (422).
    InvalidLine(&'static str),
}

impl From<sqlx::Error> for ServiceGroupLinesError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// The amounts of a line generated from a service group, under the rules and
/// rounding of a line added by hand (`add_leistung`, QA 2026-10-31). The
/// message says what is wrong.
pub fn service_line_amounts(
    quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
) -> Result<(Decimal, Decimal, Decimal), &'static str> {
    if quantity <= Decimal::ZERO {
        return Err("Service quantity must be greater than zero");
    }
    if unit_price < Decimal::ZERO {
        return Err("Service unit price cannot be negative");
    }
    if vat_rate < Decimal::ZERO || vat_rate > Decimal::ONE_HUNDRED {
        return Err("Service VAT rate must be between 0 and 100");
    }
    let quantity = quantity.round_commercial(4);
    if quantity <= Decimal::ZERO {
        return Err("Service quantity is below the supported precision");
    }
    let unit_price = unit_price.round_cents();
    let maximum_service_total = Decimal::new(999_999_999_999, 2);
    if quantity > Decimal::new(1_000_000, 0)
        || unit_price > maximum_service_total
        || quantity * unit_price > maximum_service_total
    {
        return Err("Service quantity or price is outside the supported amount range");
    }
    Ok((quantity, unit_price, vat_rate.round_commercial(2)))
}

pub async fn generate_order_service_group_lines(
    pool: &gmed_db::DbPool,
    group_id: Uuid,
    override_duplicates: bool,
) -> Result<GeneratedServiceGroupLines, sqlx::Error> {
    match generate_order_service_group_lines_checked(
        pool,
        group_id,
        override_duplicates,
        false,
        None,
    )
    .await
    {
        Ok(summary) => Ok(summary),
        Err(ServiceGroupLinesError::Database(error)) => Err(error),
        Err(ServiceGroupLinesError::SignedTermsChange(_)) => Err(sqlx::Error::Protocol(
            crate::routes::orders::client_terms::SIGNED_TERMS_CHANGE.to_string(),
        )),
        Err(ServiceGroupLinesError::OrderClosed) => Err(sqlx::Error::Protocol(
            "order_closed_for_new_services".to_string(),
        )),
        Err(ServiceGroupLinesError::OrderPaused) => {
            Err(sqlx::Error::Protocol("order_paused".to_string()))
        }
        Err(ServiceGroupLinesError::InvalidLine(message)) => {
            Err(sqlx::Error::Protocol(message.to_string()))
        }
    }
}

/// Generates the lines of a service group. New or rewritten lines change the
/// terms of the order: on an order the client signed they need
/// `confirm_signature_reset`, which resets the order signatures
/// (`routes/orders/client_terms.rs`).
pub async fn generate_order_service_group_lines_checked(
    pool: &gmed_db::DbPool,
    group_id: Uuid,
    override_duplicates: bool,
    confirm_signature_reset: bool,
    actor: Option<Uuid>,
) -> Result<GeneratedServiceGroupLines, ServiceGroupLinesError> {
    use crate::routes::orders::client_terms;

    let mut tx = pool.begin().await?;

    let group = sqlx::query(
        r#"SELECT id, order_id, group_title, agency_service_id,
                  agency_service_price_version_id, quantity, unit_price,
                  currency, vat_rate, tax_profile_id, vat_source
           FROM order_service_groups
           WHERE id = $1
             AND status <> 'cancelled'
           FOR UPDATE"#,
    )
    .bind(group_id)
    .fetch_one(&mut *tx)
    .await
    .map(|row| ServiceGroupDefaults {
        order_id: row.try_get("order_id").unwrap_or_default(),
        group_title: row.try_get("group_title").unwrap_or_default(),
        agency_service_id: row.try_get("agency_service_id").unwrap_or_default(),
        agency_service_price_version_id: row
            .try_get("agency_service_price_version_id")
            .unwrap_or_default(),
        quantity: row.try_get("quantity").unwrap_or(Decimal::ONE),
        unit_price: row.try_get("unit_price").unwrap_or(Decimal::ZERO),
        currency: row
            .try_get("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        vat_rate: row.try_get("vat_rate").unwrap_or(Decimal::ZERO),
        tax_profile_id: row.try_get("tax_profile_id").unwrap_or_default(),
        vat_source: row
            .try_get("vat_source")
            .unwrap_or_else(|_| "manual".to_string()),
    })?;
    let terms_before = client_terms::lock_before(&mut tx, group.order_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    // Read under the row lock: a cancellation running now is seen.
    let order_status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(group.order_id)
        .fetch_one(&mut *tx)
        .await?;
    if matches!(order_status.as_str(), "completed" | "cancelled") {
        return Err(ServiceGroupLinesError::OrderClosed);
    }
    if order_status == "paused" {
        return Err(ServiceGroupLinesError::OrderPaused);
    }

    let participants = sqlx::query(
        r#"SELECT participant.id,
                  participant.provider_id,
                  provider.name AS provider_name,
                  participant.doctor_id,
                  doctor.name AS doctor_name,
                  participant.quantity_override,
                  participant.unit_price_override,
                  participant.description_override
           FROM order_service_group_participants participant
           JOIN providers provider ON provider.id = participant.provider_id
           JOIN provider_doctors doctor ON doctor.id = participant.doctor_id
           WHERE participant.service_group_id = $1
             AND participant.is_active = true
           ORDER BY doctor.name"#,
    )
    .bind(group_id)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|row| ServiceGroupParticipant {
        id: row.try_get("id").unwrap_or_default(),
        provider_id: row.try_get("provider_id").unwrap_or_default(),
        provider_name: row.try_get("provider_name").unwrap_or_default(),
        doctor_id: row.try_get("doctor_id").unwrap_or_default(),
        doctor_name: row.try_get("doctor_name").unwrap_or_default(),
        quantity_override: row.try_get("quantity_override").unwrap_or_default(),
        unit_price_override: row.try_get("unit_price_override").unwrap_or_default(),
        description_override: row.try_get("description_override").unwrap_or_default(),
    })
    .collect::<Vec<_>>();

    let mut summary = GeneratedServiceGroupLines {
        generated_count: 0,
        updated_count: 0,
        skipped_duplicate_count: 0,
        leistung_ids: Vec::new(),
    };

    for participant in participants {
        let existing_id = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT id
               FROM order_leistungen
               WHERE source_service_group_participant_id = $1
                 AND status <> 'cancelled'
               ORDER BY created_at DESC, id DESC
               LIMIT 1"#,
        )
        .bind(participant.id)
        .fetch_optional(&mut *tx)
        .await?;

        let description = participant
            .description_override
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                format!(
                    "{} - {} ({})",
                    group.group_title, participant.doctor_name, participant.provider_name
                )
            });
        let (quantity, unit_price, vat_rate) = service_line_amounts(
            participant.quantity_override.unwrap_or(group.quantity),
            participant.unit_price_override.unwrap_or(group.unit_price),
            group.vat_rate,
        )
        .map_err(ServiceGroupLinesError::InvalidLine)?;
        let agency_service_price_version_id = participant
            .unit_price_override
            .is_none()
            .then_some(group.agency_service_price_version_id)
            .flatten();

        if let Some(existing_id) = existing_id {
            sqlx::query(
                r#"UPDATE order_service_group_participants
                   SET generated_leistung_id = $2
                   WHERE id = $1
                     AND generated_leistung_id IS DISTINCT FROM $2"#,
            )
            .bind(participant.id)
            .bind(existing_id)
            .execute(&mut *tx)
            .await?;

            if !override_duplicates {
                summary.skipped_duplicate_count += 1;
                summary.leistung_ids.push(existing_id);
                continue;
            }

            // Only a still planned line takes the regenerated terms; a
            // delivered, approved, invoiced or cancelled line keeps the terms
            // it was delivered and billed on and counts as a skipped duplicate.
            let rewritten = sqlx::query(
                r#"UPDATE order_leistungen
                   SET description = $2,
                       quantity = $3,
                       unit_price = $4,
                       currency = $5,
                       vat_rate = $6,
                       provider_id = $7,
                       doctor_id = $8,
                       agency_service_id = $9,
                       agency_service_price_version_id = $10,
                       tax_profile_id = $11,
                       vat_source = $12,
                       source_service_group_id = $13,
                       notes = $14
                   WHERE id = $1 AND status = 'planned'"#,
            )
            .bind(existing_id)
            .bind(description)
            .bind(quantity)
            .bind(unit_price)
            .bind(&group.currency)
            .bind(vat_rate)
            .bind(participant.provider_id)
            .bind(participant.doctor_id)
            .bind(group.agency_service_id)
            .bind(agency_service_price_version_id)
            .bind(group.tax_profile_id)
            .bind(&group.vat_source)
            .bind(group_id)
            .bind(SERVICE_GROUP_LINE_NOTE)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if rewritten > 0 {
                summary.updated_count += 1;
            } else {
                summary.skipped_duplicate_count += 1;
            }
            summary.leistung_ids.push(existing_id);
            continue;
        }

        let leistung_id = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO order_leistungen (
                    order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                    is_cost_passthrough, provider_id, doctor_id, agency_service_id,
                    agency_service_price_version_id, tax_profile_id, vat_source,
                    source_service_group_id,
                    source_service_group_participant_id, notes
               ) VALUES (
                    $1, (SELECT patient_id FROM orders WHERE id = $1), $2, $3, $4, $5, $6,
                    false, $7, $8, $9,
                    $10, $11, $12, $13,
                    $14, $15
               )
               RETURNING id"#,
        )
        .bind(group.order_id)
        .bind(description)
        .bind(quantity)
        .bind(unit_price)
        .bind(&group.currency)
        .bind(vat_rate)
        .bind(participant.provider_id)
        .bind(participant.doctor_id)
        .bind(group.agency_service_id)
        .bind(agency_service_price_version_id)
        .bind(group.tax_profile_id)
        .bind(&group.vat_source)
        .bind(group_id)
        .bind(participant.id)
        .bind(SERVICE_GROUP_LINE_NOTE)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query(
            r#"UPDATE order_service_group_participants
               SET generated_leistung_id = $2
               WHERE id = $1"#,
        )
        .bind(participant.id)
        .bind(leistung_id)
        .execute(&mut *tx)
        .await?;

        summary.generated_count += 1;
        summary.leistung_ids.push(leistung_id);
    }

    if summary.generated_count > 0 || summary.updated_count > 0 {
        sqlx::query(
            r#"UPDATE order_service_groups
               SET status = 'generated',
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(group_id)
        .execute(&mut *tx)
        .await?;
    }

    crate::routes::orders::sync_order_total_estimated(&mut tx, group.order_id).await?;
    match client_terms::settle(
        &mut tx,
        group.order_id,
        &terms_before,
        confirm_signature_reset,
        actor,
        "service_group_lines",
    )
    .await
    {
        Ok(_) => {}
        Err(client_terms::TermsError::Refused(response)) => {
            return Err(ServiceGroupLinesError::SignedTermsChange(response));
        }
        Err(client_terms::TermsError::Database(error)) => return Err(error.into()),
    }

    tx.commit().await?;
    Ok(summary)
}

pub async fn preview_order_service_group_lines(
    pool: &gmed_db::DbPool,
    group_id: Uuid,
    override_duplicates: bool,
) -> Result<ServiceGroupLinePreviewSummary, sqlx::Error> {
    let group = sqlx::query(
        r#"SELECT id, order_id, group_title, agency_service_id,
                  agency_service_price_version_id, quantity, unit_price,
                  currency, vat_rate, tax_profile_id, vat_source
           FROM order_service_groups
           WHERE id = $1
             AND status <> 'cancelled'"#,
    )
    .bind(group_id)
    .fetch_one(pool)
    .await
    .map(|row| ServiceGroupDefaults {
        order_id: row.try_get("order_id").unwrap_or_default(),
        group_title: row.try_get("group_title").unwrap_or_default(),
        agency_service_id: row.try_get("agency_service_id").unwrap_or_default(),
        agency_service_price_version_id: row
            .try_get("agency_service_price_version_id")
            .unwrap_or_default(),
        quantity: row.try_get("quantity").unwrap_or(Decimal::ONE),
        unit_price: row.try_get("unit_price").unwrap_or(Decimal::ZERO),
        currency: row
            .try_get("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        vat_rate: row.try_get("vat_rate").unwrap_or(Decimal::ZERO),
        tax_profile_id: row.try_get("tax_profile_id").unwrap_or_default(),
        vat_source: row
            .try_get("vat_source")
            .unwrap_or_else(|_| "manual".to_string()),
    })?;

    let rows = sqlx::query(
        r#"SELECT participant.id,
                  participant.provider_id,
                  provider.name AS provider_name,
                  participant.doctor_id,
                  doctor.name AS doctor_name,
                  participant.quantity_override,
                  participant.unit_price_override,
                  participant.description_override,
                  leistung.id AS existing_leistung_id,
                  leistung.status AS existing_leistung_status
           FROM order_service_group_participants participant
           JOIN providers provider ON provider.id = participant.provider_id
           JOIN provider_doctors doctor ON doctor.id = participant.doctor_id
           LEFT JOIN LATERAL (
               SELECT l.id, l.status
               FROM order_leistungen l
               WHERE l.source_service_group_participant_id = participant.id
                 AND l.status <> 'cancelled'
               ORDER BY l.created_at DESC, l.id DESC
               LIMIT 1
           ) leistung ON true
           WHERE participant.service_group_id = $1
             AND participant.is_active = true
           ORDER BY doctor.name"#,
    )
    .bind(group_id)
    .fetch_all(pool)
    .await?;

    let mut summary = ServiceGroupLinePreviewSummary {
        generate_count: 0,
        update_count: 0,
        skip_duplicate_count: 0,
        override_duplicates,
        lines: Vec::with_capacity(rows.len()),
    };

    for row in rows {
        let participant = ServiceGroupParticipant {
            id: row.try_get("id").unwrap_or_default(),
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            provider_name: row.try_get("provider_name").unwrap_or_default(),
            doctor_id: row.try_get("doctor_id").unwrap_or_default(),
            doctor_name: row.try_get("doctor_name").unwrap_or_default(),
            quantity_override: row.try_get("quantity_override").unwrap_or_default(),
            unit_price_override: row.try_get("unit_price_override").unwrap_or_default(),
            description_override: row.try_get("description_override").unwrap_or_default(),
        };
        let existing_leistung_id = row
            .try_get::<Option<Uuid>, _>("existing_leistung_id")
            .unwrap_or_default();
        let existing_leistung_status = row
            .try_get::<Option<String>, _>("existing_leistung_status")
            .unwrap_or_default();
        let action = generation_action(
            existing_leistung_id,
            existing_leistung_status.as_deref(),
            override_duplicates,
        );
        match action {
            "generate" => summary.generate_count += 1,
            "update" => summary.update_count += 1,
            "skip_duplicate" => summary.skip_duplicate_count += 1,
            _ => {}
        }
        let quantity = participant.quantity_override.unwrap_or(group.quantity);
        let unit_price = participant.unit_price_override.unwrap_or(group.unit_price);
        summary.lines.push(ServiceGroupLinePreview {
            participant_id: participant.id,
            provider_id: participant.provider_id,
            provider_name: participant.provider_name.clone(),
            doctor_id: participant.doctor_id,
            doctor_name: participant.doctor_name.clone(),
            description: participant_description(&group, &participant),
            quantity: decimal_json(quantity),
            unit_price: decimal_json(unit_price),
            currency: group.currency.clone(),
            vat_rate: decimal_json(group.vat_rate),
            existing_leistung_id,
            action: action.to_string(),
        });
    }

    Ok(summary)
}

fn generation_action(
    existing_leistung_id: Option<Uuid>,
    existing_leistung_status: Option<&str>,
    override_duplicates: bool,
) -> &'static str {
    match (
        existing_leistung_id,
        existing_leistung_status,
        override_duplicates,
    ) {
        (Some(_), Some("planned") | None, true) => "update",
        (Some(_), _, _) => "skip_duplicate",
        (None, _, _) => "generate",
    }
}

fn participant_description(
    group: &ServiceGroupDefaults,
    participant: &ServiceGroupParticipant,
) -> String {
    participant
        .description_override
        .as_ref()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            format!(
                "{} - {} ({})",
                group.group_title, participant.doctor_name, participant.provider_name
            )
        })
}

fn decimal_json(value: Decimal) -> String {
    value.round_commercial(2).normalize().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_action_skips_existing_lines_by_default() {
        let existing_id = Uuid::new_v4();

        assert_eq!(
            generation_action(Some(existing_id), Some("planned"), false),
            "skip_duplicate"
        );
        assert_eq!(
            generation_action(Some(existing_id), Some("planned"), true),
            "update"
        );
        assert_eq!(
            generation_action(Some(existing_id), Some("delivered"), true),
            "skip_duplicate"
        );
        assert_eq!(
            generation_action(Some(existing_id), Some("invoiced"), true),
            "skip_duplicate"
        );
        assert_eq!(generation_action(None, None, false), "generate");
    }

    #[test]
    fn service_line_amounts_follow_the_rules_of_a_manual_line() {
        let dec = |value: &str| value.parse::<Decimal>().unwrap();
        assert_eq!(
            service_line_amounts(dec("1.23456"), dec("100.005"), dec("19.004")),
            Ok((dec("1.2346"), dec("100.01"), dec("19.00")))
        );
        for (quantity, price, vat) in [
            ("0", "100", "19"),
            ("-1", "100", "19"),
            ("0.00001", "100", "19"),
            ("1", "-0.01", "19"),
            ("1", "100", "100.01"),
            ("1", "100", "-1"),
            ("1000001", "1", "19"),
            ("2", "9999999999.99", "19"),
        ] {
            assert!(
                service_line_amounts(dec(quantity), dec(price), dec(vat)).is_err(),
                "{quantity} x {price} at {vat}"
            );
        }
    }

    #[test]
    fn participant_description_uses_override_when_present() {
        let group = ServiceGroupDefaults {
            order_id: Uuid::new_v4(),
            group_title: "Tumor board".to_string(),
            agency_service_id: None,
            agency_service_price_version_id: None,
            quantity: Decimal::ONE,
            unit_price: Decimal::new(120, 0),
            currency: "EUR".to_string(),
            vat_rate: Decimal::new(19, 0),
            tax_profile_id: None,
            vat_source: "manual".to_string(),
        };
        let participant = ServiceGroupParticipant {
            id: Uuid::new_v4(),
            provider_id: Uuid::new_v4(),
            provider_name: "Clinic Mitte".to_string(),
            doctor_id: Uuid::new_v4(),
            doctor_name: "Dr. Two".to_string(),
            quantity_override: None,
            unit_price_override: None,
            description_override: Some("Custom split line".to_string()),
        };

        assert_eq!(
            participant_description(&group, &participant),
            "Custom split line"
        );
    }
}
