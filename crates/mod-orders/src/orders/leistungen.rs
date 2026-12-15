use super::*;

pub(super) async fn list_leistungen<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }
    if let Err(e) = require_full_order_read(&auth) {
        return e;
    }
    match can_access_order_preparation_with_deps(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let can_view_order_costs = matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant);

    match sqlx::query(
        r#"SELECT ol.id, ol.patient_id, ol.description, ol.quantity, ol.unit_price, ol.currency, ol.vat_rate,
                  ol.discount_percent,
                  ol.is_cost_passthrough, ol.status, ol.notes, ol.client_reference,
                  ol.cancelled_at, ol.cancellation_reason,
                  ol.provider_id, ol.doctor_id,
                  ol.source_interpreter_report_id, ol.source_medical_appointment_id, ol.source_order_amendment_id,
                  ol.agency_service_id, ol.agency_service_price_version_id,
                  ol.external_document_id,
                  ol.tax_profile_id, line_tp.name AS tax_profile_name,
                  line_tp.profile_key AS tax_profile_key, line_tp.vat_category AS tax_profile_category,
                  pr.name AS provider_name, d.name AS doctor_name,
                  provider_taxonomy.id AS provider_taxonomy_node_id,
                  provider_taxonomy.code AS provider_taxonomy_node_code,
                  provider_taxonomy.name_de AS provider_taxonomy_node_name_de,
                  provider_taxonomy.name_ru AS provider_taxonomy_node_name_ru,
                  COALESCE(ol.agency_service_key_snapshot, catalog.service_key) AS agency_service_key,
                  COALESCE(ol.agency_service_name_snapshot, catalog.service_name) AS agency_service_name,
                  COALESCE(ol.agency_service_description_snapshot, catalog.description) AS agency_service_description,
                  COALESCE(ol.agency_service_unit_label_snapshot, catalog.unit_label) AS agency_service_unit_label,
                  ol.agency_service_key_snapshot, ol.agency_service_name_snapshot,
                  ol.agency_service_description_snapshot, ol.agency_service_description_items_snapshot, ol.agency_service_unit_label_snapshot,
                  ol.unit_price_snapshot, ol.currency_snapshot, ol.vat_rate_snapshot,
                  ol.planned_partner_cost_net, ol.planned_partner_cost_vat,
                  ol.planned_partner_cost_gross,
                  doc.auto_name AS external_document_auto_name,
                  doc.original_filename AS external_document_filename,
                  source_report.report_text AS source_report_text
           FROM order_leistungen ol
           LEFT JOIN interpreter_reports source_report
             ON source_report.id = ol.source_interpreter_report_id
           LEFT JOIN providers pr ON pr.id = ol.provider_id
           LEFT JOIN provider_doctors d ON d.id = ol.doctor_id
           LEFT JOIN LATERAL (
               SELECT ptn.id, ptn.code, ptn.name_de, ptn.name_ru
               FROM provider_taxonomy_assignments pta
               JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
               WHERE pta.provider_id = pr.id
               ORDER BY pta.is_primary DESC, ptn.sort_order, ptn.name_de
               LIMIT 1
           ) provider_taxonomy ON true
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           LEFT JOIN tax_profiles line_tp ON line_tp.id = ol.tax_profile_id
           LEFT JOIN documents doc ON doc.id = ol.external_document_id
           WHERE ol.order_id = $1
           ORDER BY ol.created_at"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for r in rows {
                let notes = order_line_notes_for_reader(
                    &auth,
                    r.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    r.try_get::<Option<Uuid>, _>("source_interpreter_report_id")
                        .unwrap_or_default(),
                    r.try_get::<Option<String>, _>("source_report_text")
                        .unwrap_or_default()
                        .as_deref(),
                );
                items.push(serde_json::json!({
                    "id": r.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "patient_id": r.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
                    "description": r.try_get::<String, _>("description").unwrap_or_default(),
                    "quantity": r.try_get::<rust_decimal::Decimal, _>("quantity").unwrap_or(rust_decimal::Decimal::ZERO),
                    "unit_price": r.try_get::<rust_decimal::Decimal, _>("unit_price").unwrap_or(rust_decimal::Decimal::ZERO),
                    "currency": r.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "vat_rate": r.try_get::<rust_decimal::Decimal, _>("vat_rate").unwrap_or(rust_decimal::Decimal::ZERO),
                    "discount_percent": r.try_get::<rust_decimal::Decimal, _>("discount_percent").unwrap_or(rust_decimal::Decimal::ZERO),
                    "tax_profile_id": r.try_get::<Option<Uuid>, _>("tax_profile_id").unwrap_or_default(),
                    "tax_profile_name": r.try_get::<Option<String>, _>("tax_profile_name").unwrap_or_default(),
                    "tax_profile_key": r.try_get::<Option<String>, _>("tax_profile_key").unwrap_or_default(),
                    "tax_profile_category": r.try_get::<Option<String>, _>("tax_profile_category").unwrap_or_default(),
                    "is_cost_passthrough": r.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
                    "status": r.try_get::<String, _>("status").unwrap_or_default(),
                    "cancelled_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("cancelled_at").unwrap_or_default(),
                    "cancellation_reason": r.try_get::<Option<String>, _>("cancellation_reason").unwrap_or_default(),
                    "notes": notes,
                    "client_reference": r.try_get::<Option<String>, _>("client_reference").unwrap_or_default(),
                    "provider_id": r.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                    "provider_name": r.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                    "provider_taxonomy_node_id": r.try_get::<Option<Uuid>, _>("provider_taxonomy_node_id").unwrap_or_default(),
                    "provider_taxonomy_node_code": r.try_get::<Option<String>, _>("provider_taxonomy_node_code").unwrap_or_default(),
                    "provider_taxonomy_node_name_de": r.try_get::<Option<String>, _>("provider_taxonomy_node_name_de").unwrap_or_default(),
                    "provider_taxonomy_node_name_ru": r.try_get::<Option<String>, _>("provider_taxonomy_node_name_ru").unwrap_or_default(),
                    "doctor_id": r.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default(),
                    "doctor_name": r.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
                    "source_interpreter_report_id": r.try_get::<Option<Uuid>, _>("source_interpreter_report_id").unwrap_or_default(),
                    "source_medical_appointment_id": r.try_get::<Option<Uuid>, _>("source_medical_appointment_id").unwrap_or_default(),
                    "source_order_amendment_id": r.try_get::<Option<Uuid>, _>("source_order_amendment_id").unwrap_or_default(),
                    "agency_service_id": r.try_get::<Option<Uuid>, _>("agency_service_id").unwrap_or_default(),
                    "agency_service_price_version_id": r.try_get::<Option<Uuid>, _>("agency_service_price_version_id").unwrap_or_default(),
                    "agency_service_key": r.try_get::<Option<String>, _>("agency_service_key").unwrap_or_default(),
                    "agency_service_name": r.try_get::<Option<String>, _>("agency_service_name").unwrap_or_default(),
                    "agency_service_description": r.try_get::<Option<String>, _>("agency_service_description").unwrap_or_default(),
                    "agency_service_unit_label": r.try_get::<Option<String>, _>("agency_service_unit_label").unwrap_or_default(),
                    "agency_service_key_snapshot": r.try_get::<Option<String>, _>("agency_service_key_snapshot").unwrap_or_default(),
                    "agency_service_name_snapshot": r.try_get::<Option<String>, _>("agency_service_name_snapshot").unwrap_or_default(),
                    "agency_service_description_snapshot": r.try_get::<Option<String>, _>("agency_service_description_snapshot").unwrap_or_default(),
            "agency_service_description_items_snapshot": r.try_get::<Option<serde_json::Value>, _>("agency_service_description_items_snapshot").unwrap_or_default(),
                    "agency_service_unit_label_snapshot": r.try_get::<Option<String>, _>("agency_service_unit_label_snapshot").unwrap_or_default(),
                    "unit_price_snapshot": r.try_get::<Option<rust_decimal::Decimal>, _>("unit_price_snapshot").unwrap_or_default(),
                    "currency_snapshot": r.try_get::<Option<String>, _>("currency_snapshot").unwrap_or_default(),
                    "vat_rate_snapshot": r.try_get::<Option<rust_decimal::Decimal>, _>("vat_rate_snapshot").unwrap_or_default(),
                    "planned_partner_cost_net": can_view_order_costs.then(|| r.try_get::<rust_decimal::Decimal, _>("planned_partner_cost_net").unwrap_or(rust_decimal::Decimal::ZERO)),
                    "planned_partner_cost_vat": can_view_order_costs.then(|| r.try_get::<rust_decimal::Decimal, _>("planned_partner_cost_vat").unwrap_or(rust_decimal::Decimal::ZERO)),
                    "planned_partner_cost_gross": can_view_order_costs.then(|| r.try_get::<rust_decimal::Decimal, _>("planned_partner_cost_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
                    "external_document_id": r.try_get::<Option<Uuid>, _>("external_document_id").unwrap_or_default(),
                    "external_document_auto_name": r.try_get::<Option<String>, _>("external_document_auto_name").unwrap_or_default(),
                    "external_document_filename": r.try_get::<Option<String>, _>("external_document_filename").unwrap_or_default(),
                }));
            }
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list leistungen");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub const SIGNATURE_RESET_REASON: &str =
    "Services changed after signing: the Einzelauftrag and the cost estimate must be signed again";

pub(super) fn order_line_vat_source(
    from_catalog: bool,
    catalog_tax_profile_id: Option<Uuid>,
) -> (Option<Uuid>, &'static str) {
    match (from_catalog, catalog_tax_profile_id) {
        (true, Some(profile_id)) => (Some(profile_id), "tax_profile"),
        (true, None) => (None, "catalog"),
        (false, _) => (None, "manual"),
    }
}

pub(super) async fn add_leistung<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<AddLeistungRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order_preparation_with_deps(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if body.agency_service_price_version_id.is_some() && body.agency_service_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Agency service is required when selecting a price version",
        );
    }

    let service_patient_id =
        match ensure_order_service_patient_allowed(&state, &auth, order_id, body.patient_id, &deps)
            .await
        {
            Ok(patient_id) => patient_id,
            Err(resp) => return resp,
        };

    let (order_currency, effective_price_date, order_status) =
        match sqlx::query(
            "SELECT UPPER(currency) AS currency, COALESCE(date_from, CURRENT_DATE) AS effective_price_date, status FROM orders WHERE id = $1",
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => (
                row.try_get::<String, _>("currency")
                    .unwrap_or_else(|_| "EUR".to_string()),
                row.try_get::<chrono::NaiveDate, _>("effective_price_date")
                    .unwrap_or_else(|_| gmed_doc_engine::app_time::today()),
                row.try_get::<String, _>("status").unwrap_or_default(),
            ),
            Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
            Err(error) => {
                tracing::error!(%error, %order_id, "load order currency for service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
    if matches!(order_status.as_str(), "completed" | "cancelled") {
        return order_closed_for_new_services();
    }
    if order_status == "paused" {
        return order_paused_for_new_work();
    }

    let resolved_agency_price = if let Some(agency_service_id) = body.agency_service_id {
        let result = if let Some(price_version_id) = body.agency_service_price_version_id {
            sqlx::query(
                r#"SELECT version.id AS price_version_id,
                          version.unit_price,
                          UPPER(version.currency) AS currency,
                          version.vat_rate,
                          catalog.tax_profile_id
                   FROM agency_service_catalog catalog
                   JOIN agency_service_price_versions version
                     ON version.agency_service_id = catalog.id
                   WHERE catalog.id = $1
                     AND catalog.is_active
                     AND version.id = $2"#,
            )
            .bind(agency_service_id)
            .bind(price_version_id)
            .fetch_optional(&state.db)
            .await
        } else {
            sqlx::query(
                r#"SELECT price.id AS price_version_id,
                      COALESCE(price.unit_price, catalog.unit_price) AS unit_price,
                      UPPER(COALESCE(price.currency, catalog.currency)) AS currency,
                      COALESCE(price.vat_rate, catalog.vat_rate) AS vat_rate,
                      catalog.tax_profile_id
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
                 AND catalog.is_active
                 AND (
                       price.id IS NOT NULL
                       OR (
                           catalog.valid_from <= $2
                           AND (catalog.valid_to IS NULL OR catalog.valid_to >= $2)
                       )
                 )"#,
            )
            .bind(agency_service_id)
            .bind(effective_price_date)
            .fetch_optional(&state.db)
            .await
        };
        match result {
            Ok(Some(row)) => {
                let currency = row
                    .try_get::<String, _>("currency")
                    .unwrap_or_else(|_| "EUR".to_string());
                if currency != order_currency {
                    return coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "agency_service_currency_mismatch",
                        "Agency service currency must match order currency",
                    );
                }
                Some((
                    row.try_get::<Option<Uuid>, _>("price_version_id")
                        .unwrap_or_default(),
                    row.try_get::<rust_decimal::Decimal, _>("unit_price")
                        .unwrap_or(rust_decimal::Decimal::ZERO),
                    row.try_get::<rust_decimal::Decimal, _>("vat_rate")
                        .unwrap_or(rust_decimal::Decimal::ZERO),
                    row.try_get::<Option<Uuid>, _>("tax_profile_id")
                        .unwrap_or_default(),
                ))
            }
            Ok(None) => {
                return if body.agency_service_price_version_id.is_some() {
                    coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "agency_service_price_version_mismatch",
                        "Agency service price version does not belong to service",
                    )
                } else {
                    coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "agency_service_no_active_price",
                        "Agency service has no active price for the order date",
                    )
                };
            }
            Err(error) => {
                tracing::error!(%error, %agency_service_id, "validate agency service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        None
    };

    let description = body.description.trim().to_string();
    if description.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service description is required",
        );
    }
    if !body.quantity.is_finite() || body.quantity <= 0.0 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service quantity must be greater than zero",
        );
    }
    if !body.unit_price.is_finite() || body.unit_price < 0.0 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service unit price cannot be negative",
        );
    }
    let raw_vat = body.vat_rate.unwrap_or(19.0);
    if !raw_vat.is_finite() || !(0.0..=100.0).contains(&raw_vat) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service VAT rate must be between 0 and 100",
        );
    }

    let mut vat = match rust_decimal::Decimal::try_from(raw_vat) {
        Ok(value) => value,
        Err(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid service VAT rate"),
    };
    let qty = match rust_decimal::Decimal::try_from(body.quantity) {
        Ok(value) => value.round_commercial(4),
        Err(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid service quantity"),
    };
    if qty <= rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service quantity is below the supported precision",
        );
    }
    if !qty.fract().is_zero()
        && let Some(agency_service_id) = body.agency_service_id
    {
        match sqlx::query_scalar::<_, String>(
            "SELECT unit_label FROM agency_service_catalog WHERE id = $1",
        )
        .bind(agency_service_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(unit)) if gmed_doc_engine::order_document_texts::is_whole_piece_unit(&unit) => {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "order_service_whole_quantity",
                    "This service is counted in whole units: enter a whole quantity",
                );
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, %agency_service_id, "load agency service unit");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let mut price = match rust_decimal::Decimal::try_from(body.unit_price) {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid service unit price",
            );
        }
    };
    let agency_service_price_version_id = resolved_agency_price
        .as_ref()
        .and_then(|(version_id, _, _, _)| *version_id);
    let (mut tax_profile_id, mut vat_source) = order_line_vat_source(
        resolved_agency_price.is_some(),
        resolved_agency_price
            .as_ref()
            .and_then(|(_, _, _, tax_profile_id)| *tax_profile_id),
    );
    if let Some((_, resolved_price, resolved_vat, _)) = resolved_agency_price {
        price = resolved_price;
        vat = resolved_vat;
    }
    price = price.round_cents();
    vat = vat.round_commercial(2);

    let maximum_service_total = rust_decimal::Decimal::new(999_999_999_999, 2);
    let maximum_quantity = rust_decimal::Decimal::new(1_000_000, 0);
    if qty > maximum_quantity
        || price > maximum_service_total
        || qty * price > maximum_service_total
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service quantity or price is outside the supported amount range",
        );
    }
    let planned_cost_net = match money_decimal_from_f64(
        body.planned_partner_cost_net.unwrap_or(0.0),
        "Planned partner cost net amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let planned_cost_vat = match money_decimal_from_f64(
        body.planned_partner_cost_vat.unwrap_or(0.0),
        "Planned partner cost VAT amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let planned_cost_gross = match money_decimal_from_f64(
        body.planned_partner_cost_gross.unwrap_or(0.0),
        "Planned partner cost gross amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (planned_cost_net, planned_cost_vat, planned_cost_gross) = match validate_money_components(
        planned_cost_net,
        planned_cost_vat,
        planned_cost_gross,
        "Planned partner cost",
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    if !matches!(auth.role, Role::Ceo | Role::Billing)
        && (planned_cost_net != rust_decimal::Decimal::ZERO
            || planned_cost_vat != rust_decimal::Decimal::ZERO
            || planned_cost_gross != rust_decimal::Decimal::ZERO)
    {
        return err(
            StatusCode::FORBIDDEN,
            "Only finance roles may set planned partner costs",
        );
    }
    let passthrough = body.is_cost_passthrough.unwrap_or(false);
    let discount_percent = match money::discount_percent_input(body.discount_percent.as_ref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if passthrough && discount_percent > rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A pass-through cost cannot have a discount",
        );
    }
    let resolved_profile = match state.db.acquire().await {
        Ok(mut conn) => {
            line_tax::resolve(
                &mut conn,
                body.tax_profile_id,
                passthrough,
                tax_profile_id,
                vat,
            )
            .await
        }
        Err(error) => Err(error),
    };
    let profile = match resolved_profile {
        Ok(Ok(profile)) => profile,
        Ok(Err(message)) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        Err(error) => {
            tracing::error!(%error, %order_id, "resolve the tax profile of a service");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to add service");
        }
    };
    if let Some(profile) = profile {
        tax_profile_id = Some(profile.id);
        vat_source = "tax_profile";
        vat = profile.vat_rate;
    } else if passthrough {
        vat = rust_decimal::Decimal::ZERO;
    }
    let client_reference = normalize_optional_text(body.client_reference);
    if let Err(resp) =
        validate_provider_doctor_context(&state, body.provider_id, body.doctor_id).await
    {
        return resp;
    }
    if let Some(provider_id) = body.provider_id {
        let existing_provider: Option<Option<Uuid>> = match client_reference.as_deref() {
            Some(reference) => match sqlx::query_scalar(
                "SELECT provider_id FROM order_leistungen WHERE order_id = $1 AND client_reference = $2",
            )
            .bind(order_id)
            .bind(reference)
            .fetch_optional(&state.db)
            .await
            {
                Ok(value) => value,
                Err(e) => {
                    tracing::error!(error = %e, order_id = %order_id, "Failed to load existing service line");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to add service");
                }
            },
            None => None,
        };
        if existing_provider != Some(Some(provider_id)) {
            match gmed_ops_core::assignment_eligibility::provider_accepts_new_work(
                &state.db,
                provider_id,
            )
            .await
            {
                Ok(Some(false)) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        gmed_ops_core::assignment_eligibility::INACTIVE_PROVIDER_MESSAGE,
                    );
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::error!(error = %e, provider_id = %provider_id, "Failed to check provider status");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to add service");
                }
            }
        }
    }
    let external_document_id = match resolve_external_document_id_for_leistung(
        &state,
        order_id,
        passthrough,
        body.external_document_id,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Some(appointment_id) = body.source_medical_appointment_id {
        match sqlx::query_as::<_, (bool, bool)>(
            r#"SELECT COALESCE(appointment.order_id = $2
                       AND appointment.appointment_type = 'medical'
                       AND appointment.status <> 'cancelled', false) AS usable,
                      EXISTS (SELECT 1 FROM order_leistungen line
                              WHERE line.source_medical_appointment_id = appointment.id) AS linked
               FROM appointments appointment
               WHERE appointment.id = $1"#,
        )
        .bind(appointment_id)
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some((true, false))) => {}
            Ok(Some((true, true))) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "appointment_already_has_service",
                    "The appointment already has its service line",
                );
            }
            Ok(_) => {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "appointment_not_in_order",
                    "The appointment is not a medical appointment of this order",
                );
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "check the appointment of a new service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to add service");
            }
        }
        if passthrough {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "A pass-through cost cannot be linked to an appointment",
            );
        }
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %order_id, "begin add leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let terms_before = match client_terms::lock_before(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order terms for a new service");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let upserted = sqlx::query(
        "INSERT INTO order_leistungen (
             order_id, patient_id, agency_service_id, agency_service_price_version_id,
             description, quantity, unit_price, currency, vat_rate,
             is_cost_passthrough, provider_id, doctor_id, external_document_id,
             notes, client_reference,
             planned_partner_cost_net, planned_partner_cost_vat,
             planned_partner_cost_gross, tax_profile_id, vat_source, discount_percent,
             source_medical_appointment_id
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
                 $16, $17, $18, $19, $20, $21, $22)
         ON CONFLICT (order_id, client_reference) DO UPDATE SET
             patient_id = EXCLUDED.patient_id,
             agency_service_id = EXCLUDED.agency_service_id,
             agency_service_price_version_id = EXCLUDED.agency_service_price_version_id,
             description = EXCLUDED.description,
             quantity = EXCLUDED.quantity,
             unit_price = EXCLUDED.unit_price,
             currency = EXCLUDED.currency,
             vat_rate = EXCLUDED.vat_rate,
             discount_percent = EXCLUDED.discount_percent,
             tax_profile_id = EXCLUDED.tax_profile_id,
             vat_source = EXCLUDED.vat_source,
             is_cost_passthrough = EXCLUDED.is_cost_passthrough,
             provider_id = EXCLUDED.provider_id,
             doctor_id = EXCLUDED.doctor_id,
             external_document_id = EXCLUDED.external_document_id,
             notes = EXCLUDED.notes,
             planned_partner_cost_net = EXCLUDED.planned_partner_cost_net,
             planned_partner_cost_vat = EXCLUDED.planned_partner_cost_vat,
             planned_partner_cost_gross = EXCLUDED.planned_partner_cost_gross
         WHERE order_leistungen.planned_partner_cost_net = EXCLUDED.planned_partner_cost_net
           AND order_leistungen.planned_partner_cost_vat = EXCLUDED.planned_partner_cost_vat
           AND order_leistungen.planned_partner_cost_gross = EXCLUDED.planned_partner_cost_gross
           -- Only a planned line is rewritten: a delivered, approved, invoiced
           -- or cancelled line keeps the terms it was delivered and billed on.
           AND order_leistungen.status = 'planned'
         RETURNING id, (xmax = 0) AS inserted",
    )
    .bind(order_id)
    .bind(service_patient_id)
    .bind(body.agency_service_id)
    .bind(agency_service_price_version_id)
    .bind(&description)
    .bind(qty)
    .bind(price)
    .bind(&order_currency)
    .bind(vat)
    .bind(passthrough)
    .bind(body.provider_id)
    .bind(body.doctor_id)
    .bind(external_document_id)
    .bind(body.notes)
    .bind(client_reference.as_deref())
    .bind(planned_cost_net)
    .bind(planned_cost_vat)
    .bind(planned_cost_gross)
    .bind(tax_profile_id)
    .bind(vat_source)
    .bind(discount_percent)
    .bind(body.source_medical_appointment_id)
    .fetch_optional(&mut *transaction)
    .await;
    match upserted {
        Ok(Some(r)) => {
            let id: Uuid = r.try_get("id").unwrap_or_default();
            let inserted: bool = r.try_get("inserted").unwrap_or(false);
            if let Err(error) = sync_order_total_estimated(&mut transaction, order_id).await {
                tracing::error!(%error, %order_id, "sync order total for a service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            let allow_keep_signature = body.keep_signature
                && !body.confirm_signature_reset
                && inserted
                && terms_before.is_signed_patient()
                && terms_before.allows_keep_signature_on_add();
            let terms_change = if allow_keep_signature {
                if let Err(error) = sqlx::query(
                    "UPDATE order_leistungen
                     SET added_keeping_signature_at = now()
                     WHERE id = $1",
                )
                .bind(id)
                .execute(&mut *transaction)
                .await
                {
                    tracing::error!(%error, %order_id, leistung_id = %id, "stamp keep-signature flag on added service");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
                if let Err(error) = client_terms::preserve_signature_for_added_service(
                    &mut transaction,
                    order_id,
                    &terms_before,
                    Some(auth.user_id),
                    id,
                )
                .await
                {
                    tracing::error!(%error, %order_id, "preserve signed order terms for added service");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
                client_terms::TermsChange::Unchanged
            } else {
                let change = match client_terms::settle(
                    &mut transaction,
                    order_id,
                    &terms_before,
                    body.confirm_signature_reset,
                    Some(auth.user_id),
                    "order_service",
                )
                .await
                {
                    Ok(change) => change,
                    Err(client_terms::TermsError::Refused(_))
                        if body.keep_signature
                            && !body.confirm_signature_reset
                            && !terms_before.allows_keep_signature_on_add() =>
                    {
                        return client_terms::keep_signature_phase_refusal();
                    }
                    Err(client_terms::TermsError::Refused(response)) => return response,
                    Err(client_terms::TermsError::Database(error)) => {
                        tracing::error!(%error, %order_id, "check signed order terms for a service");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                };
                if !inserted
                    && (body.confirm_signature_reset
                        || !matches!(change, client_terms::TermsChange::Unchanged))
                    && let Err(error) = sqlx::query(
                        "UPDATE order_leistungen
                         SET added_keeping_signature_at = NULL
                         WHERE id = $1 AND added_keeping_signature_at IS NOT NULL",
                    )
                    .bind(id)
                    .execute(&mut *transaction)
                    .await
                {
                    tracing::error!(%error, %order_id, leistung_id = %id, "clear keep-signature flag after commercial update");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
                change
            };
            if let Err(error) = audit::write_in_transaction(
                &mut transaction,
                &audit::domain_event(
                    if inserted {
                        "add_order_leistung"
                    } else {
                        "update_order_leistung"
                    },
                    Some(auth.user_id),
                    "order_leistung",
                    Some(id),
                    serde_json::json!({
                        "order_id": order_id,
                        "description": &description,
                        "quantity": qty,
                        "unit_price": price,
                        "currency": &order_currency,
                        "vat_rate": vat,
                        "is_cost_passthrough": passthrough,
                        "inserted": inserted,
                        "keep_signature": allow_keep_signature,
                    }),
                ),
            )
            .await
            {
                tracing::error!(%error, %order_id, leistung_id = %id, "audit add leistung");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            if let Err(error) = transaction.commit().await {
                tracing::error!(%error, %order_id, "commit add leistung");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            let signature_reset = terms_change.signature_reset();
            if inserted {
                gmed_server_core::realtime::publish_order_event(
                    &state,
                    Some(auth.user_id),
                    "order.leistung_added",
                    order_id,
                    serde_json::json!({
                        "leistung_id": id,
                        "description": description,
                        "is_cost_passthrough": passthrough,
                    }),
                )
                .await;
                (
                    StatusCode::CREATED,
                    Json(serde_json::json!({"id": id, "signature_reset": signature_reset})),
                )
                    .into_response()
            } else {
                (
                    StatusCode::OK,
                    Json(serde_json::json!({
                        "id": id,
                        "idempotent_replay": true,
                        "signature_reset": signature_reset,
                    })),
                )
                    .into_response()
            }
        }
        Ok(None) => {
            drop(transaction);
            let Some(client_reference) = client_reference else {
                tracing::error!(order_id = %order_id, "leistung insert returned no row without a client reference");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            };
            match sqlx::query(
                r#"SELECT id, planned_partner_cost_net, planned_partner_cost_vat,
                          planned_partner_cost_gross, status,
                          (quantity = $3 AND unit_price = $4 AND vat_rate = $5
                           AND is_cost_passthrough = $6 AND discount_percent = $7) AS same_terms
                   FROM order_leistungen
                   WHERE order_id = $1 AND client_reference = $2"#,
            )
            .bind(order_id)
            .bind(&client_reference)
            .bind(qty)
            .bind(price)
            .bind(vat)
            .bind(passthrough)
            .bind(discount_percent)
            .fetch_optional(&state.db)
            .await
            {
                Ok(Some(row)) => {
                    let line_status = row.try_get::<String, _>("status").unwrap_or_default();
                    if line_status != "planned"
                        && !row.try_get::<bool, _>("same_terms").unwrap_or(false)
                    {
                        return err(
                            StatusCode::CONFLICT,
                            "The service is no longer planned and its terms cannot change",
                        );
                    }
                    let same_cost = row
                        .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_net")
                        .is_ok_and(|value| value == planned_cost_net)
                        && row
                            .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_vat")
                            .is_ok_and(|value| value == planned_cost_vat)
                        && row
                            .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_gross")
                            .is_ok_and(|value| value == planned_cost_gross);
                    if !same_cost {
                        return err(
                            StatusCode::CONFLICT,
                            "client_reference was already used with another planned partner cost",
                        );
                    }
                    Json(serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "idempotent_replay": true,
                    }))
                    .into_response()
                }
                Ok(None) => {
                    tracing::error!(order_id = %order_id, client_reference = %client_reference, "idempotent leistung is missing after conflict");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                }
                Err(e) => {
                    tracing::error!(error = %e, order_id = %order_id, client_reference = %client_reference, "load idempotent leistung");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                }
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "add leistung");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn sync_lead_wizard_leistungen<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<SyncLeadWizardLeistungenRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::OrdersEdit) {
        return resp;
    }
    match can_access_order_preparation_with_deps(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let order_lead_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT source_lead_id FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load lead wizard order for service sync");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to sync order services",
            );
        }
    };
    if order_lead_id != Some(body.lead_id) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order does not belong to the selected lead",
        );
    }

    let prefix = format!("lead-wizard:{}:", body.lead_id);
    if body.client_references.len() > 200
        || body
            .client_references
            .iter()
            .any(|value| !value.starts_with(&prefix))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid lead wizard service references",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "begin lead wizard service sync");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to sync order services",
            );
        }
    };
    let terms_before = match client_terms::lock_before(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "lock order terms for service sync");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to sync order services",
            );
        }
    };
    let removable_ids = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM order_leistungen
           WHERE order_id = $1
             AND client_reference LIKE $2
             AND NOT (client_reference = ANY($3::text[]))
             AND status = 'planned'
           FOR UPDATE"#,
    )
    .bind(order_id)
    .bind(format!("{}%", prefix))
    .bind(&body.client_references)
    .fetch_all(&mut *transaction)
    .await
    {
        Ok(ids) => ids,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, lead_id = %body.lead_id, "lock lead wizard services for sync");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to sync order services",
            );
        }
    };
    if !removable_ids.is_empty() {
        let referenced = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1
                   FROM order_leistung_planned_cost_changes history
                   WHERE history.order_leistung_id = ANY($1::uuid[])
               ) OR EXISTS (
                   SELECT 1
                   FROM external_invoices external
                   WHERE external.order_leistung_id = ANY($1::uuid[])
               )"#,
        )
        .bind(&removable_ids)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, lead_id = %body.lead_id, "check lead wizard service financial references");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to sync order services",
                );
            }
        };
        if referenced {
            return err(
                StatusCode::CONFLICT,
                "A planned service with financial history or a linked provider invoice cannot be removed",
            );
        }
    }
    let deleted = match sqlx::query("DELETE FROM order_leistungen WHERE id = ANY($1::uuid[])")
        .bind(&removable_ids)
        .execute(&mut *transaction)
        .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            if error
                .as_database_error()
                .and_then(|database| database.code())
                .is_some_and(|code| code == "23503")
            {
                return err(
                    StatusCode::CONFLICT,
                    "A planned service acquired financial references and cannot be removed",
                );
            }
            tracing::error!(error = %error, order_id = %order_id, lead_id = %body.lead_id, "delete unreferenced lead wizard services");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to sync order services",
            );
        }
    };
    if let Err(error) = sync_order_total_estimated(&mut transaction, order_id).await {
        tracing::error!(error = %error, order_id = %order_id, "sync order total after service sync");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to sync order services",
        );
    }
    let terms_change = match client_terms::settle(
        &mut transaction,
        order_id,
        &terms_before,
        body.confirm_signature_reset,
        Some(auth.user_id),
        "lead_wizard_service_sync",
    )
    .await
    {
        Ok(change) => change,
        Err(client_terms::TermsError::Refused(response)) => return response,
        Err(client_terms::TermsError::Database(error)) => {
            tracing::error!(error = %error, order_id = %order_id, "check signed order terms for service sync");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to sync order services",
            );
        }
    };
    if deleted > 0
        && let Err(error) = audit::write_in_transaction(
            &mut transaction,
            &audit::domain_event(
                "sync_lead_wizard_order_services",
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "lead_id": body.lead_id,
                    "removed_count": deleted,
                }),
            ),
        )
        .await
    {
        tracing::error!(error = %error, order_id = %order_id, lead_id = %body.lead_id, "audit lead wizard service sync");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to sync order services",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, order_id = %order_id, lead_id = %body.lead_id, "commit lead wizard service sync");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to sync order services",
        );
    }
    Json(serde_json::json!({
        "ok": true,
        "removed_count": deleted,
        "signature_reset": terms_change.signature_reset(),
    }))
    .into_response()
}

pub(super) async fn update_leistung_planned_cost<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateLeistungPlannedCostRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::InvoicesFinance) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let parse_amount = |raw: &str| raw.trim().parse::<rust_decimal::Decimal>();
    let (amount_net, amount_vat, amount_gross) = match (
        parse_amount(&body.amount_net),
        parse_amount(&body.amount_vat),
        parse_amount(&body.amount_gross),
    ) {
        (Ok(net), Ok(vat), Ok(gross)) => {
            match validate_money_components(net, vat, gross, "Planned partner cost") {
                Ok(values) => values,
                Err(response) => return response,
            }
        }
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Planned partner cost amounts must be decimals",
            );
        }
    };
    let reason = body.reason.trim();
    if reason.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A reason for the planned cost change is required",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, leistung_id = %leistung_id, "begin planned cost update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update planned cost",
            );
        }
    };
    let current = match sqlx::query(
        r#"SELECT planned_partner_cost_net, planned_partner_cost_vat,
                  planned_partner_cost_gross
           FROM order_leistungen
           WHERE id = $1 AND order_id = $2
           FOR UPDATE"#,
    )
    .bind(leistung_id)
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order service not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, leistung_id = %leistung_id, "lock order service planned cost");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update planned cost",
            );
        }
    };

    let existing = match sqlx::query(
        r#"SELECT id, next_net, next_vat, next_gross, reason
           FROM order_leistung_planned_cost_changes
           WHERE order_leistung_id = $1 AND request_id = $2"#,
    )
    .bind(leistung_id)
    .bind(body.request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, leistung_id = %leistung_id, "load planned cost idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update planned cost",
            );
        }
    };
    if let Some(existing) = existing {
        let same_payload = existing
            .try_get::<rust_decimal::Decimal, _>("next_net")
            .is_ok_and(|value| value == amount_net)
            && existing
                .try_get::<rust_decimal::Decimal, _>("next_vat")
                .is_ok_and(|value| value == amount_vat)
            && existing
                .try_get::<rust_decimal::Decimal, _>("next_gross")
                .is_ok_and(|value| value == amount_gross)
            && existing
                .try_get::<String, _>("reason")
                .is_ok_and(|value| value == reason);
        if !same_payload {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another planned cost change",
            );
        }
        if let Err(error) = transaction.commit().await {
            tracing::error!(error = %error, order_id = %order_id, leistung_id = %leistung_id, "commit planned cost replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update planned cost",
            );
        }
        return Json(serde_json::json!({
            "change_id": existing.try_get::<Uuid, _>("id").unwrap_or_default(),
            "amount_net": economics_money(amount_net),
            "amount_vat": economics_money(amount_vat),
            "amount_gross": economics_money(amount_gross),
            "idempotent_replay": true,
        }))
        .into_response();
    }

    let previous_net = current
        .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_net")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let previous_vat = current
        .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_vat")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let previous_gross = current
        .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let change_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistung_planned_cost_changes (
               request_id, order_leistung_id,
               previous_net, previous_vat, previous_gross,
               next_net, next_vat, next_gross, reason, changed_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(leistung_id)
    .bind(previous_net)
    .bind(previous_vat)
    .bind(previous_gross)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(reason)
    .bind(auth.user_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(id) => id,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, leistung_id = %leistung_id, "journal planned cost change");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update planned cost",
            );
        }
    };
    if let Err(error) = sqlx::query(
        r#"UPDATE order_leistungen
           SET planned_partner_cost_net = $3,
               planned_partner_cost_vat = $4,
               planned_partner_cost_gross = $5
           WHERE id = $1 AND order_id = $2"#,
    )
    .bind(leistung_id)
    .bind(order_id)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(error = %error, order_id = %order_id, leistung_id = %leistung_id, "persist planned cost");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update planned cost",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, order_id = %order_id, leistung_id = %leistung_id, "commit planned cost update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update planned cost",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "update_order_service_planned_cost",
        Some(auth.user_id),
        "order_leistung",
        Some(leistung_id),
        serde_json::json!({
            "order_id": order_id,
            "change_id": change_id,
            "request_id": body.request_id,
            "previous_gross": economics_money(previous_gross),
            "next_gross": economics_money(amount_gross),
            "reason": reason,
        }),
    ));
    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_planned_cost_updated",
        order_id,
        serde_json::json!({
            "leistung_id": leistung_id,
            "change_id": change_id,
        }),
    )
    .await;

    Json(serde_json::json!({
        "change_id": change_id,
        "amount_net": economics_money(amount_net),
        "amount_vat": economics_money(amount_vat),
        "amount_gross": economics_money(amount_gross),
        "idempotent_replay": false,
    }))
    .into_response()
}
