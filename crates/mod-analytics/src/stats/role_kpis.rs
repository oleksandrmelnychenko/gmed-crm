use super::*;

pub(super) fn my_kpis_section(auth: &AuthUser) -> Option<&'static str> {
    let (section, capability) = match auth.role {
        Role::Ceo => ("ceo", Capability::ReportsView),
        Role::CeoAssistant => ("ceo_assistant", Capability::TasksUse),
        Role::PatientManager => ("patient_manager", Capability::PatientsView),
        Role::TeamleadInterpreter => ("teamlead_interpreter", Capability::InterpretersManage),
        Role::Interpreter => ("interpreter", Capability::InterpretersHoursSubmit),
        Role::Concierge => ("concierge", Capability::ServicesView),
        Role::Billing => ("billing", Capability::ReportsFinance),
        Role::Sales => ("sales", Capability::ReportsMarket),
        Role::ItAdmin => ("it_admin", Capability::AdminHealth),
        _ => return None,
    };
    auth.can(capability).then_some(section)
}

pub(super) async fn my_kpis<D: StatsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> axum::response::Response {
    let user_id = auth.user_id.to_string();
    let Some(section) = my_kpis_section(&auth) else {
        return err(StatusCode::FORBIDDEN, "Forbidden");
    };
    let kpi_result = match section {
        "ceo" => load_ceo_summary(&deps, &state).await.map(Some),
        "ceo_assistant" => load_ceo_assistant_kpis(&state, auth.user_id)
            .await
            .map(Some),
        "patient_manager" => load_patient_manager_kpis(&state).await.map(|rows| {
            rows.into_iter()
                .find(|item| item["user_id"].as_str() == Some(user_id.as_str()))
        }),
        "teamlead_interpreter" => load_interpreter_team_kpis(&state).await.map(Some),
        "interpreter" => load_interpreter_kpis(&state).await.map(|rows| {
            rows.into_iter()
                .find(|item| item["user_id"].as_str() == Some(user_id.as_str()))
        }),
        "concierge" => load_concierge_kpis(&state).await.map(|rows| {
            rows.into_iter()
                .find(|item| item["user_id"].as_str() == Some(user_id.as_str()))
        }),
        "billing" => load_billing_kpis(&deps, &state).await.map(Some),
        "sales" => load_sales_kpis(&deps, &state).await.map(Some),
        "it_admin" => load_it_admin_kpis(&state, users::can_see_portal_accounts(&auth))
            .await
            .map(Some),
        _ => return err(StatusCode::FORBIDDEN, "Forbidden"),
    };

    match kpi_result {
        Ok(kpi) => Json(json!({ "section": section, "kpi": kpi })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, section, user_id = %auth.user_id, "load my kpis");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load operational KPI scorecard",
            )
        }
    }
}

pub(super) async fn load_ceo_assistant_kpis(
    state: &AppState,
    user_id: uuid::Uuid,
) -> Result<Value, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT
                (SELECT COUNT(*)::bigint
                 FROM tasks
                 WHERE assigned_to = $1
                   AND status NOT IN ('completed', 'cancelled')) AS open_tasks,
                (SELECT COUNT(*)::bigint
                 FROM tasks
                 WHERE assigned_to = $1
                   AND status NOT IN ('completed', 'cancelled')
                   AND due_date < now()) AS overdue_tasks,
                (SELECT COUNT(*)::bigint
                 FROM appointments
                 WHERE date BETWEEN CURRENT_DATE AND CURRENT_DATE + 7
                   AND status IN ('planned', 'confirmed')) AS appointments_next_7d,
                (SELECT COUNT(*)::bigint
                 FROM orders
                 WHERE status = 'active'
                   AND intake_state <> 'draft') AS active_orders,
                (SELECT COUNT(*)::bigint
                 FROM leads
                 WHERE qualification_status = 'qualified') AS qualified_leads,
                (SELECT COUNT(*)::bigint
                 FROM workflow_checklist_items
                 WHERE owner_user_id = $1
                   AND is_completed = false) AS open_checklist_items"#,
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await?;

    Ok(json!({
        "open_tasks": row.try_get::<i64, _>("open_tasks").unwrap_or(0),
        "overdue_tasks": row.try_get::<i64, _>("overdue_tasks").unwrap_or(0),
        "appointments_next_7d": row.try_get::<i64, _>("appointments_next_7d").unwrap_or(0),
        "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or(0),
        "qualified_leads": row.try_get::<i64, _>("qualified_leads").unwrap_or(0),
        "open_checklist_items": row.try_get::<i64, _>("open_checklist_items").unwrap_or(0),
    }))
}

pub(super) async fn load_it_admin_kpis(
    state: &AppState,
    include_portal_sessions: bool,
) -> Result<Value, sqlx::Error> {
    let (active_sessions, row) = tokio::try_join!(
        admin_settings::count_active_sessions(&state.db, include_portal_sessions),
        sqlx::query(
            r#"SELECT
                (SELECT COUNT(*)::bigint FROM users WHERE is_active = true) AS active_users,
                (SELECT COUNT(*)::bigint FROM users
                 WHERE locked_until IS NOT NULL AND locked_until > now()) AS locked_accounts,
                (SELECT COUNT(*)::bigint FROM pending_logins WHERE status = 'pending' AND expires_at > now()) AS pending_logins,
                (SELECT COUNT(*)::bigint FROM audit_log
                 WHERE created_at >= now() - interval '24 hours') AS audit_events_24h,
                (SELECT COUNT(*)::bigint FROM audit_log
                 WHERE created_at >= now() - interval '24 hours'
                   AND action IN ('login_failure', 'login_blocked')) AS auth_alerts_24h,
                (SELECT COUNT(*)::bigint FROM audit_log
                 WHERE created_at >= now() - interval '24 hours'
                   AND action = 'login_failure') AS failed_logins_24h,
                (SELECT COUNT(*)::bigint FROM audit_log
                 WHERE created_at >= now() - interval '24 hours'
                   AND action = 'login_blocked') AS blocked_logins_24h,
                (SELECT COUNT(*)::bigint FROM pg_stat_activity
                 WHERE datname = current_database()) AS db_active_connections,
                (SELECT MAX(created_at) FROM audit_log) AS last_audit_event_at"#,
        )
        .fetch_one(&state.db),
    )?;

    Ok(json!({
        "active_users": row.try_get::<i64, _>("active_users").unwrap_or(0),
        "locked_accounts": row.try_get::<i64, _>("locked_accounts").unwrap_or(0),
        "pending_logins": row.try_get::<i64, _>("pending_logins").unwrap_or(0),
        "active_sessions": active_sessions,
        "audit_events_24h": row.try_get::<i64, _>("audit_events_24h").unwrap_or(0),
        "auth_alerts_24h": row.try_get::<i64, _>("auth_alerts_24h").unwrap_or(0),
        "failed_logins_24h": row.try_get::<i64, _>("failed_logins_24h").unwrap_or(0),
        "blocked_logins_24h": row.try_get::<i64, _>("blocked_logins_24h").unwrap_or(0),
        "db_active_connections": row.try_get::<i64, _>("db_active_connections").unwrap_or(0),
        "health_status": "ok",
        "last_audit_event_at": row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_audit_event_at")
            .unwrap_or_default()
            .map(|value| value.to_rfc3339()),
    }))
}

pub(super) async fn load_patient_manager_kpis(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                u.id,
                u.name,
                (
                    SELECT COUNT(DISTINCT pa.patient_id)::bigint
                    FROM patient_assignments pa
                    JOIN patients p ON p.id = pa.patient_id
                    WHERE pa.user_id = u.id
                      AND pa.revoked_at IS NULL
                      AND p.is_active = true
                ) AS active_patients,
                (
                    SELECT COUNT(DISTINCT o.id)::bigint
                    FROM orders o
                    JOIN patient_assignments pa ON pa.patient_id = o.patient_id
                    WHERE pa.user_id = u.id
                      AND pa.revoked_at IS NULL
                      AND o.status = 'active'
                      AND o.intake_state <> 'draft'
                ) AS active_orders,
                (
                    SELECT COUNT(*)::bigint
                    FROM tasks t
                    WHERE t.assigned_to = u.id
                      AND t.status NOT IN ('completed', 'cancelled')
                ) AS open_tasks,
                (
                    SELECT COUNT(*)::bigint
                    FROM tasks t
                    WHERE t.assigned_to = u.id
                      AND t.status NOT IN ('completed', 'cancelled')
                      AND t.due_date < now()
                ) AS overdue_tasks,
                (
                    SELECT COUNT(*)::bigint
                    FROM workflow_checklist_items w
                    WHERE w.owner_user_id = u.id
                ) AS checklist_total,
                (
                    SELECT COUNT(*)::bigint
                    FROM workflow_checklist_items w
                    WHERE w.owner_user_id = u.id
                      AND w.is_completed = true
                ) AS checklist_completed,
                (
                    SELECT ROUND(AVG(f.patient_manager_score)::numeric, 2)
                    FROM patient_feedback_forms f
                    WHERE f.patient_manager_id = u.id
                      AND f.patient_manager_score IS NOT NULL
                ) AS avg_feedback_score
           FROM users u
           WHERE u.role = 'patient_manager'
             AND u.is_active = true
           ORDER BY active_patients DESC, open_tasks DESC, u.name"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let checklist_total = row.try_get::<i64, _>("checklist_total").unwrap_or(0);
            let checklist_completed = row.try_get::<i64, _>("checklist_completed").unwrap_or(0);
            let checklist_completion_rate_pct = if checklist_total == 0 {
                0.0
            } else {
                ((checklist_completed as f64 / checklist_total as f64) * 100.0 * 10.0).round()
                    / 10.0
            };

            json!({
                "user_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "active_patients": row.try_get::<i64, _>("active_patients").unwrap_or(0),
                "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or(0),
                "open_tasks": row.try_get::<i64, _>("open_tasks").unwrap_or(0),
                "overdue_tasks": row.try_get::<i64, _>("overdue_tasks").unwrap_or(0),
                "checklist_total": checklist_total,
                "checklist_completed": checklist_completed,
                "checklist_completion_rate_pct": checklist_completion_rate_pct,
                "avg_feedback_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_feedback_score").unwrap_or_default()
                ),
            })
        })
        .collect())
}

pub(super) fn hours_approval_rate_pct(approved: Decimal, pending: Decimal) -> Option<f64> {
    let submitted = approved + pending;
    (submitted > Decimal::ZERO).then(|| {
        ((approved / submitted) * Decimal::from(100))
            .round_commercial(1)
            .to_f64()
            .unwrap_or(0.0)
    })
}

pub(super) async fn load_interpreter_team_kpis(state: &AppState) -> Result<Value, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT
                (SELECT COUNT(*)::bigint FROM users
                 WHERE role IN ('teamlead_interpreter', 'interpreter')
                   AND is_active = true) AS team_size,
                (SELECT COALESCE(SUM(hours), 0)
                 FROM interpreter_reports
                 WHERE approval_status = 'approved'
                   AND created_at >= now() - interval '30 days') AS approved_hours_30d,
                (SELECT COALESCE(SUM(hours), 0)
                 FROM interpreter_reports
                 WHERE approval_status = 'pending'
                   AND created_at >= now() - interval '30 days') AS pending_hours_30d,
                (SELECT COUNT(*)::bigint
                 FROM interpreter_reports
                 WHERE approval_status = 'pending') AS pending_reports,
                (SELECT COALESCE(SUM(
                    EXTRACT(EPOCH FROM ((COALESCE(end_date, date)::timestamp + time_end) - (date::timestamp + time_start))) / 3600.0
                 )::numeric, 0)
                 FROM appointments
                 WHERE interpreter_id IS NOT NULL
                   AND interpreter_response IS DISTINCT FROM 'declined'
                   AND status = 'completed'
                   AND date >= CURRENT_DATE - 30
                   AND time_start IS NOT NULL
                   AND time_end IS NOT NULL) AS booked_hours_30d,
                (SELECT COALESCE(SUM(
                    EXTRACT(EPOCH FROM ((COALESCE(end_date, date)::timestamp + time_end) - (date::timestamp + time_start))) / 3600.0
                 )::numeric, 0)
                 FROM appointments
                 WHERE interpreter_id IS NOT NULL
                   AND interpreter_response IS DISTINCT FROM 'declined'
                   AND status IN ('planned', 'confirmed', 'in_progress')
                   AND date BETWEEN CURRENT_DATE AND CURRENT_DATE + 30
                   AND time_start IS NOT NULL
                   AND time_end IS NOT NULL) AS upcoming_hours_30d,
                (SELECT COUNT(*)::bigint
                 FROM appointments
                 WHERE interpreter_id IS NOT NULL
                   AND interpreter_response IS DISTINCT FROM 'declined'
                   AND status = 'completed'
                   AND date >= CURRENT_DATE - 30) AS completed_appointments_30d,
                (SELECT ROUND(AVG(interpreter_score)::numeric, 2)
                 FROM patient_feedback_forms
                 WHERE interpreter_id IS NOT NULL
                   AND interpreter_score IS NOT NULL) AS avg_feedback_score"#,
    )
    .fetch_one(&state.db)
    .await?;

    let booked = row
        .try_get::<Decimal, _>("booked_hours_30d")
        .unwrap_or(Decimal::ZERO);
    let approved = row
        .try_get::<Decimal, _>("approved_hours_30d")
        .unwrap_or(Decimal::ZERO);
    let utilization_rate_pct = if booked > Decimal::ZERO {
        ((approved / booked) * Decimal::from(100))
            .round_commercial(1)
            .to_f64()
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let pending = row
        .try_get::<Decimal, _>("pending_hours_30d")
        .unwrap_or(Decimal::ZERO);

    Ok(json!({
        "team_size": row.try_get::<i64, _>("team_size").unwrap_or(0),
        "approved_hours_30d": decimal_to_string(approved),
        "pending_hours_30d": decimal_to_string(pending),
        "pending_reports": row.try_get::<i64, _>("pending_reports").unwrap_or(0),
        "hours_approval_rate_pct": hours_approval_rate_pct(approved, pending),
        "booked_hours_30d": decimal_to_string(booked),
        "upcoming_hours_30d": decimal_to_string(
            row.try_get::<Decimal, _>("upcoming_hours_30d").unwrap_or(Decimal::ZERO)
        ),
        "completed_appointments_30d": row
            .try_get::<i64, _>("completed_appointments_30d")
            .unwrap_or(0),
        "utilization_rate_pct": utilization_rate_pct,
        "avg_feedback_score": optional_decimal_to_f64(
            row.try_get::<Option<Decimal>, _>("avg_feedback_score").unwrap_or_default()
        ),
    }))
}

pub(super) async fn load_interpreter_kpis(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                u.id,
                u.name,
                (
                    SELECT COALESCE(SUM(ir.hours), 0)
                    FROM interpreter_reports ir
                    WHERE ir.interpreter_id = u.id
                      AND ir.approval_status = 'approved'
                      AND ir.created_at >= now() - interval '30 days'
                ) AS approved_hours_30d,
                (
                    SELECT COALESCE(SUM(ir.hours), 0)
                    FROM interpreter_reports ir
                    WHERE ir.interpreter_id = u.id
                      AND ir.approval_status = 'pending'
                      AND ir.created_at >= now() - interval '30 days'
                ) AS pending_hours_30d,
                (
                    SELECT COUNT(*)::bigint
                    FROM interpreter_reports ir
                    WHERE ir.interpreter_id = u.id
                      AND ir.approval_status = 'pending'
                ) AS pending_reports,
                (
                    SELECT COALESCE((
                        SUM(EXTRACT(EPOCH FROM ((COALESCE(a.end_date, a.date)::timestamp + a.time_end) - (a.date::timestamp + a.time_start))) / 3600.0)
                    )::numeric, 0)
                    FROM appointments a
                    WHERE a.interpreter_id = u.id
                      AND a.interpreter_response IS DISTINCT FROM 'declined'
                      AND a.status = 'completed'
                      AND a.date >= CURRENT_DATE - 30
                      AND a.time_start IS NOT NULL
                      AND a.time_end IS NOT NULL
                ) AS booked_hours_30d,
                (
                    SELECT COALESCE((
                        SUM(EXTRACT(EPOCH FROM ((COALESCE(a.end_date, a.date)::timestamp + a.time_end) - (a.date::timestamp + a.time_start))) / 3600.0)
                    )::numeric, 0)
                    FROM appointments a
                    WHERE a.interpreter_id = u.id
                      AND a.interpreter_response IS DISTINCT FROM 'declined'
                      AND a.status IN ('planned', 'confirmed', 'in_progress')
                      AND a.date >= CURRENT_DATE
                      AND a.date <= CURRENT_DATE + 30
                      AND a.time_start IS NOT NULL
                      AND a.time_end IS NOT NULL
                ) AS upcoming_hours_30d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.interpreter_id = u.id
                      AND a.interpreter_response IS DISTINCT FROM 'declined'
                      AND a.status = 'completed'
                      AND a.date >= CURRENT_DATE - 30
                ) AS completed_appointments_30d,
                (
                    SELECT ROUND(AVG(f.interpreter_score)::numeric, 2)
                    FROM patient_feedback_forms f
                    WHERE f.interpreter_id = u.id
                      AND f.interpreter_score IS NOT NULL
                ) AS avg_feedback_score
           FROM users u
           WHERE u.role IN ('teamlead_interpreter', 'interpreter')
             AND u.is_active = true
           ORDER BY booked_hours_30d DESC, completed_appointments_30d DESC, u.name"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let booked = row
                .try_get::<Decimal, _>("booked_hours_30d")
                .unwrap_or(Decimal::ZERO);
            let approved = row
                .try_get::<Decimal, _>("approved_hours_30d")
                .unwrap_or(Decimal::ZERO);
            let utilization_rate_pct = if booked > Decimal::ZERO {
                ((approved / booked) * Decimal::from(100))
                    .round_commercial(1)
                    .to_f64()
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            let pending = row
                .try_get::<Decimal, _>("pending_hours_30d")
                .unwrap_or(Decimal::ZERO);

            json!({
                "user_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "approved_hours_30d": decimal_to_string(approved),
                "pending_hours_30d": decimal_to_string(pending),
                "pending_reports": row.try_get::<i64, _>("pending_reports").unwrap_or(0),
                "hours_approval_rate_pct": hours_approval_rate_pct(approved, pending),
                "booked_hours_30d": decimal_to_string(booked),
                "upcoming_hours_30d": decimal_to_string(
                    row.try_get::<Decimal, _>("upcoming_hours_30d").unwrap_or(Decimal::ZERO)
                ),
                "completed_appointments_30d": row.try_get::<i64, _>("completed_appointments_30d").unwrap_or(0),
                "utilization_rate_pct": utilization_rate_pct,
                "avg_feedback_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_feedback_score").unwrap_or_default()
                ),
            })
        })
        .collect())
}

pub(super) async fn load_concierge_kpis(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                u.id,
                u.name,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.assigned_concierge_id = u.id
                      AND cs.status NOT IN ('completed', 'cancelled')
                ) AS active_services,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.assigned_concierge_id = u.id
                      AND cs.status = 'completed'
                      AND cs.completed_at >= now() - interval '30 days'
                ) AS completed_services_30d,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.assigned_concierge_id = u.id
                      AND cs.billing_status = 'ready'
                ) AS ready_for_billing,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.assigned_concierge_id = u.id
                      AND cs.request_source = 'patient_portal'
                      AND cs.created_at >= now() - interval '30 days'
                ) AS portal_requests_30d,
                (
                    SELECT ROUND(AVG(f.concierge_score)::numeric, 2)
                    FROM patient_feedback_forms f
                    WHERE f.concierge_id = u.id
                      AND f.concierge_score IS NOT NULL
                ) AS avg_feedback_score,
                (
                    SELECT COALESCE(
                        jsonb_agg(
                            jsonb_build_object(
                                'taxonomy_node_id', mix.taxonomy_node_id,
                                'taxonomy_node_code', mix.taxonomy_node_code,
                                'taxonomy_node_name_de', mix.taxonomy_node_name_de,
                                'taxonomy_node_name_ru', mix.taxonomy_node_name_ru,
                                'service_count', mix.service_count
                            )
                            ORDER BY mix.service_count DESC, mix.taxonomy_node_name_de
                        ),
                        '[]'::jsonb
                    )
                    FROM (
                        SELECT
                            n.id AS taxonomy_node_id,
                            n.code AS taxonomy_node_code,
                            n.name_de AS taxonomy_node_name_de,
                            n.name_ru AS taxonomy_node_name_ru,
                            COUNT(*)::bigint AS service_count
                        FROM concierge_services cs
                        JOIN provider_taxonomy_nodes n ON n.id = cs.taxonomy_node_id
                        WHERE cs.assigned_concierge_id = u.id
                        GROUP BY n.id, n.code, n.name_de, n.name_ru
                    ) mix
                ) AS taxonomy_mix
           FROM users u
           WHERE u.role = 'concierge'
             AND u.is_active = true
           ORDER BY active_services DESC, completed_services_30d DESC, u.name"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "user_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "active_services": row.try_get::<i64, _>("active_services").unwrap_or(0),
                "completed_services_30d": row.try_get::<i64, _>("completed_services_30d").unwrap_or(0),
                "ready_for_billing": row.try_get::<i64, _>("ready_for_billing").unwrap_or(0),
                "portal_requests_30d": row.try_get::<i64, _>("portal_requests_30d").unwrap_or(0),
                "avg_feedback_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_feedback_score").unwrap_or_default()
                ),
                "taxonomy_mix": row.try_get::<Value, _>("taxonomy_mix").unwrap_or_else(|_| json!([])),
            })
        })
        .collect())
}

pub(super) async fn load_billing_kpis<D: StatsDeps>(
    deps: &D,
    state: &AppState,
) -> Result<Value, sqlx::Error> {
    let (row, outstanding_receivables_total, open_advance_requests_total) = tokio::try_join!(
        sqlx::query(
            r#"WITH invoice_scope AS (
                SELECT
                    i.id,
                    i.order_id,
                    i.patient_id,
                    i.invoice_type,
                    i.status,
                    i.issued_at,
                    i.created_at,
                    i.total_gross,
                    i.paid_amount,
                    i.credited_amount,
                    i.prepayment_applied_amount,
                    i.paid_at,
                    GREATEST(i.total_gross - i.credited_amount, 0) AS net_billed_gross
                FROM invoices i
                WHERE i.status NOT IN ('draft', 'cancelled')
                  AND i.invoice_type <> 'advance'
                  AND UPPER(i.currency) = 'EUR'
                  AND i.total_gross - i.credited_amount > 0
           ),
           service_anchor AS (
                SELECT
                    i.id AS invoice_id,
                    MIN(COALESCE(ol.approved_at, ol.delivered_at, ol.created_at)) AS first_service_at
                FROM invoice_scope i
                LEFT JOIN order_leistungen ol
                    ON ol.order_id = i.order_id
                   AND ol.status IN ('approved', 'delivered', 'invoiced')
                GROUP BY i.id
           ),
           delivered_mix AS (
                -- Pass-through lines are re-billed at 0 % whatever VAT
                -- their purchase carried.
                SELECT
                    COALESCE(
                        SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                            CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                        ))),
                        0
                    ) AS delivered_gross,
                    COALESCE(
                        SUM(
                            CASE
                                WHEN ol.is_cost_passthrough
                                    THEN order_line_net(ol.quantity, ol.unit_price, ol.discount_percent)
                                ELSE 0
                            END
                        ),
                        0
                    ) AS cost_passthrough_gross
                FROM order_leistungen ol
                JOIN orders o ON o.id = ol.order_id
                WHERE ol.status IN ('approved', 'delivered', 'invoiced')
                  AND UPPER(ol.currency) = 'EUR'
                  AND o.status <> 'cancelled'
                  AND o.intake_state <> 'draft'
           ),
           invoice_patient_mix AS (
                SELECT
                    COALESCE(
                        SUM(
                            CASE
                                WHEN p.insurance_type = 'self_pay' THEN i.net_billed_gross
                                ELSE 0
                            END
                        ),
                        0
                    ) AS self_pay_gross,
                    COALESCE(SUM(i.net_billed_gross), 0) AS invoice_gross_total
                FROM invoice_scope i
                LEFT JOIN patients p ON p.id = i.patient_id
           )
           SELECT
                COUNT(*) FILTER (WHERE i.created_at >= now() - interval '30 days')::bigint AS invoices_30d,
                COUNT(*)::bigint AS tracked_invoice_count,
                COUNT(*) FILTER (WHERE i.status = 'overdue')::bigint AS overdue_invoice_count,
                ROUND(AVG(i.net_billed_gross)::numeric, 2) AS avg_invoice_gross,
                -- Days from the first service to the invoice. Advance
                -- invoices are issued before any service by design and
                -- stay out; an invoice issued on the service day counts 0.
                ROUND(
                    (AVG(
                        CASE
                            WHEN sa.first_service_at IS NOT NULL THEN GREATEST(
                                EXTRACT(EPOCH FROM (i.issued_at - sa.first_service_at)) / 86400.0,
                                0
                            )
                        END
                    ) FILTER (WHERE i.invoice_type <> 'advance'))::numeric,
                    2
                ) AS avg_service_to_invoice_days,
                ROUND(
                    AVG(
                        CASE
                            WHEN i.paid_at IS NOT NULL
                                 AND i.paid_at <= i.issued_at + interval '14 days'
                                THEN 100
                            ELSE 0
                        END
                    )::numeric,
                    2
                ) AS paid_within_14d_rate_pct,
                MAX(dm.delivered_gross) AS delivered_gross,
                MAX(dm.cost_passthrough_gross) AS cost_passthrough_gross,
                MAX(ipm.self_pay_gross) AS self_pay_gross,
                MAX(ipm.invoice_gross_total) AS invoice_gross_total
           FROM invoice_scope i
           LEFT JOIN service_anchor sa ON sa.invoice_id = i.id
           CROSS JOIN delivered_mix dm
           CROSS JOIN invoice_patient_mix ipm"#,
        )
        .fetch_one(&state.db),
        deps.open_patient_receivables(&state.db, "EUR"),
        deps.open_advance_requests(&state.db, "EUR"),
    )?;

    let tracked_invoice_count = row.try_get::<i64, _>("tracked_invoice_count").unwrap_or(0);
    let overdue_invoice_count = row.try_get::<i64, _>("overdue_invoice_count").unwrap_or(0);
    let delivered_gross = row
        .try_get::<Decimal, _>("delivered_gross")
        .unwrap_or(Decimal::ZERO);
    let cost_passthrough_gross = row
        .try_get::<Decimal, _>("cost_passthrough_gross")
        .unwrap_or(Decimal::ZERO);
    let self_pay_gross = row
        .try_get::<Decimal, _>("self_pay_gross")
        .unwrap_or(Decimal::ZERO);
    let invoice_gross_total = row
        .try_get::<Decimal, _>("invoice_gross_total")
        .unwrap_or(Decimal::ZERO);

    Ok(json!({
        "invoices_30d": row.try_get::<i64, _>("invoices_30d").unwrap_or(0),
        "tracked_invoice_count": tracked_invoice_count,
        "overdue_invoice_count": overdue_invoice_count,
        "dunning_rate_pct": percentage(overdue_invoice_count, tracked_invoice_count),
        "avg_invoice_gross": optional_decimal_to_f64(
            row.try_get::<Option<Decimal>, _>("avg_invoice_gross").unwrap_or_default()
        ),
        "avg_service_to_invoice_days": optional_decimal_to_f64(
            row.try_get::<Option<Decimal>, _>("avg_service_to_invoice_days").unwrap_or_default()
        ),
        "paid_within_14d_rate_pct": optional_decimal_to_f64(
            row.try_get::<Option<Decimal>, _>("paid_within_14d_rate_pct").unwrap_or_default()
        ),
        "outstanding_receivables_total": decimal_to_string(outstanding_receivables_total),
        "open_advance_requests_total": decimal_to_string(open_advance_requests_total),
        "self_pay_share_pct": decimal_percentage(self_pay_gross, invoice_gross_total),
        "cost_passthrough_share_pct": decimal_percentage(cost_passthrough_gross, delivered_gross),
    }))
}

pub(super) async fn load_sales_kpis<D: StatsDeps>(
    deps: &D,
    state: &AppState,
) -> Result<Value, sqlx::Error> {
    let (summary, country_rows) = tokio::try_join!(
        sqlx::query(
            r#"SELECT
                (SELECT COUNT(*)::bigint
                 FROM leads
                 WHERE created_at >= now() - interval '30 days') AS new_leads_30d,
                (SELECT COUNT(*)::bigint
                 FROM leads
                 WHERE qualification_status = 'qualified'
                   AND status_changed_at >= now() - interval '30 days') AS qualified_leads_30d,
                (SELECT COUNT(*)::bigint
                 FROM leads
                 WHERE qualification_status = 'converted'
                   AND status_changed_at >= now() - interval '30 days') AS converted_leads_30d,
                (SELECT COUNT(*)::bigint
                 FROM leads
                 WHERE created_at >= now() - interval '90 days') AS leads_90d,
                (SELECT COUNT(*)::bigint
                 FROM leads
                 WHERE qualification_status = 'converted'
                   AND status_changed_at >= now() - interval '90 days') AS converted_leads_90d,
                (SELECT COUNT(*)::bigint
                 FROM providers
                 WHERE provider_type = 'medical'
                   AND created_at >= now() - interval '90 days') AS new_partner_clinics_90d"#,
        )
        .fetch_one(&state.db),
        sqlx::query(
            r#"SELECT NULLIF(BTRIM(country), '') AS country, COUNT(*)::bigint AS lead_count
           FROM leads
           WHERE created_at >= now() - interval '90 days'
           GROUP BY 1"#,
        )
        .fetch_all(&state.db),
    )?;
    let lead_countries = LeadCountryTally::from_rows(
        deps,
        country_rows.iter().map(|row| {
            (
                row.try_get::<Option<String>, _>("country")
                    .unwrap_or_default(),
                row.try_get::<i64, _>("lead_count").unwrap_or(0),
            )
        }),
    );

    let leads_90d = summary.try_get::<i64, _>("leads_90d").unwrap_or(0);
    let converted_leads_90d = summary
        .try_get::<i64, _>("converted_leads_90d")
        .unwrap_or(0);

    Ok(json!({
        "new_leads_30d": summary.try_get::<i64, _>("new_leads_30d").unwrap_or(0),
        "qualified_leads_30d": summary.try_get::<i64, _>("qualified_leads_30d").unwrap_or(0),
        "converted_leads_30d": summary.try_get::<i64, _>("converted_leads_30d").unwrap_or(0),
        "lead_to_patient_conversion_rate_pct": percentage(converted_leads_90d, leads_90d),
        "active_lead_country_count": lead_countries.known_country_count(),
        "new_partner_clinics_90d": summary
            .try_get::<i64, _>("new_partner_clinics_90d")
            .unwrap_or(0),
        "top_countries": lead_countries.top(5),
    }))
}

pub(super) async fn load_provider_kpis(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                p.id,
                p.name,
                p.provider_type,
                primary_taxonomy.id AS taxonomy_node_id,
                primary_taxonomy.code AS taxonomy_node_code,
                primary_taxonomy.name_de AS taxonomy_node_name_de,
                primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                (
                    SELECT COUNT(DISTINCT a.patient_id)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS active_patients_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS appointments_90d,
                (
                    SELECT COALESCE(
                        SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                            CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                        ))),
                        0
                    )
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS gross_service_volume,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS feedback_count,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_feedback_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_treatment_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.doctor_score, f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_doctor_score,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    JOIN order_followup_flows off ON off.order_id = ol.order_id
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS followup_orders_total,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    JOIN order_followup_flows off ON off.order_id = ol.order_id
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                      AND off.doctor_followup_status IN ('completed', 'not_required')
                      AND off.followup_1w_status IN ('completed', 'not_required')
                      AND off.followup_1m_status IN ('completed', 'not_required')
                      AND off.followup_6m_status IN ('completed', 'not_required')
                      AND off.package_end_status IN ('completed', 'not_required')
                      AND off.results_handoff_status = 'completed'
                ) AS followup_completed_orders
           FROM providers p
           LEFT JOIN LATERAL (
                SELECT
                    n.id,
                    n.code,
                    n.name_de,
                    n.name_ru
                FROM provider_taxonomy_assignments pta
                JOIN provider_taxonomy_nodes n
                  ON n.id = pta.taxonomy_node_id
                WHERE pta.provider_id = p.id
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
           ORDER BY gross_service_volume DESC, appointments_90d DESC, p.name
           LIMIT 10"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "provider_type": row.try_get::<String, _>("provider_type").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or(0),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or(0),
                "gross_service_volume": decimal_to_string(
                    row.try_get::<Decimal, _>("gross_service_volume").unwrap_or(Decimal::ZERO)
                ),
                "avg_feedback_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_feedback_score").unwrap_or_default()
                ),
            })
        })
        .collect())
}
