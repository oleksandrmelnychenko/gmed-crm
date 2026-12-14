use super::*;

pub(super) async fn forecasting_workspace(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ReportsView) {
        return resp;
    }

    let role = auth.role;
    let include_quote_pipeline = matches!(
        role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing | Role::Sales
    );
    let include_collections = matches!(role, Role::Ceo | Role::CeoAssistant | Role::Billing);
    let include_followup = matches!(
        role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
    );
    let include_clinic_capacity = matches!(
        role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing | Role::Sales
    );
    let can_see_financial = role.can_see_financial_data();

    let (quote_pipeline, collections, followup, clinic_capacity) = match tokio::try_join!(
        async {
            if include_quote_pipeline {
                load_forecast_quote_pipeline(&state, can_see_financial)
                    .await
                    .map(Some)
                    .map_err(|e| {
                        tracing::error!(error = %e, "load forecast quote pipeline");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load forecasting workspace",
                        )
                    })
            } else {
                Ok(None)
            }
        },
        async {
            if include_collections {
                load_forecast_collections(&state, can_see_financial)
                    .await
                    .map(Some)
                    .map_err(|e| {
                        tracing::error!(error = %e, "load forecast collections");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load forecasting workspace",
                        )
                    })
            } else {
                Ok(None)
            }
        },
        async {
            if include_followup {
                load_forecast_followup(&state).await.map(Some).map_err(|e| {
                    tracing::error!(error = %e, "load forecast followup");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load forecasting workspace",
                    )
                })
            } else {
                Ok(None)
            }
        },
        async {
            if include_clinic_capacity {
                load_forecast_clinic_capacity(&state)
                    .await
                    .map(Some)
                    .map_err(|e| {
                        tracing::error!(error = %e, "load forecast clinic capacity");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load forecasting workspace",
                        )
                    })
            } else {
                Ok(None)
            }
        },
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };

    let mut allowed_sections = Vec::new();
    if include_quote_pipeline {
        allowed_sections.push("quote_pipeline");
    }
    if include_collections {
        allowed_sections.push("collections");
    }
    if include_followup {
        allowed_sections.push("followup");
    }
    if include_clinic_capacity {
        allowed_sections.push("clinic_capacity");
    }

    Json(json!({
        "summary": {
            "open_quotes": quote_pipeline.as_ref().and_then(|value| value["open_quotes"].as_i64()).unwrap_or(0),
            "expiring_quotes_next_14d": quote_pipeline.as_ref().and_then(|value| value["expiring_next_14d"].as_i64()).unwrap_or(0),
            "pipeline_gross_total": quote_pipeline.as_ref().and_then(|value| value["gross_total"].as_str()),
            "weighted_pipeline_gross": quote_pipeline.as_ref().and_then(|value| value["weighted_gross"].as_str()),
            "due_next_14d_total": collections.as_ref().and_then(|value| value["due_next_14d_total"].as_str()),
            "overdue_open_total": collections.as_ref().and_then(|value| value["overdue_open_total"].as_str()),
            "followup_milestones_next_30d": followup.as_ref().and_then(|value| value["milestones_due_next_30d"].as_i64()).unwrap_or(0),
            "appointments_next_30d": clinic_capacity.as_ref().and_then(|value| value["appointments_next_30d_total"].as_i64()).unwrap_or(0),
        },
        "allowed_sections": allowed_sections,
        "quote_pipeline": quote_pipeline,
        "collections": collections,
        "followup": followup,
        "clinic_capacity": clinic_capacity,
    }))
    .into_response()
}

pub(super) async fn load_forecast_quote_pipeline(
    state: &AppState,
    can_see_financial: bool,
) -> Result<Value, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                q.status,
                COUNT(*)::bigint AS quote_count,
                COUNT(*) FILTER (
                    WHERE q.valid_until IS NOT NULL
                      AND q.valid_until BETWEEN CURRENT_DATE AND CURRENT_DATE + 14
                )::bigint AS expiring_next_14d,
                COALESCE(SUM(q.total_gross), 0) AS gross_total
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.status IN ('draft', 'sent', 'accepted')
             AND o.status NOT IN ('completed', 'cancelled')
             AND o.intake_state <> 'draft'
             AND (
                 q.status <> 'accepted'
                 OR NOT EXISTS (
                     SELECT 1
                     FROM invoices i
                     WHERE i.quote_id = q.id
                       AND i.invoice_type = 'final'
                       AND i.status NOT IN ('draft', 'cancelled')
                       AND i.total_gross - i.credited_amount > 0
                 )
             )
           GROUP BY q.status
           ORDER BY
                CASE q.status
                    WHEN 'accepted' THEN 1
                    WHEN 'sent' THEN 2
                    ELSE 3
                END"#,
    )
    .fetch_all(&state.db)
    .await?;

    let mut open_quotes = 0;
    let mut expiring_next_14d = 0;
    let mut gross_total_all = Decimal::ZERO;
    let mut weighted_total = Decimal::ZERO;
    let mut by_status = Vec::with_capacity(rows.len());

    for row in rows {
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let quote_count = row.try_get::<i64, _>("quote_count").unwrap_or(0);
        let expiring = row.try_get::<i64, _>("expiring_next_14d").unwrap_or(0);
        let gross_total = row
            .try_get::<Decimal, _>("gross_total")
            .unwrap_or(Decimal::ZERO);
        let weighted_gross = (gross_total * quote_status_weight(&status)).round_cents();

        open_quotes += quote_count;
        expiring_next_14d += expiring;
        gross_total_all += gross_total;
        weighted_total += weighted_gross;

        by_status.push(json!({
            "status": status,
            "quote_count": quote_count,
            "expiring_next_14d": expiring,
            "gross_total": can_see_financial.then(|| decimal_to_string(gross_total)),
            "weighted_gross": can_see_financial.then(|| decimal_to_string(weighted_gross)),
        }));
    }

    Ok(json!({
        "open_quotes": open_quotes,
        "expiring_next_14d": expiring_next_14d,
        "gross_total": can_see_financial.then(|| decimal_to_string(gross_total_all)),
        "weighted_gross": can_see_financial.then(|| decimal_to_string(weighted_total)),
        "by_status": by_status,
    }))
}

pub(super) async fn load_forecast_collections(
    state: &AppState,
    can_see_financial: bool,
) -> Result<Value, sqlx::Error> {
    let row = sqlx::query(
        r#"WITH invoice_scope AS (
                SELECT
                    COUNT(*) FILTER (
                        WHERE status NOT IN ('draft', 'paid', 'cancelled')
                          AND invoice_type <> 'advance'
                          AND UPPER(currency) = 'EUR'
                          AND due_date BETWEEN CURRENT_DATE AND CURRENT_DATE + 14
                    )::bigint AS due_next_14d_count,
                    COALESCE(
                        SUM(GREATEST(total_gross - COALESCE(credited_amount, 0) - COALESCE(paid_amount, 0) - COALESCE(prepayment_applied_amount, 0), 0)) FILTER (
                            WHERE status NOT IN ('draft', 'paid', 'cancelled')
                              AND invoice_type <> 'advance'
                              AND UPPER(currency) = 'EUR'
                              AND due_date BETWEEN CURRENT_DATE AND CURRENT_DATE + 14
                        ),
                        0
                    ) AS due_next_14d_total,
                    COUNT(*) FILTER (
                        WHERE status = 'overdue'
                          AND invoice_type <> 'advance'
                          AND UPPER(currency) = 'EUR'
                          AND total_gross - COALESCE(credited_amount, 0) > COALESCE(paid_amount, 0) + COALESCE(prepayment_applied_amount, 0)
                    )::bigint AS overdue_invoice_count,
                    COALESCE(
                        SUM(GREATEST(total_gross - COALESCE(credited_amount, 0) - COALESCE(paid_amount, 0) - COALESCE(prepayment_applied_amount, 0), 0)) FILTER (
                            WHERE status = 'overdue'
                              AND invoice_type <> 'advance'
                              AND UPPER(currency) = 'EUR'
                        ),
                        0
                    ) AS overdue_open_total,
                    COALESCE(
                        SUM(GREATEST(total_gross - COALESCE(credited_amount, 0) - COALESCE(paid_amount, 0) - COALESCE(prepayment_applied_amount, 0), 0)) FILTER (
                            WHERE status NOT IN ('draft', 'paid', 'cancelled')
                              AND invoice_type <> 'advance'
                              AND UPPER(currency) = 'EUR'
                        ),
                        0
                    ) AS outstanding_open_total
                FROM invoices
            ),
            debt_scope AS (
                SELECT
                    COUNT(*) FILTER (
                        WHERE status IN ('review_required', 'payment_plan', 'awaiting_payment', 'escalated')
                    )::bigint AS workflow_open_count,
                    COUNT(*) FILTER (WHERE status = 'payment_plan')::bigint AS payment_plan_count,
                    COUNT(*) FILTER (WHERE status = 'escalated')::bigint AS escalated_count,
                    COUNT(*) FILTER (
                        WHERE status IN ('review_required', 'payment_plan', 'awaiting_payment', 'escalated')
                          AND next_review_at IS NOT NULL
                          AND next_review_at <= now() + interval '7 day'
                    )::bigint AS reviews_due_7d
                FROM order_debt_management
            )
            SELECT
                invoice_scope.due_next_14d_count,
                invoice_scope.due_next_14d_total,
                invoice_scope.overdue_invoice_count,
                invoice_scope.overdue_open_total,
                invoice_scope.outstanding_open_total,
                debt_scope.workflow_open_count,
                debt_scope.payment_plan_count,
                debt_scope.escalated_count,
                debt_scope.reviews_due_7d
            FROM invoice_scope, debt_scope"#,
    )
    .fetch_one(&state.db)
    .await?;

    Ok(json!({
        "due_next_14d_count": row.try_get::<i64, _>("due_next_14d_count").unwrap_or(0),
        "due_next_14d_total": can_see_financial.then(|| {
            decimal_to_string(
                row.try_get::<Decimal, _>("due_next_14d_total").unwrap_or(Decimal::ZERO),
            )
        }),
        "overdue_invoice_count": row.try_get::<i64, _>("overdue_invoice_count").unwrap_or(0),
        "overdue_open_total": can_see_financial.then(|| {
            decimal_to_string(
                row.try_get::<Decimal, _>("overdue_open_total").unwrap_or(Decimal::ZERO),
            )
        }),
        "outstanding_open_total": can_see_financial.then(|| {
            decimal_to_string(
                row.try_get::<Decimal, _>("outstanding_open_total").unwrap_or(Decimal::ZERO),
            )
        }),
        "workflow_open_count": row.try_get::<i64, _>("workflow_open_count").unwrap_or(0),
        "payment_plan_count": row.try_get::<i64, _>("payment_plan_count").unwrap_or(0),
        "escalated_count": row.try_get::<i64, _>("escalated_count").unwrap_or(0),
        "reviews_due_7d": row.try_get::<i64, _>("reviews_due_7d").unwrap_or(0),
    }))
}

pub(super) async fn load_forecast_followup(state: &AppState) -> Result<Value, sqlx::Error> {
    let row = sqlx::query(
        r#"WITH closure_anchor AS (
                SELECT
                    entity_id AS order_id,
                    MAX(created_at) FILTER (WHERE to_stage = 'closure') AS closure_anchor_at
                FROM workflow_lifecycle_events
                WHERE entity_type = 'order'
                GROUP BY entity_id
            ),
            scoped AS (
                SELECT
                    o.id,
                    off.doctor_followup_status,
                    off.followup_1w_status,
                    off.followup_1m_status,
                    off.followup_6m_status,
                    off.package_end_date,
                    off.package_end_status,
                    off.results_handoff_status,
                    ca.closure_anchor_at
                FROM orders o
                JOIN order_followup_flows off ON off.order_id = o.id
                LEFT JOIN closure_anchor ca ON ca.order_id = o.id
                WHERE o.status = 'active'
            )
            SELECT
                COUNT(*) FILTER (
                    WHERE doctor_followup_status NOT IN ('completed', 'not_required')
                       OR followup_1w_status NOT IN ('completed', 'not_required')
                       OR followup_1m_status NOT IN ('completed', 'not_required')
                       OR followup_6m_status NOT IN ('completed', 'not_required')
                       OR package_end_status NOT IN ('completed', 'not_required')
                       OR results_handoff_status = 'pending'
                )::bigint AS active_orders,
                COUNT(*) FILTER (
                    WHERE doctor_followup_status NOT IN ('completed', 'not_required')
                )::bigint AS doctor_followup_open,
                COUNT(*) FILTER (
                    WHERE followup_1w_status NOT IN ('completed', 'not_required')
                      AND closure_anchor_at + interval '7 day' BETWEEN now() AND now() + interval '30 day'
                )::bigint AS followup_1w_due_next_30d,
                COUNT(*) FILTER (
                    WHERE followup_1m_status NOT IN ('completed', 'not_required')
                      AND closure_anchor_at + interval '30 day' BETWEEN now() AND now() + interval '30 day'
                )::bigint AS followup_1m_due_next_30d,
                COUNT(*) FILTER (
                    WHERE followup_6m_status NOT IN ('completed', 'not_required')
                      AND closure_anchor_at + interval '6 months' BETWEEN now() AND now() + interval '30 day'
                )::bigint AS followup_6m_due_next_30d,
                COUNT(*) FILTER (
                    WHERE package_end_status NOT IN ('completed', 'not_required')
                      AND package_end_date IS NOT NULL
                      AND package_end_date BETWEEN CURRENT_DATE AND CURRENT_DATE + 30
                )::bigint AS package_end_due_next_30d,
                COUNT(*) FILTER (
                    WHERE results_handoff_status = 'pending'
                )::bigint AS results_handoff_pending
            FROM scoped"#,
    )
    .fetch_one(&state.db)
    .await?;

    let followup_1w_due_next_30d = row
        .try_get::<i64, _>("followup_1w_due_next_30d")
        .unwrap_or(0);
    let followup_1m_due_next_30d = row
        .try_get::<i64, _>("followup_1m_due_next_30d")
        .unwrap_or(0);
    let followup_6m_due_next_30d = row
        .try_get::<i64, _>("followup_6m_due_next_30d")
        .unwrap_or(0);
    let package_end_due_next_30d = row
        .try_get::<i64, _>("package_end_due_next_30d")
        .unwrap_or(0);

    Ok(json!({
        "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or(0),
        "doctor_followup_open": row.try_get::<i64, _>("doctor_followup_open").unwrap_or(0),
        "followup_1w_due_next_30d": followup_1w_due_next_30d,
        "followup_1m_due_next_30d": followup_1m_due_next_30d,
        "followup_6m_due_next_30d": followup_6m_due_next_30d,
        "package_end_due_next_30d": package_end_due_next_30d,
        "results_handoff_pending": row.try_get::<i64, _>("results_handoff_pending").unwrap_or(0),
        "milestones_due_next_30d":
            followup_1w_due_next_30d
            + followup_1m_due_next_30d
            + followup_6m_due_next_30d
            + package_end_due_next_30d,
    }))
}

pub(super) async fn load_forecast_clinic_capacity(state: &AppState) -> Result<Value, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                p.id,
                p.name,
                p.address_city,
                (
                    SELECT COUNT(*)::bigint
                    FROM provider_doctor_links l
                    WHERE l.provider_id = p.id
                ) AS doctor_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status IN ('planned', 'confirmed', 'in_progress')
                      AND a.date BETWEEN CURRENT_DATE AND CURRENT_DATE + 30
                ) AS appointments_next_30d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status IN ('planned', 'confirmed', 'in_progress')
                      AND a.date BETWEEN CURRENT_DATE AND CURRENT_DATE + 30
                      AND a.checklist_phase = 'followup'
                ) AS followup_appointments_next_30d,
                (
                    SELECT COUNT(DISTINCT a.patient_id)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status IN ('planned', 'confirmed', 'in_progress')
                      AND a.date BETWEEN CURRENT_DATE AND CURRENT_DATE + 30
                ) AS patients_next_30d,
                (
                    SELECT COUNT(DISTINCT a.order_id)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status IN ('planned', 'confirmed', 'in_progress')
                      AND a.date BETWEEN CURRENT_DATE AND CURRENT_DATE + 30
                ) AS active_orders_next_30d
           FROM providers p
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
             AND EXISTS (
                    SELECT 1
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status IN ('planned', 'confirmed', 'in_progress')
                      AND a.date BETWEEN CURRENT_DATE AND CURRENT_DATE + 30
                )
           ORDER BY appointments_next_30d DESC, patients_next_30d DESC, p.name"#,
    )
    .fetch_all(&state.db)
    .await?;

    let mut appointments_next_30d_total = 0;
    let mut followup_appointments_next_30d_total = 0;
    let active_clinics = rows.len();
    let mut clinics = Vec::with_capacity(rows.len().min(15));

    for row in rows {
        let appointments_next_30d = row.try_get::<i64, _>("appointments_next_30d").unwrap_or(0);
        let followup_appointments_next_30d = row
            .try_get::<i64, _>("followup_appointments_next_30d")
            .unwrap_or(0);
        appointments_next_30d_total += appointments_next_30d;
        followup_appointments_next_30d_total += followup_appointments_next_30d;

        if clinics.len() < 15 {
            clinics.push(json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "doctor_count": row.try_get::<i64, _>("doctor_count").unwrap_or(0),
                "appointments_next_30d": appointments_next_30d,
                "followup_appointments_next_30d": followup_appointments_next_30d,
                "patients_next_30d": row.try_get::<i64, _>("patients_next_30d").unwrap_or(0),
                "active_orders_next_30d": row.try_get::<i64, _>("active_orders_next_30d").unwrap_or(0),
            }));
        }
    }

    Ok(json!({
        "appointments_next_30d_total": appointments_next_30d_total,
        "followup_appointments_next_30d_total": followup_appointments_next_30d_total,
        "active_clinics": active_clinics,
        "clinics": clinics,
    }))
}
