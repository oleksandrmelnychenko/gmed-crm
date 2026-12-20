use super::*;

pub(super) async fn list_assignments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ])?;

    let (has_access, policies) = tokio::try_join!(
        Box::pin(has_patient_access(&state, &auth, patient_uuid)),
        Box::pin(load_patient_field_policies(&state, &auth)),
    )?;
    if !has_access && auth.role != Role::Ceo {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let can_view_staff_emails = auth.can(Capability::UsersView);
    let can_view_portal_emails = matches!(
        field_access(&policies, "email", auth.role.has_full_access()),
        Some(FieldAccess::Visible)
    );
    let rows = sqlx::query(
        r#"SELECT pa.user_id, pa.assigned_at, pa.revoked_at, pa.source,
                  u.name AS user_name, u.email AS user_email, u.role AS user_role, u.is_active,
                  pa.assigned_by, assigned_by_user.name AS assigned_by_name
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           LEFT JOIN users assigned_by_user ON assigned_by_user.id = pa.assigned_by
           WHERE pa.patient_id = $1
           ORDER BY pa.revoked_at NULLS FIRST, pa.assigned_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list assignments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient assignments",
        )
    })?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let row_user_id = row
            .try_get::<Uuid, _>("user_id")
            .unwrap_or_else(|_| Uuid::nil());
        let portal_row = row
            .try_get::<String, _>("user_role")
            .is_ok_and(|role| role == "patient");
        let email_visible = if portal_row {
            can_view_portal_emails
        } else {
            can_view_staff_emails
        };
        let user_email = if email_visible || row_user_id == auth.user_id {
            row.try_get::<String, _>("user_email").unwrap_or_default()
        } else {
            String::new()
        };
        items.push(serde_json::json!({
            "user_id": row_user_id,
            "user_name": row.try_get::<String, _>("user_name").unwrap_or_default(),
            "user_email": user_email,
            "user_role": row.try_get::<String, _>("user_role").unwrap_or_default(),
            "user_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
            "source": row.try_get::<String, _>("source").unwrap_or_else(|_| "manual".to_string()),
            "assigned_by": row.try_get::<Uuid, _>("assigned_by").unwrap_or_else(|_| Uuid::nil()),
            "assigned_by_name": row.try_get::<Option<String>, _>("assigned_by_name").unwrap_or_default(),
            "assigned_at": row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("assigned_at")
                .map(|value| value.to_rfc3339())
                .unwrap_or_default(),
            "revoked_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at")
                .unwrap_or_default()
                .map(|value| value.to_rfc3339()),
        }));
    }

    Ok(Json(items))
}

pub(super) async fn list_patient_cases(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
        Role::Interpreter,
    ])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let can_view_medical = can_read_clinical_record(&auth);

    let rows = sqlx::query(
        r#"SELECT c.id, c.case_id, c.status, c.hauptanfragegrund, c.created_at,
                  c.updated_at, c.zuweiser, m.name AS manager_name
           FROM cases c
           LEFT JOIN users m ON m.id = c.manager_id
           WHERE c.patient_id = $1
           ORDER BY c.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient cases");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient cases",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "case_id": row.try_get::<String, _>("case_id").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "hauptanfragegrund": if can_view_medical { row.try_get::<Option<String>, _>("hauptanfragegrund").unwrap_or_default() } else { None },
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).ok(),
                "zuweiser": row.try_get::<Option<String>, _>("zuweiser").unwrap_or_default(),
                "manager_name": row.try_get::<Option<String>, _>("manager_name").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

pub(super) async fn list_patient_orders(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
        Role::Concierge,
    ])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let read_scope = crate::routes::orders::OrderReadScope::for_role(auth.role);
    let scoped = read_scope.is_scoped();
    // The concierge reads no order before it is released, like in the order list.
    let hides_drafts = auth.role == Role::Concierge;

    let rows = sqlx::query(
        r#"SELECT id, order_number, phase, status, intake_state,
                  CASE WHEN EXISTS(SELECT 1 FROM leads l WHERE l.id=orders.source_lead_id AND l.repeat_patient_id=$1) THEN source_lead_id END AS repeat_lead_id, needs_description, created_at,
                  COALESCE(order_service_total_gross(id), total_estimated) AS total_estimated,
                  total_actual, currency, date_from, date_to,
                  signed_patient, signed_agency, signed_at
           FROM orders
           WHERE patient_id = $1
             AND NOT (intake_state = 'draft' AND status = 'cancelled')
             AND NOT ($2::boolean AND intake_state = 'draft')
           ORDER BY created_at DESC"#,
    )
    .bind(patient_uuid)
    .bind(hides_drafts)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient orders");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient orders",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            let mut item = serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                "repeat_lead_id": row.try_get::<Option<Uuid>,_>("repeat_lead_id").unwrap_or_default(),
                "intake_state": row.try_get::<String, _>("intake_state").unwrap_or_else(|_| "legacy".into()),
                "phase": row.try_get::<String, _>("phase").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "needs_description": row.try_get::<Option<String>, _>("needs_description").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "total_estimated": row.try_get::<Option<rust_decimal::Decimal>, _>("total_estimated").unwrap_or_default(),
                "total_actual": row.try_get::<Option<rust_decimal::Decimal>, _>("total_actual").unwrap_or_default(),
                "currency": row.try_get::<Option<String>, _>("currency").unwrap_or_default(),
                "date_from": row.try_get::<Option<chrono::NaiveDate>, _>("date_from").unwrap_or_default(),
                "date_to": row.try_get::<Option<chrono::NaiveDate>, _>("date_to").unwrap_or_default(),
                "signed_patient": row.try_get::<bool, _>("signed_patient").unwrap_or(false),
                "signed_agency": row.try_get::<bool, _>("signed_agency").unwrap_or(false),
                "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            });
            if scoped {
                item["read_scope"] = json!(read_scope.wire_name());
                for field in [
                    "repeat_lead_id",
                    "needs_description",
                    "total_estimated",
                    "total_actual",
                    "signed_at",
                ] {
                    item[field] = Value::Null;
                }
                item["signed_patient"] = json!(false);
                item["signed_agency"] = json!(false);
            }
            item
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

pub(super) async fn list_patient_appointments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::AppointmentsView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let scope = crate::access::AppointmentScope::for_role(auth.role);
    let rows = sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.appointment_type, a.care_path_kind, a.status,
                  a.location, a.is_online,
                  a.interpreter_id, a.interpreter_response,
                  a.order_id, o.order_number,
                  p.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors
           FROM appointments a
           LEFT JOIN orders o ON o.id = a.order_id
           LEFT JOIN providers p ON p.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT jsonb_agg(
                          jsonb_build_object(
                              'provider_id', adp.provider_id,
                              'provider_name', adp_provider.name,
                              'doctor_id', adp.doctor_id,
                              'doctor_name', adp_doctor.name
                          )
                          ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                      ) AS additional_doctors,
                      string_agg(
                          adp_doctor.name,
                          ', '
                          ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                      ) AS additional_doctor_names
               FROM appointment_doctor_participants adp
               JOIN providers adp_provider ON adp_provider.id = adp.provider_id
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               WHERE adp.appointment_id = a.id
                 AND adp.doctor_id IS DISTINCT FROM a.doctor_id
           ) extra_doctors ON TRUE
           WHERE a.patient_id = $1
             AND (
                 $2::boolean
                 OR ($3::boolean AND a.interpreter_id = $5)
                 OR ($4::boolean AND a.owner_user_id = $5)
             )
           ORDER BY a.date DESC, a.time_start DESC NULLS LAST, a.created_at DESC"#,
    )
    .bind(patient_uuid)
    .bind(scope.all || scope.via_patient_assignment)
    .bind(scope.as_interpreter)
    .bind(scope.as_owner)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient appointments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient appointments",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            let appointment_type = row
                .try_get::<String, _>("appointment_type")
                .unwrap_or_default();
            let blocked = crate::routes::appointments::is_blocked_slot(&auth, &appointment_type);
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "title": row.try_get::<String, _>("title").unwrap_or_default(),
                "date": row.try_get::<chrono::NaiveDate, _>("date").map(|value| value.to_string()).unwrap_or_default(),
                "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
                "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
                "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
                "apt_type": appointment_type,
                "care_path_kind": row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string()),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "location": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
                "is_online": row.try_get::<bool, _>("is_online").unwrap_or(false),
                "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                "primary_doctor_name": row.try_get::<Option<String>, _>("primary_doctor_name").unwrap_or_default(),
                "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
                "additional_doctors": row.try_get::<serde_json::Value, _>("additional_doctors").unwrap_or_else(|_| serde_json::json!([])),
                "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                "interpreter_id": row.try_get::<Option<Uuid>, _>("interpreter_id").unwrap_or_default(),
                "interpreter_response": row.try_get::<Option<String>, _>("interpreter_response").unwrap_or_default(),
                // Concierge on a medical visit: restricted record with real
                // logistics fields (same contract as the appointment list).
                "is_blocked": blocked,
                "visibility_mode": if blocked { "logistics" } else { "full" },
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

pub(super) async fn list_patient_framework_contracts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::ContractsView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let rows = sqlx::query(
        r#"SELECT fc.id, fc.contract_number, fc.status, fc.signed_at, fc.valid_from, fc.valid_to,
                  fc.created_at, fc.terminated_at, fc.termination_reason,
                  terminator.name AS terminated_by_name
           FROM framework_contracts fc
           LEFT JOIN users terminator ON terminator.id = fc.terminated_by
           WHERE fc.patient_id = $1
           ORDER BY COALESCE(fc.signed_at, fc.created_at) DESC, fc.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient framework contracts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient framework contracts",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "valid_from": row.try_get::<Option<chrono::NaiveDate>, _>("valid_from").unwrap_or_default().map(|value| value.to_string()),
                "valid_to": row.try_get::<Option<chrono::NaiveDate>, _>("valid_to").unwrap_or_default().map(|value| value.to_string()),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "terminated_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("terminated_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "termination_reason": row.try_get::<Option<String>, _>("termination_reason").unwrap_or_default(),
                "terminated_by_name": row.try_get::<Option<String>, _>("terminated_by_name").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

pub(super) async fn list_patient_invoices(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::InvoicesView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let rows = sqlx::query(
        r#"SELECT i.id, i.invoice_number, i.invoice_type, i.status, i.issued_at, i.due_date,
                  i.total_gross, i.credited_amount, i.paid_amount, i.prepayment_applied_amount,
                  i.line_items, o.order_number, q.quote_number
           FROM invoices i
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           WHERE i.patient_id = $1
           ORDER BY i.issued_at DESC, i.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient invoices");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient invoices",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
            let line_items = row
                .try_get::<Value, _>("line_items")
                .unwrap_or_else(|_| Value::Array(Vec::new()));
            let total_gross = row
                .try_get::<rust_decimal::Decimal, _>("total_gross")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let paid_amount = row
                .try_get::<rust_decimal::Decimal, _>("paid_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let credited_amount = row
                .try_get::<rust_decimal::Decimal, _>("credited_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let prepayment_applied_amount = row
                .try_get::<rust_decimal::Decimal, _>("prepayment_applied_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "invoice_type": invoice_type,
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "display_status": crate::routes::invoices::invoice_display_status(
                    &row.try_get::<String, _>("status").unwrap_or_default(),
                    total_gross,
                    credited_amount,
                ),
                "issued_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("issued_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "due_date": row.try_get::<Option<chrono::NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
                "total_gross": total_gross.round_cents().normalize().to_string(),
                "credited_amount": credited_amount.round_cents().normalize().to_string(),
                "adjusted_total_gross": (total_gross - credited_amount).max(rust_decimal::Decimal::ZERO).round_cents().normalize().to_string(),
                "paid_amount": paid_amount.round_cents().normalize().to_string(),
                "prepayment_applied_amount": prepayment_applied_amount.round_cents().normalize().to_string(),
                "balance_due": (total_gross - credited_amount - paid_amount - prepayment_applied_amount).max(rust_decimal::Decimal::ZERO).round_cents().normalize().to_string(),
                "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                "quote_number": row
                    .try_get::<Option<String>, _>("quote_number")
                    .unwrap_or_default()
                    .filter(|_| crate::routes::invoices::invoice_bills_quote(&invoice_type, &line_items)),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

pub(super) async fn get_patient_service_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::InvoicesView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let summary_row_fut = async {
        sqlx::query(
            r#"SELECT COUNT(*) AS service_count,
                      COUNT(*) FILTER (
                          WHERE ol.delivered_at IS NOT NULL
                             OR ol.status IN ('delivered', 'approved', 'invoiced')
                      ) AS delivered_count,
                      COUNT(*) FILTER (
                          WHERE ol.approved_at IS NOT NULL
                             OR ol.status IN ('approved', 'invoiced')
                      ) AS approved_count,
                      -- Pass-through lines are re-billed at 0 %.
                      COALESCE(
                          SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                              CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                          ))),
                          0
                      ) AS total_gross,
                      MIN(COALESCE(ol.approved_at, ol.delivered_at, ol.created_at)) AS first_service_at,
                      MAX(COALESCE(ol.approved_at, ol.delivered_at, ol.created_at)) AS last_service_at
               FROM order_leistungen ol
               JOIN orders o ON o.id = ol.order_id
               WHERE o.patient_id = $1"#,
        )
        .bind(patient_uuid)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient service report summary");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient service report",
            )
        })
    };

    let item_rows_fut = async {
        sqlx::query(
            r#"SELECT ol.id,
                      o.id AS order_id,
                      o.order_number,
                      ol.description,
                      ol.status,
                      ol.quantity,
                      ol.unit_price,
                      ol.currency,
                      -- The billed rate: pass-through lines are re-billed at 0 %.
                      CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END AS vat_rate,
                      ol.discount_percent,
                      order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) AS line_net,
                      (order_line_net(ol.quantity, ol.unit_price, ol.discount_percent)
                          * (CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100))
                          AS line_vat,
                      (order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                          CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                      ))) AS line_gross,
                      ol.provider_id,
                      p.name AS provider_name,
                      ol.doctor_id,
                      d.name AS doctor_name,
                      ol.is_cost_passthrough,
                      ol.notes,
                      ol.source_interpreter_report_id,
                      source_report.report_text AS source_report_text,
                      ol.delivered_at,
                      ol.approved_at,
                      COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) AS effective_at
               FROM order_leistungen ol
               JOIN orders o ON o.id = ol.order_id
               LEFT JOIN interpreter_reports source_report
                 ON source_report.id = ol.source_interpreter_report_id
               LEFT JOIN providers p ON p.id = ol.provider_id
               LEFT JOIN provider_doctors d ON d.id = ol.doctor_id
               WHERE o.patient_id = $1
               ORDER BY effective_at DESC, ol.created_at DESC"#,
        )
        .bind(patient_uuid)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient service report items");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient service report",
            )
        })
    };

    let (summary_row, item_rows) =
        tokio::try_join!(Box::pin(summary_row_fut), Box::pin(item_rows_fut),)?;

    let service_count = summary_row
        .try_get::<i64, _>("service_count")
        .unwrap_or_default();
    let delivered_count = summary_row
        .try_get::<i64, _>("delivered_count")
        .unwrap_or_default();
    let approved_count = summary_row
        .try_get::<i64, _>("approved_count")
        .unwrap_or_default();
    let total_gross = summary_row
        .try_get::<rust_decimal::Decimal, _>("total_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let first_service_at = summary_row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("first_service_at")
        .unwrap_or_default();
    let last_service_at = summary_row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_service_at")
        .unwrap_or_default();

    let items = item_rows
        .into_iter()
        .map(|row| {
            let quantity = row
                .try_get::<rust_decimal::Decimal, _>("quantity")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let unit_price = row
                .try_get::<rust_decimal::Decimal, _>("unit_price")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let vat_rate = row
                .try_get::<rust_decimal::Decimal, _>("vat_rate")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let line_net = row
                .try_get::<rust_decimal::Decimal, _>("line_net")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let line_vat = row
                .try_get::<rust_decimal::Decimal, _>("line_vat")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let line_gross = row
                .try_get::<rust_decimal::Decimal, _>("line_gross")
                .unwrap_or(rust_decimal::Decimal::ZERO);

            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_else(|_| Uuid::nil()),
                "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                "description": row.try_get::<String, _>("description").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "quantity": quantity.normalize().to_string(),
                "unit_price": money_json(unit_price),
                "vat_rate": vat_rate.normalize().to_string(),
                "line_net": money_json(line_net),
                "line_vat": money_json(line_vat),
                "line_gross": money_json(line_gross),
                "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default(),
                "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
                "is_cost_passthrough": row.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
                "notes": crate::routes::orders::order_line_notes_for_reader(
                    &auth,
                    row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    row.try_get::<Option<Uuid>, _>("source_interpreter_report_id").unwrap_or_default(),
                    row.try_get::<Option<String>, _>("source_report_text").unwrap_or_default().as_deref(),
                ),
                "delivered_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("delivered_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "approved_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "effective_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("effective_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    state.audit_sender.try_send(audit::domain_event(
        "view_patient_service_report",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "service_count": service_count,
            "approved_count": approved_count,
            "total_gross": money_json(total_gross),
        }),
    ));

    Ok(Json(json!({
        "patient_id": patient_uuid,
        "summary": {
            "service_count": service_count,
            "delivered_count": delivered_count,
            "approved_count": approved_count,
            "total_gross": money_json(total_gross),
            "first_service_at": first_service_at.map(|value| value.to_rfc3339()),
            "last_service_at": last_service_at.map(|value| value.to_rfc3339()),
        },
        "items": items,
    })))
}

pub(super) async fn assign_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<AssignRequest>,
) -> impl IntoResponse {
    if !can_manage_assignment(auth.role) {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let exists = sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1) AS "e!""#,
        patient_uuid
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }

    if !has_patient_edit_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let target_user = sqlx::query("SELECT id, name, role, is_active FROM users WHERE id = $1")
        .bind(body.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %body.user_id, "Failed to load target user");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate assignment target",
            )
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "User not found"))?;

    let target_role = target_user.try_get::<String, _>("role").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate assignment target",
        )
    })?;
    let target_active = target_user.try_get::<bool, _>("is_active").unwrap_or(false);

    if !target_active {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Cannot assign inactive user",
        ));
    }

    if !assignment_allowed(auth.role, &target_role) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "This role cannot assign the selected user role",
        ));
    }

    if matches!(target_role.as_str(), "interpreter" | "teamlead_interpreter") {
        match crate::services::assignment_eligibility::interpreter_block_reason(
            &state.db,
            body.user_id,
        )
        .await
        {
            Ok(None) => {}
            Ok(Some(reason)) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, reason)),
            Err(e) => {
                tracing::error!(error = %e, user_id = %body.user_id, "Failed to check interpreter status");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate assignment target",
                ));
            }
        }
    }

    let assignment_already_active_fut = async {
        sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM patient_assignments
                   WHERE patient_id = $1
                     AND user_id = $2
                     AND revoked_at IS NULL
               )"#,
        )
        .bind(patient_uuid)
        .bind(body.user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_uuid, user_id = %body.user_id, "Failed to inspect existing patient assignment");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate assignment target",
            )
        })
    };

    let (assignment_already_active, patient_context) = tokio::try_join!(
        Box::pin(assignment_already_active_fut),
        Box::pin(load_patient_assignment_notification_context(
            &state,
            patient_uuid,
        )),
    )?;

    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by, source)
         VALUES ($1, $2, $3, 'manual')
         ON CONFLICT (patient_id, user_id) DO UPDATE
         SET revoked_at = NULL, assigned_by = $3, assigned_at = now(), source = 'manual',
             manually_revoked_at = NULL, revoked_by = NULL",
    )
    .bind(patient_uuid)
    .bind(body.user_id)
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to assign patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to assign patient",
        )
    })?;

    if !assignment_already_active {
        insert_patient_assignment_notification(
            &state,
            body.user_id,
            "patient_assignment",
            format!("New patient assignment: {}", patient_context.patient_name),
            format!(
                "You were assigned to patient {} ({}).",
                patient_context.patient_name, patient_context.patient_code
            ),
            json!({
                "patient_name": patient_context.patient_name,
                "patient_code": patient_context.patient_code,
            }),
            patient_uuid,
        )
        .await?;
    }

    state.audit_sender.try_send(audit::domain_event(
        "assign_patient",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        serde_json::json!({
            "assigned_to": body.user_id,
            "assigned_role": target_role,
        }),
    ));

    tracing::info!(by = %auth.user_id, patient = %patient_uuid, to = %body.user_id, "Patient assigned");

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.assigned",
        patient_uuid,
        serde_json::json!({ "assigned_user_id": body.user_id }),
    )
    .await;

    Ok(Json(serde_json::json!({"ok": true})))
}

pub(super) struct PatientAssignmentNotificationContext {
    pub(super) patient_code: String,
    pub(super) patient_name: String,
}

pub(super) async fn load_patient_assignment_notification_context(
    state: &AppState,
    patient_id: Uuid,
) -> Result<PatientAssignmentNotificationContext, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT patient_id, first_name, last_name
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "Failed to load patient assignment notification context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient assignment notification",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient not found"))?;

    let patient_code = row.try_get::<String, _>("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient assignment notification",
        )
    })?;
    let first_name = row.try_get::<String, _>("first_name").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient assignment notification",
        )
    })?;
    let last_name = row.try_get::<String, _>("last_name").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient assignment notification",
        )
    })?;
    let patient_name = format!("{first_name} {last_name}").trim().to_string();

    Ok(PatientAssignmentNotificationContext {
        patient_code,
        patient_name,
    })
}

pub(super) async fn insert_patient_assignment_notification(
    state: &AppState,
    user_id: Uuid,
    kind: &str,
    title: String,
    body: String,
    params: Value,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let notification_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           VALUES ($1, $2, $3, $4, 'patient', $5, $6)
           RETURNING id"#,
    )
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(patient_id)
    .bind(params)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, patient_id = %patient_id, "Failed to insert patient assignment notification");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to notify assigned user",
        )
    })?;

    crate::realtime::publish_notification_event(
        state,
        user_id,
        "notification.created",
        Some(notification_id),
        serde_json::json!({ "entity_type": "patient", "entity_id": patient_id }),
    )
    .await;

    Ok(())
}

#[derive(Deserialize)]
pub(super) struct RevokeRequest {
    pub(super) user_id: Uuid,
}

pub(super) async fn revoke_assignment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<RevokeRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsAssign) {
        return e;
    }
    match has_patient_secondary_capability_access(&state, &auth, patient_id, AccessCapability::Edit)
        .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let target_fut = async {
        sqlx::query(
            r#"SELECT u.role, pa.source
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $1 AND pa.user_id = $2 AND pa.revoked_at IS NULL"#,
        )
        .bind(patient_id)
        .bind(body.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, target_user = %body.user_id, "Failed to load target assignment for revoke");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to revoke assignment",
            )
        })
    };
    let (patient_context, target) = match tokio::try_join!(
        Box::pin(load_patient_assignment_notification_context(
            &state, patient_id
        )),
        Box::pin(target_fut),
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    let Some(target) = target else {
        return err(
            StatusCode::NOT_FOUND,
            "Assignment not found or already revoked",
        );
    };
    let target_role = target.try_get::<String, _>("role").unwrap_or_default();
    let target_source = target.try_get::<String, _>("source").unwrap_or_default();
    if target_role == "patient" && target_source == "lead_guardian" {
        return revoke_guardian_child_access(&state, &auth, patient_id, body.user_id).await;
    }
    if target_role == "patient" || target_source == "lead_guardian" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Portal accounts cannot be revoked through staff assignments",
        );
    }
    if !assignment_allowed(auth.role, &target_role) {
        return err(
            StatusCode::FORBIDDEN,
            "This role cannot revoke the selected user role",
        );
    }
    match sqlx::query(
        r#"UPDATE patient_assignments
           SET revoked_at = now(), manually_revoked_at = now(), revoked_by = $3
           WHERE patient_id = $1 AND user_id = $2 AND revoked_at IS NULL"#,
    )
    .bind(patient_id)
    .bind(body.user_id)
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(r) if r.rows_affected() > 0 => {
            if let Err(response) = insert_patient_assignment_notification(
                &state,
                body.user_id,
                "patient_assignment_revoked",
                format!(
                    "Patient assignment revoked: {}",
                    patient_context.patient_name
                ),
                format!(
                    "Your access to patient {} ({}) was revoked.",
                    patient_context.patient_name, patient_context.patient_code
                ),
                json!({
                    "patient_name": patient_context.patient_name,
                    "patient_code": patient_context.patient_code,
                }),
                patient_id,
            )
            .await
            {
                return response;
            }
            let source: Option<String> = sqlx::query_scalar(
                "SELECT source FROM patient_assignments WHERE patient_id = $1 AND user_id = $2",
            )
            .bind(patient_id)
            .bind(body.user_id)
            .fetch_optional(&state.db)
            .await
            .unwrap_or_default();
            state.audit_sender.try_send(audit::domain_event(
                "revoke_assignment",
                Some(auth.user_id),
                "patient",
                Some(patient_id),
                serde_json::json!({
                    "revoked_user_id": body.user_id,
                    "source": source,
                    "reason": "manual",
                    "blocks_booking_regrant": true,
                }),
            ));
            tracing::info!(by = %auth.user_id, patient = %patient_id, revoked = %body.user_id, "Assignment revoked");
            crate::realtime::publish_patient_event_with_targets(
                &state,
                Some(auth.user_id),
                "patient.assignment_revoked",
                patient_id,
                vec![body.user_id],
                serde_json::json!({ "revoked_user_id": body.user_id }),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => err(
            StatusCode::NOT_FOUND,
            "Assignment not found or already revoked",
        ),
        Err(e) => {
            tracing::error!(error = %e, "Failed to revoke assignment");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to revoke assignment",
            )
        }
    }
}

pub(super) async fn list_all_doctors(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> impl IntoResponse {
    auth.require_capability(Capability::PatientsMedicalView)?;

    let rows = sqlx::query(
        r#"SELECT d.id, d.name, d.title, d.fachbereich,
                  (array_agg(l.provider_id ORDER BY p.name, l.provider_id))[1] AS provider_id,
                  string_agg(DISTINCT p.name, ', ' ORDER BY p.name) AS provider_name,
                  jsonb_agg(
                      jsonb_build_object('id', l.provider_id, 'name', p.name)
                      ORDER BY p.name, l.provider_id
                  ) AS provider_links
           FROM provider_doctor_links l
           JOIN provider_doctors d ON d.id = l.doctor_id
           JOIN providers p ON p.id = l.provider_id
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
           GROUP BY d.id, d.name, d.title, d.fachbereich
           ORDER BY d.name"#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load all doctors");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load doctors")
    })?;

    let doctors = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "name": row.get::<String, _>("name"),
                "title": row.get::<Option<String>, _>("title"),
                "fachbereich": row.get::<Option<String>, _>("fachbereich"),
                "provider_id": row.get::<Uuid, _>("provider_id"),
                "provider_name": row.get::<Option<String>, _>("provider_name"),
                "provider_links": row.get::<serde_json::Value, _>("provider_links"),
            })
        })
        .collect::<Vec<_>>();

    Ok::<_, axum::response::Response>(Json(json!(doctors)))
}
