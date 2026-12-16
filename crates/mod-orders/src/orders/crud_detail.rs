use super::*;

pub(super) async fn get_order<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }

    let order = match sqlx::query(
        r#"SELECT o.id, o.order_number,
                  COALESCE(o.patient_id, l.converted_patient_id) AS patient_id,
                  o.source_lead_id, o.contract_id,
                  o.case_id, cs.case_id AS case_code,
                  o.phase, o.status, o.date_from, o.date_to,
                  COALESCE(o.intake_state = 'draft', false) AS is_preparing,
                  o.needs_description, o.signed_patient,
                  o.signed_agency, o.client_signed_terms, o.client_terms_changed_at,
                  COALESCE(order_service_total_gross(o.id), o.total_estimated) AS total_estimated,
                  o.total_actual, UPPER(o.currency) AS currency,
                  o.prepayment_required, o.prepayment_amount, o.prepayment_due_at,
                  o.created_at, o.updated_at, o.cancellation_reason, o.cancelled_at,
                  o.cancelled_by, cancelled_user.name AS cancelled_by_name,
                  settlement.id AS termination_settlement_id,
                  settlement.status AS termination_settlement_status,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS p_pid
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           LEFT JOIN patients p ON p.id = COALESCE(o.patient_id, l.converted_patient_id)
           LEFT JOIN cases cs ON cs.id = o.case_id
           LEFT JOIN order_termination_settlements settlement ON settlement.order_id = o.id
           LEFT JOIN users cancelled_user ON cancelled_user.id = o.cancelled_by
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(o)) => o,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, "get order");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let order_db_id = order.try_get::<Uuid, _>("id").unwrap_or(order_id);
    let order_number = order
        .try_get::<String, _>("order_number")
        .unwrap_or_default();
    let patient_id = order
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let source_lead_id = order
        .try_get::<Option<Uuid>, _>("source_lead_id")
        .unwrap_or_default();
    let contract_id = order
        .try_get::<Option<Uuid>, _>("contract_id")
        .unwrap_or_default();
    let case_id = order
        .try_get::<Option<Uuid>, _>("case_id")
        .unwrap_or_default();
    let case_code = order
        .try_get::<Option<String>, _>("case_code")
        .unwrap_or_default();
    let phase = order.try_get::<String, _>("phase").unwrap_or_default();
    let status = order.try_get::<String, _>("status").unwrap_or_default();
    let order_date_from = order
        .try_get::<Option<chrono::NaiveDate>, _>("date_from")
        .unwrap_or_default();
    let order_date_to = order
        .try_get::<Option<chrono::NaiveDate>, _>("date_to")
        .unwrap_or_default();
    let preparing = order.try_get::<bool, _>("is_preparing").unwrap_or(false);
    let needs_description = order
        .try_get::<Option<String>, _>("needs_description")
        .unwrap_or_default();
    let signed_patient = order.try_get::<bool, _>("signed_patient").unwrap_or(false);
    let signed_agency = order.try_get::<bool, _>("signed_agency").unwrap_or(false);
    let client_signature = client_terms::signature_payload(
        signed_patient,
        order
            .try_get::<Option<serde_json::Value>, _>("client_signed_terms")
            .unwrap_or_default()
            .as_ref(),
        order
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("client_terms_changed_at")
            .unwrap_or_default(),
    );
    let total_estimated = order
        .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
        .unwrap_or_default();
    let total_actual = order
        .try_get::<Option<rust_decimal::Decimal>, _>("total_actual")
        .unwrap_or_default();
    let order_currency = order
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let created_at = order
        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let updated_at = order
        .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")
        .unwrap_or(created_at);
    let patient_name = [
        order
            .try_get::<Option<String>, _>("subject_first_name")
            .unwrap_or_default(),
        order
            .try_get::<Option<String>, _>("subject_last_name")
            .unwrap_or_default(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let patient_pid = order
        .try_get::<Option<String>, _>("p_pid")
        .unwrap_or_default();

    let read_scope = OrderReadScope::for_role(auth.role);
    if read_scope.is_scoped() {
        match can_access_scoped_order(&state, &auth, order_db_id, patient_id, &deps).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(resp) => return resp,
        }
        return match scoped_order_detail(&state, &order, order_db_id, read_scope).await {
            Ok(payload) => Json(payload).into_response(),
            Err(resp) => resp,
        };
    }

    match can_access_order_preparation_with_deps(&state, &auth, order_db_id, patient_id, &deps)
        .await
    {
        Ok(true) => {}
        Ok(false) => return order_draft_refusal(&state, &auth, order_db_id).await,
        Err(resp) => return resp,
    }

    let can_view_medical = auth.can(Capability::PatientsMedicalView);
    let visible_needs_description = can_view_medical.then_some(needs_description).flatten();

    let leistungen_fut = async {
        let appointment_day = gmed_ops_core::service_day::appointment_day_sql("ol");
        let sql = format!(
            r#"SELECT ol.id, ol.description, ol.quantity, ol.unit_price, ol.currency, ol.vat_rate,
                      ol.patient_billable, ol.not_billable_reason,
                      ol.discount_percent,
                      ol.is_cost_passthrough, ol.status, ol.delivered_at, ol.service_date,
                      {appointment_day} AS appointment_day,
                      ol.basket_added_at,
                      ol.approved_at, ol.notes,
                      ol.cancelled_at, ol.cancellation_reason,
                      ol.client_reference,
                      ol.provider_id, ol.doctor_id, ol.source_interpreter_report_id,
                      ol.source_medical_appointment_id, ol.source_order_amendment_id,
                      ol.source_service_group_id, ol.agency_service_id,
                      ol.agency_service_price_version_id,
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
                      billing.invoiced_quantity, billing.invoice_count, billing.billing_invoice_count,
                      billing.all_invoices_paid, billing.any_payment,
                      billing.invoice_references,
                      doc.auto_name AS external_document_auto_name,
                      doc.original_filename AS external_document_filename,
                      source_report.report_text AS source_report_text,
                      source_report.hours AS source_report_hours,
                      COALESCE(source_appointment.title, report_appointment.title) AS source_appointment_title,
                      COALESCE(source_appointment.date, report_appointment.date) AS source_appointment_date
               FROM order_leistungen ol
               LEFT JOIN interpreter_reports source_report
                 ON source_report.id = ol.source_interpreter_report_id
               -- A readable charge source instead of raw ids (QA C3-11): the
               -- completed visit, or the visit of the interpreter report.
               LEFT JOIN appointments source_appointment
                 ON source_appointment.id = ol.source_medical_appointment_id
               LEFT JOIN appointments report_appointment
                 ON report_appointment.id = source_report.appointment_id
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
               LEFT JOIN LATERAL (
                   -- An invoice whose line for this service is credited in full
                   -- (the whole invoice, or the line by a line credit note) no
                   -- longer bills the service: it neither counts as invoiced nor
                   -- as paid (QA D3-07: a fully credited transfer read
                   -- "Полностью оплачено" from the stored invoice status).
                   SELECT
                       COALESCE(SUM(item.invoiced_quantity) FILTER (WHERE NOT item.line_credited), 0)
                           AS invoiced_quantity,
                       COUNT(*) AS invoice_count,
                       COUNT(*) FILTER (WHERE NOT item.line_credited) AS billing_invoice_count,
                       COALESCE(BOOL_AND(item.balance_due <= 0) FILTER (WHERE NOT item.line_credited), false)
                           AS all_invoices_paid,
                       COALESCE(BOOL_OR(item.settled_amount > 0) FILTER (WHERE NOT item.line_credited), false)
                           AS any_payment,
                       COALESCE(
                           JSONB_AGG(
                               JSONB_BUILD_OBJECT(
                                   'invoice_id', item.invoice_id,
                                   'invoice_number', item.invoice_number,
                                   'invoice_status', item.invoice_status,
                                   'invoice_display_status', item.invoice_display_status,
                                   'line_quantity', item.invoiced_quantity,
                                   'line_gross', item.line_gross,
                                   'line_credited', item.line_credited,
                                   'invoice_balance_due', item.balance_due
                               )
                               ORDER BY item.issued_at, item.invoice_id
                           ),
                           '[]'::jsonb
                       ) AS invoice_references
                   FROM (
                       SELECT
                           invoice.id AS invoice_id,
                           invoice.invoice_number,
                           invoice.status AS invoice_status,
                           CASE
                               WHEN invoice.total_gross > 0
                                    AND invoice.credited_amount >= invoice.total_gross
                                   THEN 'credited'
                               ELSE invoice.status
                           END AS invoice_display_status,
                           invoice.issued_at,
                           SUM(allocation.quantity) AS invoiced_quantity,
                           SUM(allocation.amount_gross) AS line_gross,
                           (invoice.total_gross > 0 AND invoice.credited_amount >= invoice.total_gross)
                           OR (
                               SUM(allocation.amount_gross) > 0
                               AND SUM(COALESCE(line_credit.amount_gross, 0))
                                   + CASE WHEN invoice.total_gross > 0
                                          THEN SUM(allocation.amount_gross)
                                               * MAX(COALESCE(legacy_credit.amount_gross, 0))
                                               / invoice.total_gross
                                          ELSE 0 END
                                   >= SUM(allocation.amount_gross)
                           ) AS line_credited,
                           GREATEST(
                               invoice.total_gross
                                   - invoice.credited_amount
                                   - invoice.paid_amount
                                   - COALESCE(invoice.prepayment_applied_amount, 0),
                               0
                           ) AS balance_due,
                           LEAST(
                               invoice.total_gross - invoice.credited_amount,
                               invoice.paid_amount
                                   + COALESCE(invoice.prepayment_applied_amount, 0)
                           ) AS settled_amount
                       FROM invoice_service_billings allocation
                       JOIN invoices invoice ON invoice.id = allocation.invoice_id
                       -- Credit notes with lines reduce only the credited lines.
                       LEFT JOIN LATERAL (
                           SELECT COALESCE(SUM(
                                      CASE WHEN credit.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                      * COALESCE(NULLIF(credited.value ->> 'line_gross', '')::NUMERIC, 0)
                                  ), 0) AS amount_gross
                           FROM invoice_credit_note_transactions credit
                           CROSS JOIN LATERAL jsonb_array_elements(credit.line_items) AS credited(value)
                           WHERE credit.invoice_id = invoice.id
                             AND credit.line_items IS NOT NULL
                             AND jsonb_typeof(credit.line_items) = 'array'
                             AND jsonb_typeof(invoice.line_items) = 'array'
                             AND (
                                 CASE
                                     WHEN allocation.invoice_line_index IS NOT NULL
                                         THEN (credited.value ->> 'invoice_line_index')::INTEGER
                                              = allocation.invoice_line_index
                                     ELSE NULLIF(
                                         invoice.line_items
                                             -> ((credited.value ->> 'invoice_line_index')::INTEGER)
                                             ->> 'quote_line_index',
                                         ''
                                     )::INTEGER = allocation.quote_line_index
                                 END
                             )
                       ) line_credit ON true
                       -- Credit notes without lines are spread over the invoice.
                       LEFT JOIN LATERAL (
                           SELECT COALESCE(SUM(
                                      CASE WHEN credit.transaction_type = 'credit_note'
                                           THEN credit.amount_gross ELSE -credit.amount_gross END
                                  ), 0) AS amount_gross
                           FROM invoice_credit_note_transactions credit
                           WHERE credit.invoice_id = invoice.id
                             AND credit.line_items IS NULL
                       ) legacy_credit ON true
                       -- Estimate allocations and lines outside the estimate
                       -- (QA3 A S2-2); a final's credit of a never delivered
                       -- quantity is not a billing of the line.
                       WHERE allocation.order_leistung_id = ol.id
                         AND allocation.order_id = ol.order_id
                         AND allocation.quantity > 0
                         -- A draft only reserves the service; it is billed once
                         -- the invoice is released.
                         AND invoice.released_at IS NOT NULL
                         AND invoice.status <> 'cancelled'
                       GROUP BY invoice.id
                   ) item
               ) billing ON true
               LEFT JOIN documents doc ON doc.id = ol.external_document_id
               WHERE ol.order_id = $1
               ORDER BY ol.created_at"#
        );
        sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(order_id)
            .fetch_all(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, order_id = %order_id, "load order services");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load order services",
                )
            })
    };

    let specialty_names_fut = async {
        if can_view_medical {
            order_specialty_names(&state, order_db_id)
                .await
                .map(Some)
                .map_err(|error| {
                    tracing::error!(error = %error, order_id = %order_id, "load order specialties");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order")
                })
        } else {
            Ok(None)
        }
    };

    let can_view_line_billing = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
    );
    let can_view_order_costs = matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant);
    let map_leistungen = |leistungen: Vec<sqlx::postgres::PgRow>| {
        let mut leist_json = Vec::with_capacity(leistungen.len());
        for l in leistungen {
            let quantity = l
                .try_get::<rust_decimal::Decimal, _>("quantity")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let invoiced_quantity = l
                .try_get::<rust_decimal::Decimal, _>("invoiced_quantity")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let invoice_count = l.try_get::<i64, _>("invoice_count").unwrap_or_default();
            let billing_invoice_count = l
                .try_get::<i64, _>("billing_invoice_count")
                .unwrap_or_default();
            let all_invoices_paid = l.try_get::<bool, _>("all_invoices_paid").unwrap_or(false);
            let any_payment = l.try_get::<bool, _>("any_payment").unwrap_or(false);
            let patient_billable = l.try_get::<bool, _>("patient_billable").unwrap_or(true);
            let billing_status = if !patient_billable && billing_invoice_count == 0 {
                "not_billable"
            } else if invoice_count == 0 {
                "not_invoiced"
            } else if billing_invoice_count == 0 {
                "credited"
            } else if invoiced_quantity < quantity {
                "partially_invoiced"
            } else if all_invoices_paid {
                "paid"
            } else if any_payment {
                "partially_paid"
            } else {
                "awaiting_payment"
            };
            leist_json.push(serde_json::json!({
                "id": l.try_get::<Uuid, _>("id").unwrap_or_default(),
                "description": l.try_get::<String, _>("description").unwrap_or_default(),
                "quantity": quantity,
                "unit_price": l.try_get::<rust_decimal::Decimal, _>("unit_price").unwrap_or(rust_decimal::Decimal::ZERO),
                "currency": l.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                "vat_rate": l.try_get::<rust_decimal::Decimal, _>("vat_rate").unwrap_or(rust_decimal::Decimal::ZERO),
                "discount_percent": l.try_get::<rust_decimal::Decimal, _>("discount_percent").unwrap_or(rust_decimal::Decimal::ZERO),
                "tax_profile_id": l.try_get::<Option<Uuid>, _>("tax_profile_id").unwrap_or_default(),
                "tax_profile_name": l.try_get::<Option<String>, _>("tax_profile_name").unwrap_or_default(),
                "tax_profile_key": l.try_get::<Option<String>, _>("tax_profile_key").unwrap_or_default(),
                "tax_profile_category": l.try_get::<Option<String>, _>("tax_profile_category").unwrap_or_default(),
                "is_cost_passthrough": l.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
                "status": l.try_get::<String, _>("status").unwrap_or_default(),
                "delivered_at": l.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("delivered_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                "service_date": l.try_get::<Option<chrono::NaiveDate>, _>("service_date").unwrap_or_default().map(|v| v.to_string()),
                "appointment_day": l.try_get::<Option<chrono::NaiveDate>, _>("appointment_day").unwrap_or_default().map(|v| v.to_string()),
                "approved_at": l.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                "cancelled_at": l.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("cancelled_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                "cancellation_reason": l.try_get::<Option<String>, _>("cancellation_reason").unwrap_or_default(),
                "notes": order_line_notes_for_reader(
                    &auth,
                    l.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    l.try_get::<Option<Uuid>, _>("source_interpreter_report_id").unwrap_or_default(),
                    l.try_get::<Option<String>, _>("source_report_text").unwrap_or_default().as_deref(),
                ),
                "client_reference": l.try_get::<Option<String>, _>("client_reference").unwrap_or_default(),
                "provider_id": l.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                "provider_name": l.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                "provider_taxonomy_node_id": l.try_get::<Option<Uuid>, _>("provider_taxonomy_node_id").unwrap_or_default(),
                "provider_taxonomy_node_code": l.try_get::<Option<String>, _>("provider_taxonomy_node_code").unwrap_or_default(),
                "provider_taxonomy_node_name_de": l.try_get::<Option<String>, _>("provider_taxonomy_node_name_de").unwrap_or_default(),
                "provider_taxonomy_node_name_ru": l.try_get::<Option<String>, _>("provider_taxonomy_node_name_ru").unwrap_or_default(),
                "doctor_id": can_view_medical
                    .then(|| l.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default())
                    .flatten(),
                "doctor_name": can_view_medical
                    .then(|| l.try_get::<Option<String>, _>("doctor_name").unwrap_or_default())
                    .flatten(),
                "source_interpreter_report_id": l.try_get::<Option<Uuid>, _>("source_interpreter_report_id").unwrap_or_default(),
                "source_medical_appointment_id": can_view_medical
                    .then(|| l.try_get::<Option<Uuid>, _>("source_medical_appointment_id").unwrap_or_default())
                    .flatten(),
                "source_order_amendment_id": l.try_get::<Option<Uuid>, _>("source_order_amendment_id").unwrap_or_default(),
                "source_service_group_id": l.try_get::<Option<Uuid>, _>("source_service_group_id").unwrap_or_default(),
                "source_appointment_title": can_view_medical
                    .then(|| l.try_get::<Option<String>, _>("source_appointment_title").unwrap_or_default())
                    .flatten(),
                "source_appointment_date": l.try_get::<Option<chrono::NaiveDate>, _>("source_appointment_date").unwrap_or_default().map(|value| value.to_string()),
                "source_report_hours": l.try_get::<Option<rust_decimal::Decimal>, _>("source_report_hours").unwrap_or_default().map(|value| value.normalize().to_string()),
                "agency_service_id": l.try_get::<Option<Uuid>, _>("agency_service_id").unwrap_or_default(),
                "agency_service_price_version_id": l.try_get::<Option<Uuid>, _>("agency_service_price_version_id").unwrap_or_default(),
                "agency_service_key": l.try_get::<Option<String>, _>("agency_service_key").unwrap_or_default(),
                "agency_service_name": l.try_get::<Option<String>, _>("agency_service_name").unwrap_or_default(),
                "agency_service_description": l.try_get::<Option<String>, _>("agency_service_description").unwrap_or_default(),
                "agency_service_unit_label": l.try_get::<Option<String>, _>("agency_service_unit_label").unwrap_or_default(),
                "agency_service_key_snapshot": l.try_get::<Option<String>, _>("agency_service_key_snapshot").unwrap_or_default(),
                "agency_service_name_snapshot": l.try_get::<Option<String>, _>("agency_service_name_snapshot").unwrap_or_default(),
                "agency_service_description_snapshot": l.try_get::<Option<String>, _>("agency_service_description_snapshot").unwrap_or_default(),
                "agency_service_description_items_snapshot": l.try_get::<Option<serde_json::Value>, _>("agency_service_description_items_snapshot").unwrap_or_default(),
                "agency_service_unit_label_snapshot": l.try_get::<Option<String>, _>("agency_service_unit_label_snapshot").unwrap_or_default(),
                "unit_price_snapshot": l.try_get::<Option<rust_decimal::Decimal>, _>("unit_price_snapshot").unwrap_or_default(),
                "currency_snapshot": l.try_get::<Option<String>, _>("currency_snapshot").unwrap_or_default(),
                "vat_rate_snapshot": l.try_get::<Option<rust_decimal::Decimal>, _>("vat_rate_snapshot").unwrap_or_default(),
                "planned_partner_cost_net": can_view_order_costs.then(|| l.try_get::<rust_decimal::Decimal, _>("planned_partner_cost_net").unwrap_or(rust_decimal::Decimal::ZERO)),
                "planned_partner_cost_vat": can_view_order_costs.then(|| l.try_get::<rust_decimal::Decimal, _>("planned_partner_cost_vat").unwrap_or(rust_decimal::Decimal::ZERO)),
                "planned_partner_cost_gross": can_view_order_costs.then(|| l.try_get::<rust_decimal::Decimal, _>("planned_partner_cost_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
                "billing_status": can_view_line_billing.then_some(billing_status),
                "patient_billable": patient_billable,
                "not_billable_reason": can_view_line_billing
                    .then(|| l.try_get::<Option<String>, _>("not_billable_reason").unwrap_or_default())
                    .flatten(),
                "invoiced_quantity": can_view_line_billing.then_some(invoiced_quantity),
                "invoice_references": if can_view_line_billing {
                    l.try_get::<serde_json::Value, _>("invoice_references").unwrap_or_else(|_| serde_json::json!([]))
                } else {
                    serde_json::json!([])
                },
                "external_document_id": l.try_get::<Option<Uuid>, _>("external_document_id").unwrap_or_default(),
                "external_document_auto_name": l.try_get::<Option<String>, _>("external_document_auto_name").unwrap_or_default(),
                "external_document_filename": l.try_get::<Option<String>, _>("external_document_filename").unwrap_or_default(),
                "basket_item": l.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("basket_added_at").unwrap_or_default().is_some(),
                "basket_added_at": l.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("basket_added_at").unwrap_or_default().map(|v| v.to_rfc3339()),
            }));
        }
        leist_json
    };

    if preparing {
        let (leistungen, specialty_names) =
            match tokio::try_join!(Box::pin(leistungen_fut), Box::pin(specialty_names_fut),) {
                Ok(values) => values,
                Err(resp) => return resp,
            };
        let leist_json = map_leistungen(leistungen);
        return Json(serde_json::json!({
            "id":order_db_id,"order_number":order_number,"patient_id":patient_id,
            "lead_id":source_lead_id,"source_lead_id":source_lead_id,"contract_id":contract_id,
            "case_id":case_id,"case_code":case_code,"patient_name":patient_name,"patient_pid":patient_pid,
            "phase":phase,"status":status,"intake_state":"draft","needs_description":visible_needs_description,
            "date_from":order_date_from,"date_to":order_date_to,"specialty_names":specialty_names,
            "signed_patient":signed_patient,"signed_agency":signed_agency,
            "client_signature":client_signature,
            "total_estimated":total_estimated,"total_actual":total_actual,"currency":order_currency,
            "leistungen":leist_json,"external_invoices":[],"created_at":created_at,"updated_at":updated_at
        })).into_response();
    }

    let external_invoice_rows_fut = async {
        sqlx::query(
            r#"SELECT ei.id, ei.source_document_id, ei.provider_id, ei.order_leistung_id, ei.external_invoice_number, ei.invoice_date,
                      ei.due_date, ei.amount_net, ei.amount_vat, ei.amount_gross, ei.currency,
                      ei.status, ei.paid_by, ei.service_delivered,
                      receivable.patient_receivable_gross,
                      provider_settlement.company_paid_gross,
                      -- «К выплате партнёру»: approved invoices only (QA T5-39).
                      CASE WHEN ei.status IN ('approved', 'overdue', 'paid')
                           THEN provider_settlement.remaining_provider_liability_gross
                           ELSE 0
                      END AS provider_liability_gross,
                      provider_settlement.settlement_status,
                      receivable.allocated_receivable_gross,
                      receivable.remaining_receivable_gross,
                      receivable.order_service_billed,
                      ei.received_at, ei.paid_at, ei.notes, ei.created_at, ei.updated_at,
                      COALESCE(pr.name, NULLIF(BTRIM(ei.supplier_name), '')) AS provider_name,
                      provider_taxonomy.id AS provider_taxonomy_node_id,
                      provider_taxonomy.code AS provider_taxonomy_node_code,
                      provider_taxonomy.name_de AS provider_taxonomy_node_name_de,
                      provider_taxonomy.name_ru AS provider_taxonomy_node_name_ru
               FROM external_invoices ei
               JOIN external_invoice_receivable_balances receivable
                 ON receivable.external_invoice_id = ei.id
               JOIN external_invoice_provider_settlement_balances provider_settlement
                 ON provider_settlement.external_invoice_id = ei.id
               LEFT JOIN providers pr ON pr.id = ei.provider_id
               LEFT JOIN LATERAL (
                   SELECT ptn.id, ptn.code, ptn.name_de, ptn.name_ru
                   FROM provider_taxonomy_assignments pta
                   JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                   WHERE pta.provider_id = pr.id
                   ORDER BY pta.is_primary DESC, ptn.sort_order, ptn.name_de
                   LIMIT 1
               ) provider_taxonomy ON true
               WHERE ei.order_id = $1
               ORDER BY ei.created_at DESC"#,
        )
        .bind(order_id)
        .fetch_all(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, order_id = %order_id, "load order external invoices");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order external invoices",
            )
        })
    };

    let cancellation_reason = order
        .try_get::<Option<String>, _>("cancellation_reason")
        .unwrap_or_default();
    let needs_cancellation_settlement = status == "cancelled"
        && cancellation_reason.as_deref()
            != Some(
                gmed_mod_invoices::invoices::termination_settlements::CONTRACT_TERMINATED_REASON,
            );

    let sanctions_hold_fut = async {
        Ok::<_, axum::response::Response>(
            deps.order_sanctions_hold(&state, patient_id, source_lead_id)
                .await,
        )
    };

    let cancelled_settlement_fut = async {
        if !needs_cancellation_settlement {
            return Ok::<Option<serde_json::Value>, axum::response::Response>(None);
        }
        let settlement = match state.db.acquire().await {
            Ok(mut conn) => {
                match gmed_mod_invoices::invoices::termination_settlements::compute_order_settlement(
                    &mut conn, order_id,
                )
                .await
                {
                    Ok(value) => value.map(|settlement| settlement.preview_json()),
                    Err(error) => {
                        tracing::error!(error = %error, %order_id, "load cancelled order settlement");
                        None
                    }
                }
            }
            Err(error) => {
                tracing::error!(error = %error, %order_id, "acquire connection for cancelled order settlement");
                None
            }
        };
        Ok(settlement)
    };

    let (
        leistungen,
        specialty_names,
        external_invoice_rows,
        process_gate_readiness,
        planning_readiness,
        raw_execution,
        followup_readiness,
        sanctions_hold,
        lifecycle_history,
        status_history,
        cancelled_settlement,
    ) = match tokio::try_join!(
        Box::pin(leistungen_fut),
        Box::pin(specialty_names_fut),
        Box::pin(external_invoice_rows_fut),
        Box::pin(load_order_process_readiness(&state, order_id, patient_id)),
        Box::pin(load_order_planning_readiness(&state, order_id)),
        Box::pin(load_order_execution_state(&state, order_id)),
        Box::pin(load_order_followup_readiness(&state, order_id)),
        Box::pin(sanctions_hold_fut),
        Box::pin(gmed_server_core::workflow_lifecycle::load_history(
            &state, "order", order_id
        )),
        Box::pin(load_order_status_history(&state, order_id)),
        Box::pin(cancelled_settlement_fut),
    ) {
        Ok(values) => values,
        Err(resp) => return resp,
    };
    let leist_json = map_leistungen(leistungen);
    let execution_readiness =
        build_order_execution_readiness(raw_execution, planning_readiness.requirements);

    let mut external_invoices_json = Vec::new();
    for row in external_invoice_rows {
        external_invoices_json.push(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
            "order_leistung_id": row.try_get::<Option<Uuid>, _>("order_leistung_id").unwrap_or_default(),
            "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
            "provider_taxonomy_node_id": row.try_get::<Option<Uuid>, _>("provider_taxonomy_node_id").unwrap_or_default(),
            "provider_taxonomy_node_code": row.try_get::<Option<String>, _>("provider_taxonomy_node_code").unwrap_or_default(),
            "provider_taxonomy_node_name_de": row.try_get::<Option<String>, _>("provider_taxonomy_node_name_de").unwrap_or_default(),
            "provider_taxonomy_node_name_ru": row.try_get::<Option<String>, _>("provider_taxonomy_node_name_ru").unwrap_or_default(),
            "external_invoice_number": row.try_get::<String, _>("external_invoice_number").unwrap_or_default(),
            "source_document_id": row.try_get::<Option<Uuid>, _>("source_document_id").ok().flatten(),
            "invoice_date": row.try_get::<Option<chrono::NaiveDate>, _>("invoice_date").unwrap_or_default().map(|value| value.to_string()),
            "due_date": row.try_get::<Option<chrono::NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
            "amount_net": row.try_get::<rust_decimal::Decimal, _>("amount_net").unwrap_or(rust_decimal::Decimal::ZERO),
            "amount_vat": row.try_get::<rust_decimal::Decimal, _>("amount_vat").unwrap_or(rust_decimal::Decimal::ZERO),
            "amount_gross": row.try_get::<rust_decimal::Decimal, _>("amount_gross").unwrap_or(rust_decimal::Decimal::ZERO),
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "paid_by": row.try_get::<String, _>("paid_by").unwrap_or_else(|_| "unpaid".to_string()),
            "service_delivered": row.try_get::<bool, _>("service_delivered").unwrap_or(false),
            "patient_receivable_gross": row.try_get::<rust_decimal::Decimal, _>("patient_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO),
            "allocated_receivable_gross": row.try_get::<rust_decimal::Decimal, _>("allocated_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO),
            "remaining_receivable_gross": row.try_get::<rust_decimal::Decimal, _>("remaining_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO),
            "order_service_billed": row.try_get::<bool, _>("order_service_billed").unwrap_or(false),
            "provider_liability_gross": row.try_get::<rust_decimal::Decimal, _>("provider_liability_gross").unwrap_or(rust_decimal::Decimal::ZERO),
            "company_paid_gross": row.try_get::<rust_decimal::Decimal, _>("company_paid_gross").unwrap_or(rust_decimal::Decimal::ZERO),
            "provider_settlement_status": row.try_get::<String, _>("settlement_status").unwrap_or_default(),
            "received_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("received_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "paid_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339(),
        }));
    }

    let lifecycle = match load_order_lifecycle(
        &state,
        order_id,
        &phase,
        &status,
        created_at,
        PreloadedOrderLifecycle {
            process_gates: &process_gate_readiness,
            planning: &planning_readiness,
            execution: &execution_readiness,
            followup: &followup_readiness,
            history: lifecycle_history,
            status_history,
        },
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let process_gates = process_gate_readiness.payload;
    let mut planning_preparation = planning_readiness.payload;
    let mut execution_flow = execution_readiness.payload;
    let mut followup_flow = followup_readiness.payload;
    if !can_view_medical {
        let redact = |value: &mut serde_json::Value, keys: &[&str]| {
            if let Some(map) = value.as_object_mut() {
                for key in keys {
                    if map.contains_key(*key) {
                        map.insert((*key).to_string(), serde_json::Value::Null);
                    }
                }
            }
        };
        redact(
            &mut planning_preparation,
            &[
                "treatment_plan_note",
                "medical_total",
                "medical_confirmed",
                "appointments_last_added_at",
            ],
        );
        redact(
            &mut execution_flow,
            &[
                "deviation_note",
                "execution_summary",
                "medical_completed",
                "medical_completed_at",
                "execution_documents",
            ],
        );
        redact(
            &mut followup_flow,
            &[
                "followup_summary",
                "doctor_followup_visits",
                "doctor_followup_open_visits",
                "doctor_followup_open_visit_date",
                "followup_1w_open_visit_date",
                "followup_1m_open_visit_date",
                "followup_6m_open_visit_date",
                "followup_1w_date",
                "followup_1m_date",
                "followup_6m_date",
                "reminder_anchor_appointment_id",
                "results_portal_shares",
            ],
        );
    }
    if !can_view_line_billing && let Some(map) = followup_flow.as_object_mut() {
        map.insert(
            "billing_closure_reasons".to_string(),
            serde_json::Value::Null,
        );
    }

    let cancellation = if needs_cancellation_settlement {
        Some(serde_json::json!({
            "reason": cancellation_reason,
            "cancelled_at": order.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("cancelled_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "cancelled_by": order.try_get::<Option<Uuid>, _>("cancelled_by").unwrap_or_default(),
            "cancelled_by_name": order.try_get::<Option<String>, _>("cancelled_by_name").unwrap_or_default(),
            "settlement": cancelled_settlement,
        }))
    } else {
        None
    };

    Json(serde_json::json!({
        "id": order_db_id, "order_number": order_number,
        "patient_id": patient_id,
        "lead_id": source_lead_id,
        "source_lead_id": source_lead_id,
        "contract_id": contract_id,
        "case_id": case_id,
        "case_code": case_code,
        "patient_name": patient_name,
        "patient_pid": patient_pid,
        "phase": phase, "status": status,
        "sanctions_hold": sanctions_hold,
        "cancellation_reason": order.try_get::<Option<String>, _>("cancellation_reason").unwrap_or_default(),
        "cancelled_at": order.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("cancelled_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "cancellation": cancellation,
        "termination_settlement": order.try_get::<Option<Uuid>, _>("termination_settlement_id").unwrap_or_default().map(|id| serde_json::json!({
            "id": id,
            "status": order.try_get::<Option<String>, _>("termination_settlement_status").unwrap_or_default(),
        })),
        "needs_description": visible_needs_description,
        "date_from": order_date_from.map(|value| value.to_string()),
        "date_to": order_date_to.map(|value| value.to_string()),
        "specialty_names": specialty_names,
        "signed_patient": signed_patient, "signed_agency": signed_agency,
        "client_signature": client_signature,
        "total_estimated": total_estimated, "total_actual": total_actual,
        "currency": order_currency,
        "prepayment_required": order.try_get::<bool, _>("prepayment_required").unwrap_or(false),
        "prepayment_amount": order.try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount").unwrap_or_default().map(money::money_string),
        "prepayment_due_at": order.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepayment_due_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "leistungen": leist_json,
        "external_invoices": external_invoices_json,
        "process_gates": process_gates,
        "planning_preparation": planning_preparation,
        "execution_flow": execution_flow,
        "followup_flow": followup_flow,
        "lifecycle": lifecycle,
        "created_at": created_at, "updated_at": updated_at,
    }))
    .into_response()
}

pub(super) async fn order_specialty_names(
    state: &AppState,
    order_id: Uuid,
) -> Result<serde_json::Value, sqlx::Error> {
    sqlx::query_scalar::<_, serde_json::Value>(
        r#"SELECT COALESCE(
               (SELECT jsonb_agg(COALESCE(s.name_de, selected.value) ORDER BY selected.ordinality)
                FROM orders o
                JOIN leads l ON l.id = o.source_lead_id
                CROSS JOIN LATERAL jsonb_array_elements_text(
                    CASE WHEN jsonb_typeof(l.requested_specialties) = 'array'
                         THEN l.requested_specialties ELSE '[]'::jsonb END
                ) WITH ORDINALITY AS selected(value, ordinality)
                LEFT JOIN medical_specializations s
                  ON s.code = selected.value AND s.deleted_at IS NULL
                WHERE o.id = $1),
               (SELECT jsonb_agg(item.value->>'name_de' ORDER BY item.ordinality)
                FROM order_intakes intake
                CROSS JOIN LATERAL jsonb_array_elements(
                    CASE WHEN jsonb_typeof(intake.data->'catalog_snapshot'->'specializations') = 'array'
                         THEN intake.data->'catalog_snapshot'->'specializations' ELSE '[]'::jsonb END
                ) WITH ORDINALITY AS item(value, ordinality)
                WHERE intake.order_id = $1 AND COALESCE(item.value->>'name_de', '') <> ''),
               '[]'::jsonb
           )"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
}

pub fn order_line_notes_for_reader(
    auth: &AuthUser,
    notes: Option<String>,
    source_report_id: Option<Uuid>,
    source_report_text: Option<&str>,
) -> Option<String> {
    if auth.can(Capability::PatientsMedicalView) {
        return notes;
    }
    redact_interpreter_report_text(notes, source_report_id, source_report_text)
}

pub(super) fn redact_interpreter_report_text(
    notes: Option<String>,
    source_report_id: Option<Uuid>,
    source_report_text: Option<&str>,
) -> Option<String> {
    let Some(report_id) = source_report_id else {
        return notes;
    };
    let notes = notes?;
    let reference = format!("Bericht: {report_id}");
    if let Some(text) = source_report_text
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        let copied = format!("Report: {text}");
        if notes.contains(&copied) {
            return Some(notes.replace(&copied, &reference));
        }
    }
    let marker = if notes.starts_with("Report: ") {
        Some(0)
    } else {
        notes.find("\nReport: ").map(|index| index + 1)
    };
    Some(match marker {
        Some(index) => format!("{}{reference}", &notes[..index]),
        None => notes,
    })
}
