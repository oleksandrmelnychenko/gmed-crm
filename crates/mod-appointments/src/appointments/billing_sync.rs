use super::*;

pub(super) async fn load_interpreter_hours_catalog_item(
    state: &AppState,
    service_date: chrono::NaiveDate,
) -> Result<Option<AgencyServiceBillingItem>, sqlx::Error> {
    load_agency_service_catalog_item(state, INTERPRETER_HOURS_SERVICE_KEY, service_date).await
}

pub(super) async fn load_medical_treatment_organization_catalog_item(
    state: &AppState,
    service_date: chrono::NaiveDate,
) -> Result<Option<AgencyServiceBillingItem>, sqlx::Error> {
    load_agency_service_catalog_item(
        state,
        MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY,
        service_date,
    )
    .await
}

pub(super) async fn load_agency_service_catalog_item(
    state: &AppState,
    service_key: &str,
    service_date: chrono::NaiveDate,
) -> Result<Option<AgencyServiceBillingItem>, sqlx::Error> {
    sqlx::query(
        r#"SELECT catalog.id, price.id AS price_version_id,
                  catalog.service_key, catalog.service_name,
                  COALESCE(price.unit_price, catalog.unit_price) AS unit_price,
                  COALESCE(price.currency, catalog.currency) AS currency,
                  COALESCE(price.vat_rate, catalog.vat_rate) AS vat_rate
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
           WHERE catalog.service_key = $1
             AND catalog.is_active = true
             AND (
                 price.id IS NOT NULL
                 OR (
                     catalog.valid_from <= $2
                     AND (catalog.valid_to IS NULL OR catalog.valid_to >= $2)
                 )
             )
           ORDER BY catalog.updated_at DESC
           LIMIT 1"#,
    )
    .bind(service_key)
    .bind(service_date)
    .fetch_optional(&state.db)
    .await
    .map(|row| {
        row.map(|row| AgencyServiceBillingItem {
            id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
            price_version_id: row
                .try_get::<Option<Uuid>, _>("price_version_id")
                .unwrap_or_default(),
            service_key: row.try_get::<String, _>("service_key").unwrap_or_default(),
            service_name: row.try_get::<String, _>("service_name").unwrap_or_default(),
            unit_price: row
                .try_get::<rust_decimal::Decimal, _>("unit_price")
                .unwrap_or(rust_decimal::Decimal::ZERO),
            currency: row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            vat_rate: row
                .try_get::<rust_decimal::Decimal, _>("vat_rate")
                .unwrap_or(rust_decimal::Decimal::ZERO),
        })
    })
}

pub(super) async fn sync_completed_medical_appointment_to_billing<D: AppointmentsDeps>(
    state: &AppState,
    created_by: Uuid,
    appointment_id: Uuid,
    deps: &D,
) -> Result<(), sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT a.order_id, a.patient_id, a.provider_id, a.doctor_id, a.title, a.date, a.status,
                  a.appointment_type, pr.name AS provider_name, d.name AS doctor_name,
                  o.status AS order_status
           FROM appointments a
           LEFT JOIN orders o ON o.id = a.order_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           WHERE a.id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await?;

    let Some(row) = row else {
        return Ok(());
    };

    let appointment_type: String = row.try_get("appointment_type").unwrap_or_default();
    let appointment_status: String = row.try_get("status").unwrap_or_default();
    if appointment_type != "medical" || appointment_status != "completed" {
        return Ok(());
    }

    let Some(order_id) = row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
    else {
        return Ok(());
    };
    let order_status: Option<String> = row.try_get("order_status").unwrap_or_default();
    if matches!(order_status.as_deref(), Some("completed" | "cancelled")) {
        return Ok(());
    }

    let appointment_date = row
        .try_get::<chrono::NaiveDate, _>("date")
        .unwrap_or_else(|_| berlin_today());
    let Some(catalog_item) =
        load_medical_treatment_organization_catalog_item(state, appointment_date).await?
    else {
        return Ok(());
    };

    let provider_id = row
        .try_get::<Option<Uuid>, _>("provider_id")
        .unwrap_or_default();
    let doctor_id = row
        .try_get::<Option<Uuid>, _>("doctor_id")
        .unwrap_or_default();
    let patient_id = row.try_get::<Uuid, _>("patient_id").unwrap_or_default();
    let appointment_title = row.try_get::<String, _>("title").unwrap_or_default();
    let provider_name = row
        .try_get::<Option<String>, _>("provider_name")
        .unwrap_or_default();
    let doctor_name = row
        .try_get::<Option<String>, _>("doctor_name")
        .unwrap_or_default();

    let mut context_notes = vec![
        format!("Termin: {appointment_title}"),
        format!("Datum: {}", appointment_date.format("%d.%m.%Y")),
    ];
    if let Some(provider_name) = provider_name.as_deref()
        && !provider_name.trim().is_empty()
    {
        context_notes.push(format!("Anbieter: {provider_name}"));
    }
    if let Some(doctor_name) = doctor_name.as_deref()
        && !doctor_name.trim().is_empty()
    {
        context_notes.push(format!("Arzt: {doctor_name}"));
    }

    if let Some(consumed) = consume_planned_treatment_organization_line(
        state,
        order_id,
        appointment_id,
        provider_id,
        doctor_id,
        &context_notes,
        &catalog_item,
        deps,
    )
    .await?
    {
        state.audit_sender.try_send(audit::domain_event(
            "consume_planned_medical_order_leistung".to_string(),
            Some(created_by),
            "order",
            Some(order_id),
            serde_json::json!({
                "patient_id": patient_id,
                "appointment_id": appointment_id,
                "order_leistung_id": consumed.leistung_id,
                "split_from_order_leistung_id": consumed.split_from,
                "remaining_planned_quantity": consumed
                    .remaining_planned_quantity
                    .map(|value| value.normalize().to_string()),
                "service_key": MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY,
                "provider_id": provider_id,
                "doctor_id": doctor_id,
            }),
        ));
        return Ok(());
    }

    if treatment_organization_already_covered(
        state,
        order_id,
        appointment_id,
        provider_id,
        doctor_id,
    )
    .await?
    {
        state.audit_sender.try_send(audit::domain_event(
            "medical_order_leistung_already_covered".to_string(),
            Some(created_by),
            "order",
            Some(order_id),
            serde_json::json!({
                "patient_id": patient_id,
                "appointment_id": appointment_id,
                "service_key": MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY,
            }),
        ));
        return Ok(());
    }

    let mut notes =
        vec!["Automatisch aus dem abgeschlossenen medizinischen Termin erstellt".to_string()];
    notes.extend(context_notes);

    let mut tx = state.db.begin().await?;
    let result = sqlx::query(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, provider_id, doctor_id, status, delivered_at, notes,
                source_medical_appointment_id, agency_service_id,
                agency_service_price_version_id
           ) VALUES (
                $1, $2, $3, 1, $4, $5, $6,
                false, $7, $8, 'delivered', now(), $9,
                $10, $11, $12
           )
           ON CONFLICT (source_medical_appointment_id)
               WHERE source_medical_appointment_id IS NOT NULL
           DO NOTHING"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(catalog_item.service_name.clone())
    .bind(catalog_item.unit_price)
    .bind(catalog_item.currency.clone())
    .bind(catalog_item.vat_rate)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(notes.join("\n"))
    .bind(appointment_id)
    .bind(catalog_item.id)
    .bind(catalog_item.price_version_id)
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() > 0 {
        deps.sync_order_total_estimated(&mut tx, order_id).await?;
    }
    tx.commit().await?;

    if result.rows_affected() > 0 {
        state.audit_sender.try_send(audit::domain_event(
            "auto_create_medical_order_leistung".to_string(),
            Some(created_by),
            "order",
            Some(order_id),
            serde_json::json!({
                "patient_id": patient_id,
                "appointment_id": appointment_id,
                "service_key": catalog_item.service_key,
                "provider_id": provider_id,
                "doctor_id": doctor_id,
            }),
        ));
    }

    Ok(())
}

pub(super) fn order_line_is_catalog_service_sql(
    key: &str,
    name: &str,
    price: &str,
    vat: &str,
) -> String {
    format!(
        r#"(COALESCE(ol.agency_service_key_snapshot, catalog.service_key) = {key}
            OR catalog.service_key = {key}
            OR (COALESCE(ol.agency_service_key_snapshot, catalog.service_key) IS NULL
                AND (LOWER(BTRIM(ol.description)) = LOWER(BTRIM({name}))
                     OR (ol.unit_price = {price} AND ol.vat_rate = {vat}))))"#
    )
}

pub(super) async fn treatment_organization_already_covered(
    state: &AppState,
    order_id: Uuid,
    appointment_id: Uuid,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let linked = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM order_leistungen WHERE source_medical_appointment_id = $1)",
    )
    .bind(appointment_id)
    .fetch_one(&state.db)
    .await?;
    if linked {
        return Ok(false);
    }
    sqlx::query_scalar::<_, bool>(
        r#"SELECT COALESCE((
                   SELECT SUM(ol.quantity)
                   FROM order_leistungen ol
                   LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
                   WHERE ol.order_id = $1
                     AND ol.status IN ('delivered', 'approved', 'invoiced')
                     AND ol.source_service_group_id IS NULL
                     AND (ol.provider_id IS NULL OR ol.provider_id = $3)
                     AND (ol.doctor_id IS NULL OR ol.doctor_id = $4)
                     AND COALESCE(ol.agency_service_key_snapshot, catalog.service_key) = $5
               ), 0) >= (
                   SELECT COUNT(*)
                   FROM appointments other
                   WHERE other.order_id = $1
                     AND other.id <> $2
                     AND other.appointment_type = 'medical'
                     AND other.status = 'completed'
               ) + 1"#,
    )
    .bind(order_id)
    .bind(appointment_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY)
    .fetch_one(&state.db)
    .await
}

pub(super) struct ConsumedPlannedLine {
    pub(super) leistung_id: Uuid,
    pub(super) split_from: Option<Uuid>,
    pub(super) remaining_planned_quantity: Option<rust_decimal::Decimal>,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn consume_planned_treatment_organization_line<D: AppointmentsDeps>(
    state: &AppState,
    order_id: Uuid,
    appointment_id: Uuid,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    context_notes: &[String],
    catalog_item: &AgencyServiceBillingItem,
    deps: &D,
) -> Result<Option<ConsumedPlannedLine>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let linked_planned = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM order_leistungen
           WHERE source_medical_appointment_id = $1 AND status = 'planned'
           FOR UPDATE"#,
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(linked_id) = linked_planned {
        let mut notes = vec![
            "Geplante Leistung durch den abgeschlossenen medizinischen Termin erbracht".to_string(),
        ];
        notes.extend(context_notes.iter().cloned());
        sqlx::query(
            r#"UPDATE order_leistungen
               SET status = 'delivered',
                   delivered_at = COALESCE(delivered_at, now()),
                   notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $2)
               WHERE id = $1 AND status = 'planned'"#,
        )
        .bind(linked_id)
        .bind(notes.join("\n"))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Some(ConsumedPlannedLine {
            leistung_id: linked_id,
            split_from: None,
            remaining_planned_quantity: None,
        }));
    }
    let linked_invoiced_undelivered = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM order_leistungen
           WHERE source_medical_appointment_id = $1
             AND status = 'invoiced'
             AND delivered_at IS NULL
           FOR UPDATE"#,
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(invoiced_id) = linked_invoiced_undelivered {
        let mut notes = vec![
            "Bereits abgerechnete Leistung durch den abgeschlossenen medizinischen Termin erbracht"
                .to_string(),
        ];
        notes.extend(context_notes.iter().cloned());
        sqlx::query(
            r#"UPDATE order_leistungen
               SET delivered_at = now(),
                   notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $2)
               WHERE id = $1 AND delivered_at IS NULL"#,
        )
        .bind(invoiced_id)
        .bind(notes.join("\n"))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Some(ConsumedPlannedLine {
            leistung_id: invoiced_id,
            split_from: None,
            remaining_planned_quantity: None,
        }));
    }
    let already_linked = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM order_leistungen WHERE source_medical_appointment_id = $1)",
    )
    .bind(appointment_id)
    .fetch_one(&mut *tx)
    .await?;
    if already_linked {
        return Ok(None);
    }
    let planned = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ol.id, ol.quantity
           FROM order_leistungen ol
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.order_id = $1
             AND ol.status = 'planned'
             AND ol.quantity > 0
             AND ol.source_interpreter_report_id IS NULL
             AND ol.source_medical_appointment_id IS NULL
             AND ol.source_service_group_id IS NULL
             AND (ol.provider_id IS NULL OR ol.provider_id = $3)
             AND (ol.doctor_id IS NULL OR ol.doctor_id = $4)
             AND {service}
           ORDER BY ol.created_at, ol.id
           LIMIT 1
           FOR UPDATE OF ol SKIP LOCKED"#,
        service = order_line_is_catalog_service_sql("$2", "$5", "$6", "$7"),
    )))
    .bind(order_id)
    .bind(MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(&catalog_item.service_name)
    .bind(catalog_item.unit_price)
    .bind(catalog_item.vat_rate)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(planned) = planned else {
        return Ok(None);
    };
    let planned_id: Uuid = planned.try_get("id")?;
    let planned_quantity: rust_decimal::Decimal = planned.try_get("quantity")?;
    let mut notes = vec![
        "Geplante Leistung durch den abgeschlossenen medizinischen Termin erbracht".to_string(),
    ];
    notes.extend(context_notes.iter().cloned());

    if planned_quantity <= rust_decimal::Decimal::ONE {
        let topped_up = planned_quantity < rust_decimal::Decimal::ONE;
        if topped_up {
            notes.push(format!(
                "Menge auf 1 ergänzt (geplant waren {}): ein Termin ist eine Einheit",
                gmed_doc_engine::order_document_texts::format_quantity_de(planned_quantity)
            ));
        }
        sqlx::query(
            r#"UPDATE order_leistungen
               SET status = 'delivered',
                   delivered_at = COALESCE(delivered_at, now()),
                   quantity = GREATEST(quantity, 1),
                   source_medical_appointment_id = $2,
                   provider_id = COALESCE(provider_id, $3),
                   doctor_id = CASE WHEN provider_id IS NULL THEN $4 ELSE doctor_id END,
                   notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $5)
               WHERE id = $1 AND status = 'planned'"#,
        )
        .bind(planned_id)
        .bind(appointment_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(notes.join("\n"))
        .execute(&mut *tx)
        .await?;
        if topped_up {
            deps.sync_order_total_estimated(&mut tx, order_id).await?;
        }
        tx.commit().await?;
        return Ok(Some(ConsumedPlannedLine {
            leistung_id: planned_id,
            split_from: None,
            remaining_planned_quantity: None,
        }));
    }

    let remaining = planned_quantity - rust_decimal::Decimal::ONE;
    sqlx::query("UPDATE order_leistungen SET quantity = $2 WHERE id = $1 AND status = 'planned'")
        .bind(planned_id)
        .bind(remaining)
        .execute(&mut *tx)
        .await?;
    let delivered_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, provider_id, doctor_id, status, delivered_at, notes,
                source_medical_appointment_id, agency_service_id, agency_service_price_version_id,
                tax_profile_id, vat_source, discount_percent
           )
           SELECT order_id, patient_id, description, 1, unit_price, currency, vat_rate,
                  is_cost_passthrough, COALESCE(provider_id, $3),
                  CASE WHEN provider_id IS NULL THEN $4 ELSE doctor_id END,
                  'delivered', now(), $5,
                  $2, agency_service_id, agency_service_price_version_id,
                  tax_profile_id, vat_source, discount_percent
           FROM order_leistungen
           WHERE id = $1
           RETURNING id"#,
    )
    .bind(planned_id)
    .bind(appointment_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(notes.join("\n"))
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        r#"UPDATE order_leistungen delivered
           SET agency_service_key_snapshot = planned.agency_service_key_snapshot,
               agency_service_name_snapshot = planned.agency_service_name_snapshot,
               agency_service_description_snapshot = planned.agency_service_description_snapshot,
               agency_service_unit_label_snapshot = planned.agency_service_unit_label_snapshot,
               agency_service_description_items_snapshot = planned.agency_service_description_items_snapshot
           FROM order_leistungen planned
           WHERE delivered.id = $1 AND planned.id = $2"#,
    )
    .bind(delivered_id)
    .bind(planned_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(ConsumedPlannedLine {
        leistung_id: delivered_id,
        split_from: Some(planned_id),
        remaining_planned_quantity: Some(remaining),
    }))
}

pub(super) async fn load_interpreter_report_billing_candidates(
    state: &AppState,
    appointment_id: Option<Uuid>,
) -> Result<Vec<InterpreterReportBillingCandidate>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT ir.id AS report_id,
                  ir.appointment_id,
                  a.order_id,
                  a.patient_id,
                  a.title AS appointment_title,
                  a.date AS appointment_date,
                  u.name AS interpreter_name,
                  ir.hours,
                  ir.approved_by,
                  ir.approved_at
           FROM interpreter_reports ir
           JOIN appointments a ON a.id = ir.appointment_id
           JOIN users u ON u.id = ir.interpreter_id
           LEFT JOIN order_leistungen ol
                  ON ol.source_interpreter_report_id = ir.id
           WHERE ir.approval_status = 'approved'
             AND ol.id IS NULL
             AND NOT EXISTS (
                 SELECT 1
                 FROM interpreter_report_invoiced_line_consumptions c
                 WHERE c.report_id = ir.id
             )
             AND ir.billing_reversed_at IS NULL
             AND ($1::UUID IS NULL OR ir.appointment_id = $1)
           ORDER BY ir.approved_at NULLS LAST, ir.created_at, ir.id"#,
    )
    .bind(appointment_id)
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| InterpreterReportBillingCandidate {
            report_id: row.try_get::<Uuid, _>("report_id").unwrap_or_default(),
            appointment_id: row.try_get::<Uuid, _>("appointment_id").unwrap_or_default(),
            order_id: row
                .try_get::<Option<Uuid>, _>("order_id")
                .unwrap_or_default(),
            patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            appointment_title: row
                .try_get::<String, _>("appointment_title")
                .unwrap_or_default(),
            appointment_date: row
                .try_get::<chrono::NaiveDate, _>("appointment_date")
                .unwrap_or_else(|_| berlin_today()),
            interpreter_name: row
                .try_get::<String, _>("interpreter_name")
                .unwrap_or_default(),
            hours: row
                .try_get::<rust_decimal::Decimal, _>("hours")
                .unwrap_or(rust_decimal::Decimal::ZERO),
            approved_by: row
                .try_get::<Option<Uuid>, _>("approved_by")
                .unwrap_or_default(),
            approved_at: row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at")
                .unwrap_or_default(),
        })
        .collect())
}

pub(super) async fn sync_interpreter_report_billing_candidates<D: AppointmentsDeps>(
    state: &AppState,
    appointment_id: Option<Uuid>,
    deps: &D,
) -> Result<InterpreterReportBillingSyncSummary, sqlx::Error> {
    let candidates = load_interpreter_report_billing_candidates(state, appointment_id).await?;
    let mut summary = InterpreterReportBillingSyncSummary::default();

    for candidate in candidates {
        let Some(order_id) = candidate.order_id else {
            summary.missing_order += 1;
            continue;
        };

        match sync_interpreter_report_billing_candidate(state, &candidate, order_id, deps).await? {
            InterpreterReportBillingOutcome::NotApproved => {}
            InterpreterReportBillingOutcome::AlreadySynced => summary.already_synced += 1,
            InterpreterReportBillingOutcome::MissingCatalog => summary.missing_catalog += 1,
            InterpreterReportBillingOutcome::ConsumedPlanned {
                leistung_id,
                planned_quantity,
            } => {
                summary.planned_lines_consumed += 1;
                state.audit_sender.try_send(audit::domain_event(
                    "consume_planned_interpreter_order_leistung".to_string(),
                    candidate.approved_by,
                    "order",
                    Some(order_id),
                    serde_json::json!({
                        "patient_id": candidate.patient_id,
                        "appointment_id": candidate.appointment_id,
                        "interpreter_report_id": candidate.report_id,
                        "order_leistung_id": leistung_id,
                        "service_key": INTERPRETER_HOURS_SERVICE_KEY,
                        "planned_quantity": planned_quantity.normalize().to_string(),
                        "hours": candidate.hours.normalize().to_string(),
                    }),
                ));
            }
            InterpreterReportBillingOutcome::Created {
                leistung_id,
                service_key,
            } => {
                summary.leistungen_created += 1;
                state.audit_sender.try_send(audit::domain_event(
                    "auto_create_interpreter_order_leistung".to_string(),
                    candidate.approved_by,
                    "order",
                    Some(order_id),
                    serde_json::json!({
                        "patient_id": candidate.patient_id,
                        "appointment_id": candidate.appointment_id,
                        "interpreter_report_id": candidate.report_id,
                        "order_leistung_id": leistung_id,
                        "service_key": service_key,
                        "hours": candidate.hours.normalize().to_string(),
                    }),
                ));
            }
        }
    }

    Ok(summary)
}

pub(super) enum InterpreterReportBillingOutcome {
    NotApproved,
    AlreadySynced,
    MissingCatalog,
    ConsumedPlanned {
        leistung_id: Uuid,
        planned_quantity: rust_decimal::Decimal,
    },
    Created {
        leistung_id: Uuid,
        service_key: String,
    },
}

pub(super) fn interpreter_report_billing_notes(
    candidate: &InterpreterReportBillingCandidate,
    headline: String,
) -> String {
    [
        headline,
        format!("Dolmetscher: {}", candidate.interpreter_name),
        format!(
            "Stunden: {}",
            gmed_doc_engine::order_document_texts::format_quantity_de(candidate.hours)
        ),
        format!(
            "Termin: {} am {}",
            candidate.appointment_title,
            candidate.appointment_date.format("%d.%m.%Y")
        ),
        format!("Bericht: {}", candidate.report_id),
    ]
    .join("\n")
}

pub(super) async fn sync_interpreter_report_billing_candidate<D: AppointmentsDeps>(
    state: &AppState,
    candidate: &InterpreterReportBillingCandidate,
    order_id: Uuid,
    deps: &D,
) -> Result<InterpreterReportBillingOutcome, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    sqlx::query("SELECT id FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await?;
    let still_approved = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM interpreter_reports
           WHERE id = $1 AND approval_status = 'approved'
             AND billing_reversed_at IS NULL
           FOR UPDATE"#,
    )
    .bind(candidate.report_id)
    .fetch_optional(&mut *tx)
    .await?;
    if still_approved.is_none() {
        return Ok(InterpreterReportBillingOutcome::NotApproved);
    }
    let already_linked = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(SELECT 1 FROM order_leistungen WHERE source_interpreter_report_id = $1)
           OR EXISTS(SELECT 1 FROM interpreter_report_invoiced_line_consumptions WHERE report_id = $1)"#,
    )
    .bind(candidate.report_id)
    .fetch_one(&mut *tx)
    .await?;
    if already_linked {
        return Ok(InterpreterReportBillingOutcome::AlreadySynced);
    }

    let approved_at = candidate.approved_at.unwrap_or_else(chrono::Utc::now);
    let catalog_item =
        load_interpreter_hours_catalog_item(state, candidate.appointment_date).await?;
    let open_line = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ol.id, ol.quantity,
                  EXISTS (
                      SELECT 1 FROM order_leistungen line
                      WHERE line.id = ol.id AND {billed}
                  ) AS billed
           FROM order_leistungen ol
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.order_id = $1
             AND ol.status = 'planned'
             AND ol.delivered_at IS NULL
             AND ol.source_interpreter_report_id IS NULL
             AND ol.source_medical_appointment_id IS NULL
             AND {service}
           ORDER BY ol.created_at, ol.id
           LIMIT 1
           FOR UPDATE OF ol"#,
        service = order_line_is_catalog_service_sql("$2", "$3", "$4", "$5"),
        billed = deps.line_billed_sql(),
    )))
    .bind(order_id)
    .bind(INTERPRETER_HOURS_SERVICE_KEY)
    .bind(catalog_item.as_ref().map(|item| item.service_name.clone()))
    .bind(catalog_item.as_ref().map(|item| item.unit_price))
    .bind(catalog_item.as_ref().map(|item| item.vat_rate))
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(planned) = open_line {
        let planned_id: Uuid = planned.try_get("id")?;
        let planned_quantity: rust_decimal::Decimal = planned.try_get("quantity")?;
        let billed: bool = planned.try_get("billed")?;
        let remaining = if billed {
            rust_decimal::Decimal::ZERO
        } else {
            (planned_quantity - candidate.hours).max(rust_decimal::Decimal::ZERO)
        };
        let headline = if remaining > rust_decimal::Decimal::ZERO {
            format!(
                "Geplante Leistung ({} Std.) durch den freigegebenen Dolmetscherbericht erbracht, {} Std. bleiben geplant",
                gmed_doc_engine::order_document_texts::format_quantity_de(planned_quantity),
                gmed_doc_engine::order_document_texts::format_quantity_de(remaining)
            )
        } else {
            format!(
                "Geplante Leistung ({} Std.) durch den freigegebenen Dolmetscherbericht mit den tatsächlichen Stunden ersetzt",
                gmed_doc_engine::order_document_texts::format_quantity_de(planned_quantity)
            )
        };
        let notes = interpreter_report_billing_notes(candidate, headline);
        if remaining > rust_decimal::Decimal::ZERO {
            let rest_id = sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO order_leistungen (
                        order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                        is_cost_passthrough, provider_id, doctor_id, status,
                        agency_service_id, agency_service_price_version_id,
                        tax_profile_id, vat_source, discount_percent, created_at,
                        invoice_note, patient_billable, not_billable_reason,
                        added_keeping_signature_at
                   )
                   SELECT order_id, patient_id, description, $2, unit_price, currency, vat_rate,
                          is_cost_passthrough, provider_id, doctor_id, 'planned',
                          agency_service_id, agency_service_price_version_id,
                          tax_profile_id, vat_source, discount_percent, created_at,
                          invoice_note, patient_billable, not_billable_reason,
                          added_keeping_signature_at
                   FROM order_leistungen
                   WHERE id = $1
                   RETURNING id"#,
            )
            .bind(planned_id)
            .bind(remaining)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query(
                r#"UPDATE order_leistungen rest
                   SET agency_service_key_snapshot = planned.agency_service_key_snapshot,
                       agency_service_name_snapshot = planned.agency_service_name_snapshot,
                       agency_service_description_snapshot = planned.agency_service_description_snapshot,
                       agency_service_unit_label_snapshot = planned.agency_service_unit_label_snapshot,
                       agency_service_description_items_snapshot = planned.agency_service_description_items_snapshot
                   FROM order_leistungen planned
                   WHERE rest.id = $1 AND planned.id = $2"#,
            )
            .bind(rest_id)
            .bind(planned_id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            r#"UPDATE order_leistungen
               SET quantity = $2,
                   status = 'approved',
                   delivered_at = COALESCE(delivered_at, $3),
                   approved_by = $4,
                   approved_at = $3,
                   source_interpreter_report_id = $5,
                   notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $6)
               WHERE id = $1"#,
        )
        .bind(planned_id)
        .bind(candidate.hours)
        .bind(approved_at)
        .bind(candidate.approved_by)
        .bind(candidate.report_id)
        .bind(notes)
        .execute(&mut *tx)
        .await?;
        deps.sync_order_total_estimated(&mut tx, order_id).await?;
        tx.commit().await?;
        return Ok(InterpreterReportBillingOutcome::ConsumedPlanned {
            leistung_id: planned_id,
            planned_quantity,
        });
    }

    let invoiced_lines = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ol.id,
                  ol.quantity,
                  COALESCE((
                      SELECT SUM(c.consumed_hours)
                      FROM interpreter_report_invoiced_line_consumptions c
                      WHERE c.order_leistung_id = ol.id
                  ), 0) AS already_consumed
           FROM order_leistungen ol
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.order_id = $1
             AND ol.status = 'invoiced'
             AND ol.delivered_at IS NULL
             AND ol.approved_at IS NULL
             AND ol.source_medical_appointment_id IS NULL
             AND (
                 ol.source_interpreter_report_id IS NULL
                 OR EXISTS (
                     SELECT 1
                     FROM interpreter_report_invoiced_line_consumptions c
                     WHERE c.order_leistung_id = ol.id
                 )
             )
             AND {service}
           ORDER BY ol.created_at, ol.id
           FOR UPDATE OF ol"#,
        service = order_line_is_catalog_service_sql("$2", "$3", "$4", "$5"),
    )))
    .bind(order_id)
    .bind(INTERPRETER_HOURS_SERVICE_KEY)
    .bind(catalog_item.as_ref().map(|item| item.service_name.clone()))
    .bind(catalog_item.as_ref().map(|item| item.unit_price))
    .bind(catalog_item.as_ref().map(|item| item.vat_rate))
    .fetch_all(&mut *tx)
    .await?;
    let mut remaining_hours = candidate.hours;
    let mut first_consumed: Option<(Uuid, rust_decimal::Decimal)> = None;
    for line in &invoiced_lines {
        if remaining_hours <= rust_decimal::Decimal::ZERO {
            break;
        }
        let leistung_id: Uuid = line.try_get("id")?;
        let quantity: rust_decimal::Decimal = line.try_get("quantity")?;
        let already_consumed: rust_decimal::Decimal = line.try_get("already_consumed")?;
        let available = (quantity - already_consumed).max(rust_decimal::Decimal::ZERO);
        if available <= rust_decimal::Decimal::ZERO {
            continue;
        }
        let take = remaining_hours.min(available);
        sqlx::query(
            r#"INSERT INTO interpreter_report_invoiced_line_consumptions (
                   report_id, order_leistung_id, consumed_hours
               ) VALUES ($1, $2, $3)"#,
        )
        .bind(candidate.report_id)
        .bind(leistung_id)
        .bind(take)
        .execute(&mut *tx)
        .await?;
        let notes = interpreter_report_billing_notes(
            candidate,
            "Freigegebener Dolmetscherbericht zur bereits abgerechneten Leistung".to_string(),
        );
        sqlx::query(
            r#"UPDATE order_leistungen
               SET notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $2)
               WHERE id = $1"#,
        )
        .bind(leistung_id)
        .bind(notes)
        .execute(&mut *tx)
        .await?;
        if first_consumed.is_none() {
            first_consumed = Some((leistung_id, quantity));
        }
        remaining_hours -= take;
    }
    if remaining_hours <= rust_decimal::Decimal::ZERO
        && let Some((first_id, first_qty)) = first_consumed
    {
        tx.commit().await?;
        return Ok(InterpreterReportBillingOutcome::ConsumedPlanned {
            leistung_id: first_id,
            planned_quantity: first_qty,
        });
    }

    let beyond = interpreter_hours_beyond_order_lines(
        &mut tx,
        order_id,
        catalog_item.as_ref().map(|item| item.service_name.as_str()),
        catalog_item.as_ref().map(|item| item.unit_price),
        catalog_item.as_ref().map(|item| item.vat_rate),
    )
    .await?;
    if beyond <= rust_decimal::Decimal::ZERO {
        tx.commit().await?;
        return Ok(InterpreterReportBillingOutcome::AlreadySynced);
    }
    let new_hours = remaining_hours.min(beyond);

    let Some(catalog_item) = catalog_item else {
        return Ok(InterpreterReportBillingOutcome::MissingCatalog);
    };
    let description = format!(
        "{} · {} · {}",
        catalog_item.service_name,
        candidate.appointment_title,
        candidate.appointment_date.format("%d.%m.%Y")
    );
    let notes = interpreter_report_billing_notes(
        candidate,
        "Automatisch aus dem freigegebenen Dolmetscherbericht erstellt".to_string(),
    );
    let inserted = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, status, delivered_at, approved_by, approved_at,
                notes, source_interpreter_report_id, agency_service_id,
                agency_service_price_version_id
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                false, 'approved', $8, $9, $8,
                $10, $11, $12, $13
           )
           ON CONFLICT (source_interpreter_report_id)
               WHERE source_interpreter_report_id IS NOT NULL
           DO NOTHING
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(candidate.patient_id)
    .bind(description)
    .bind(new_hours)
    .bind(catalog_item.unit_price)
    .bind(&catalog_item.currency)
    .bind(catalog_item.vat_rate)
    .bind(approved_at)
    .bind(candidate.approved_by)
    .bind(notes)
    .bind(candidate.report_id)
    .bind(catalog_item.id)
    .bind(catalog_item.price_version_id)
    .fetch_optional(&mut *tx)
    .await?;
    if inserted.is_some() {
        deps.sync_order_total_estimated(&mut tx, order_id).await?;
    }
    tx.commit().await?;
    Ok(match inserted {
        Some(leistung_id) => InterpreterReportBillingOutcome::Created {
            leistung_id,
            service_key: catalog_item.service_key,
        },
        None => InterpreterReportBillingOutcome::AlreadySynced,
    })
}

pub(super) async fn interpreter_hours_beyond_order_lines(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
    service_name: Option<&str>,
    unit_price: Option<rust_decimal::Decimal>,
    vat_rate: Option<rust_decimal::Decimal>,
) -> Result<rust_decimal::Decimal, sqlx::Error> {
    sqlx::query_scalar::<_, rust_decimal::Decimal>(sqlx::AssertSqlSafe(format!(
        r#"SELECT COALESCE((
                   SELECT SUM(report.hours)
                   FROM interpreter_reports report
                   JOIN appointments visit ON visit.id = report.appointment_id
                   WHERE visit.order_id = $1
                     AND report.approval_status = 'approved'
                     AND report.billing_reversed_at IS NULL
               ), 0) - COALESCE((
                   SELECT SUM(ol.quantity)
                   FROM order_leistungen ol
                   LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
                   WHERE ol.order_id = $1
                     AND ol.status IN ('delivered', 'approved', 'invoiced')
                     AND ol.source_medical_appointment_id IS NULL
                     AND (ol.source_interpreter_report_id IS NOT NULL
                          -- The rest of a report line Billing split (basket,
                          -- 2026-12-01) still carries that report's hours.
                          OR EXISTS (
                              SELECT 1 FROM order_leistungen split_parent
                              WHERE split_parent.id = ol.split_from_leistung_id
                                AND split_parent.status <> 'cancelled'
                                AND split_parent.source_interpreter_report_id IS NOT NULL
                          )
                          OR (ol.status = 'invoiced'
                              AND ol.delivered_at IS NULL
                              AND ol.approved_at IS NULL))
                     AND {service}
               ), 0)"#,
        service = order_line_is_catalog_service_sql("$2", "$3", "$4", "$5"),
    )))
    .bind(order_id)
    .bind(INTERPRETER_HOURS_SERVICE_KEY)
    .bind(service_name)
    .bind(unit_price)
    .bind(vat_rate)
    .fetch_one(&mut *conn)
    .await
}

pub(super) async fn load_interpreter_report_billing_projection(
    state: &AppState,
    report_id: Uuid,
    order_id: Option<Uuid>,
    appointment_date: chrono::NaiveDate,
    approval_status: &str,
    billing_reversed: bool,
) -> Result<(Option<Uuid>, Option<String>, Option<String>), sqlx::Error> {
    if approval_status != "approved" {
        return Ok((None, None, None));
    }
    if billing_reversed {
        return Ok((None, Some("reversed".to_string()), None));
    }

    let existing = sqlx::query(
        r#"SELECT ol.id, catalog.service_key
           FROM order_leistungen ol
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.status <> 'cancelled'
             AND (
                 ol.source_interpreter_report_id = $1
                 OR EXISTS (
                     SELECT 1
                     FROM interpreter_report_invoiced_line_consumptions c
                     WHERE c.report_id = $1
                       AND c.order_leistung_id = ol.id
                 )
             )
           ORDER BY (ol.source_interpreter_report_id = $1) DESC, ol.created_at, ol.id
           LIMIT 1"#,
    )
    .bind(report_id)
    .fetch_optional(&state.db)
    .await?;

    if let Some(row) = existing {
        return Ok((
            row.try_get::<Uuid, _>("id").ok(),
            Some("synced".to_string()),
            row.try_get::<Option<String>, _>("service_key")
                .unwrap_or_else(|_| Some(INTERPRETER_HOURS_SERVICE_KEY.to_string())),
        ));
    }

    let Some(order_id) = order_id else {
        return Ok((None, Some("missing_order".to_string()), None));
    };

    let catalog = load_interpreter_hours_catalog_item(state, appointment_date).await?;
    let mut conn = state.db.acquire().await?;
    let beyond = interpreter_hours_beyond_order_lines(
        &mut conn,
        order_id,
        catalog.as_ref().map(|item| item.service_name.as_str()),
        catalog.as_ref().map(|item| item.unit_price),
        catalog.as_ref().map(|item| item.vat_rate),
    )
    .await?;
    drop(conn);
    if beyond <= rust_decimal::Decimal::ZERO {
        return Ok((
            None,
            Some("synced".to_string()),
            Some(
                catalog
                    .map(|item| item.service_key)
                    .unwrap_or_else(|| INTERPRETER_HOURS_SERVICE_KEY.to_string()),
            ),
        ));
    }
    Ok((
        None,
        Some(if catalog.is_some() {
            "pending_sync".to_string()
        } else {
            "missing_catalog".to_string()
        }),
        catalog.map(|item| item.service_key),
    ))
}

pub async fn run_interpreter_report_billing_sync_once_with_deps<D: AppointmentsDeps>(
    state: &AppState,
    deps: &D,
) -> Result<InterpreterReportBillingSyncSummary, sqlx::Error> {
    sync_interpreter_report_billing_candidates(state, None, deps).await
}

pub fn spawn_interpreter_report_billing_sync_scheduler_with_deps<D: AppointmentsDeps>(
    state: AppState,
    deps: D,
) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            INTERPRETER_REPORT_BILLING_SYNC_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;

        loop {
            interval.tick().await;
            match run_interpreter_report_billing_sync_once_with_deps(&state, &deps).await {
                Ok(summary) => {
                    if summary.leistungen_created > 0
                        || summary.planned_lines_consumed > 0
                        || summary.missing_order > 0
                        || summary.missing_catalog > 0
                    {
                        tracing::info!(
                            leistungen_created = summary.leistungen_created,
                            planned_lines_consumed = summary.planned_lines_consumed,
                            already_synced = summary.already_synced,
                            missing_order = summary.missing_order,
                            missing_catalog = summary.missing_catalog,
                            "Interpreter report billing sync applied"
                        );
                    }
                }
                Err(error) => {
                    tracing::error!(error = %error, "Interpreter report billing sync failed");
                }
            }
        }
    });
}
