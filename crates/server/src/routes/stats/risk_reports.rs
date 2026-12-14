use super::*;

#[derive(Serialize)]
pub(super) struct RiskAnalysisPayload {
    pub(super) allowed_sections: Vec<&'static str>,
    pub(super) patient_manager: Option<PatientManagerRiskPayload>,
    pub(super) billing: Option<BillingRiskPayload>,
}

#[derive(Serialize)]
pub(super) struct PatientManagerRiskPayload {
    pub(super) summary: PatientManagerRiskSummary,
    pub(super) alerts: Vec<PatientManagerRiskAlert>,
}

#[derive(Serialize)]
pub(super) struct PatientManagerRiskSummary {
    pub(super) total_alerts: i64,
    pub(super) urgent_alerts: i64,
    pub(super) high_alerts: i64,
    pub(super) medium_alerts: i64,
    pub(super) complex_case_alerts: i64,
    pub(super) overdue_appointments: i64,
    pub(super) overdue_tasks: i64,
    pub(super) overdue_checklists: i64,
}

#[derive(Serialize)]
pub(super) struct PatientManagerRiskAlert {
    pub(super) patient_id: String,
    pub(super) patient_label: String,
    pub(super) severity: &'static str,
    pub(super) title_key: &'static str,
    pub(super) title: String,
    pub(super) reason_codes: Vec<String>,
    pub(super) reasons: Vec<String>,
    pub(super) reason_details: Vec<RiskReasonDetail>,
    pub(super) open_case_count: i64,
    pub(super) open_appointment_count: i64,
    pub(super) overdue_appointment_count: i64,
    pub(super) open_task_count: i64,
    pub(super) overdue_task_count: i64,
    pub(super) overdue_checklist_count: i64,
    pub(super) high_risk_label: bool,
    pub(super) fall_risk_label: bool,
}

#[derive(Serialize)]
pub(super) struct BillingRiskPayload {
    pub(super) summary: BillingRiskSummary,
    pub(super) alerts: Vec<BillingRiskAlert>,
}

#[derive(Serialize)]
pub(super) struct BillingRiskSummary {
    pub(super) total_alerts: i64,
    pub(super) urgent_alerts: i64,
    pub(super) high_alerts: i64,
    pub(super) medium_alerts: i64,
    pub(super) overdue_invoice_count: i64,
    pub(super) outstanding_balance_total: String,
    pub(super) exposure_gap_total: String,
}

#[derive(Serialize)]
pub(super) struct BillingRiskAlert {
    pub(super) order_id: String,
    pub(super) order_number: String,
    pub(super) patient_id: String,
    pub(super) patient_label: String,
    pub(super) severity: &'static str,
    pub(super) title_key: &'static str,
    pub(super) title: String,
    pub(super) reason_codes: Vec<String>,
    pub(super) reasons: Vec<String>,
    pub(super) reason_details: Vec<RiskReasonDetail>,
    pub(super) phase: String,
    pub(super) package_coverage_status: String,
    pub(super) overdue_invoice_count: i64,
    pub(super) unpaid_advance_invoice_count: i64,
    pub(super) outstanding_balance: String,
    pub(super) service_gross: String,
    pub(super) invoiced_total: String,
    pub(super) exposure_gap: String,
}

#[derive(Clone, Serialize)]
pub(super) struct RiskReasonDetail {
    pub(super) code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) amount: Option<String>,
}

impl RiskReasonDetail {
    pub(super) fn code(code: &'static str) -> Self {
        Self {
            code,
            count: None,
            amount: None,
        }
    }

    pub(super) fn count(code: &'static str, count: i64) -> Self {
        Self {
            count: Some(count),
            ..Self::code(code)
        }
    }

    pub(super) fn amount(code: &'static str, amount: String) -> Self {
        Self {
            amount: Some(amount),
            ..Self::code(code)
        }
    }
}

pub(super) fn risk_reason_codes(details: &[RiskReasonDetail]) -> Vec<String> {
    details.iter().map(|item| item.code.to_string()).collect()
}

pub(super) async fn risk_analysis(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
    ]) {
        return resp;
    }

    let include_pm = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager
    );
    let include_billing = matches!(auth.role, Role::Ceo | Role::CeoAssistant | Role::Billing);

    let (patient_manager, billing) = match tokio::try_join!(
        async {
            if include_pm {
                let manager_scope = if auth.role == Role::PatientManager {
                    Some(auth.user_id)
                } else {
                    None
                };
                let not_denied =
                    crate::routes::patients::patient_not_denied_sql(&state, &auth, "p.id").await?;
                load_patient_manager_risks(&state, manager_scope, &not_denied)
                    .await
                    .map(Some)
                    .map_err(|e| {
                        tracing::error!(error = %e, user_id = %auth.user_id, "load patient-manager risk analysis");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load risk analysis",
                        )
                    })
            } else {
                Ok(None)
            }
        },
        async {
            if include_billing {
                let not_denied =
                    crate::routes::patients::patient_not_denied_sql(&state, &auth, "o.patient_id")
                        .await?;
                load_billing_risks(&state, &not_denied)
                    .await
                    .map(Some)
                    .map_err(|e| {
                        tracing::error!(error = %e, user_id = %auth.user_id, "load billing risk analysis");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load risk analysis",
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
    if include_pm {
        allowed_sections.push("patient_manager");
    }
    if include_billing {
        allowed_sections.push("billing");
    }

    Json(RiskAnalysisPayload {
        allowed_sections,
        patient_manager,
        billing,
    })
    .into_response()
}

pub(super) fn risk_severity_rank(value: &str) -> i32 {
    match value {
        "urgent" => 3,
        "high" => 2,
        "medium" => 1,
        _ => 0,
    }
}

pub(super) async fn load_patient_manager_risks(
    state: &AppState,
    manager_scope: Option<uuid::Uuid>,
    not_denied: &str,
) -> Result<PatientManagerRiskPayload, sqlx::Error> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH scoped_patients AS (
                SELECT DISTINCT
                    p.id,
                    p.patient_id,
                    p.first_name,
                    p.last_name,
                    p.functional_labels
                FROM patients p
                LEFT JOIN patient_assignments pa
                  ON pa.patient_id = p.id
                 AND pa.revoked_at IS NULL
                WHERE p.is_active = true
                  AND ($1::uuid IS NULL OR pa.user_id = $1)
                  AND {not_denied}
            ),
            case_stats AS (
                SELECT
                    c.patient_id,
                    COUNT(*) FILTER (WHERE c.status <> 'closed')::bigint AS open_case_count
                FROM cases c
                GROUP BY c.patient_id
            ),
            appointment_stats AS (
                SELECT
                    a.patient_id,
                    COUNT(*) FILTER (
                        WHERE a.status IN ('planned', 'confirmed', 'in_progress')
                    )::bigint AS open_appointment_count,
                    COUNT(*) FILTER (
                        WHERE a.status IN ('planned', 'confirmed', 'in_progress')
                          AND a.date < CURRENT_DATE
                    )::bigint AS overdue_appointment_count
                FROM appointments a
                GROUP BY a.patient_id
            ),
            task_stats AS (
                SELECT
                    t.patient_id,
                    COUNT(*) FILTER (
                        WHERE t.status NOT IN ('completed', 'cancelled')
                    )::bigint AS open_task_count,
                    COUNT(*) FILTER (
                        WHERE t.status NOT IN ('completed', 'cancelled')
                          AND t.due_date < now()
                    )::bigint AS overdue_task_count
                FROM tasks t
                WHERE t.patient_id IS NOT NULL
                GROUP BY t.patient_id
            ),
            checklist_stats AS (
                SELECT
                    w.patient_id,
                    COUNT(*) FILTER (WHERE NOT w.is_completed)::bigint AS open_checklist_count,
                    COUNT(*) FILTER (
                        WHERE NOT w.is_completed
                          AND w.due_date < now()
                    )::bigint AS overdue_checklist_count
                FROM workflow_checklist_items w
                WHERE w.patient_id IS NOT NULL
                GROUP BY w.patient_id
            )
            SELECT
                sp.id,
                sp.patient_id,
                sp.first_name,
                sp.last_name,
                sp.functional_labels,
                COALESCE(cs.open_case_count, 0) AS open_case_count,
                COALESCE(ap.open_appointment_count, 0) AS open_appointment_count,
                COALESCE(ap.overdue_appointment_count, 0) AS overdue_appointment_count,
                COALESCE(ts.open_task_count, 0) AS open_task_count,
                COALESCE(ts.overdue_task_count, 0) AS overdue_task_count,
                COALESCE(ch.open_checklist_count, 0) AS open_checklist_count,
                COALESCE(ch.overdue_checklist_count, 0) AS overdue_checklist_count
            FROM scoped_patients sp
            LEFT JOIN case_stats cs ON cs.patient_id = sp.id
            LEFT JOIN appointment_stats ap ON ap.patient_id = sp.id
            LEFT JOIN task_stats ts ON ts.patient_id = sp.id
            LEFT JOIN checklist_stats ch ON ch.patient_id = sp.id
            WHERE COALESCE(cs.open_case_count, 0) > 0
               OR COALESCE(ap.open_appointment_count, 0) > 0
               OR COALESCE(ts.open_task_count, 0) > 0
               OR COALESCE(ch.open_checklist_count, 0) > 0
               OR 'high_risk' = ANY(COALESCE(sp.functional_labels, ARRAY[]::text[]))
               OR 'fall_risk' = ANY(COALESCE(sp.functional_labels, ARRAY[]::text[]))
            ORDER BY
                COALESCE(ap.overdue_appointment_count, 0) DESC,
                COALESCE(ts.overdue_task_count, 0) DESC,
                COALESCE(ch.overdue_checklist_count, 0) DESC,
                COALESCE(cs.open_case_count, 0) DESC,
                sp.last_name,
                sp.first_name
            LIMIT 25"#
    )))
    .bind(manager_scope)
    .fetch_all(&state.db)
    .await?;

    let mut alerts = Vec::new();
    let mut urgent_alerts = 0;
    let mut high_alerts = 0;
    let mut medium_alerts = 0;
    let mut complex_case_alerts = 0;
    let mut overdue_appointments = 0;
    let mut overdue_tasks = 0;
    let mut overdue_checklists = 0;

    for row in rows {
        let patient_id = row
            .try_get::<uuid::Uuid, _>("id")
            .unwrap_or_else(|_| uuid::Uuid::nil());
        let patient_label = format!(
            "{} {}",
            row.try_get::<String, _>("first_name").unwrap_or_default(),
            row.try_get::<String, _>("last_name").unwrap_or_default()
        )
        .trim()
        .to_string();
        let functional_labels = row
            .try_get::<Vec<String>, _>("functional_labels")
            .unwrap_or_default();
        let high_risk_label = functional_labels.iter().any(|value| value == "high_risk");
        let fall_risk_label = functional_labels.iter().any(|value| value == "fall_risk");
        let open_case_count = row.try_get::<i64, _>("open_case_count").unwrap_or(0);
        let open_appointment_count = row.try_get::<i64, _>("open_appointment_count").unwrap_or(0);
        let overdue_appointment_count = row
            .try_get::<i64, _>("overdue_appointment_count")
            .unwrap_or(0);
        let open_task_count = row.try_get::<i64, _>("open_task_count").unwrap_or(0);
        let overdue_task_count = row.try_get::<i64, _>("overdue_task_count").unwrap_or(0);
        let overdue_checklist_count = row
            .try_get::<i64, _>("overdue_checklist_count")
            .unwrap_or(0);

        let complex_case = high_risk_label
            || fall_risk_label
            || open_case_count >= 2
            || (open_case_count >= 1 && open_appointment_count >= 2);

        let mut reason_details = Vec::new();
        if high_risk_label {
            reason_details.push(RiskReasonDetail::code(
                "risk.patient_manager.reason.high_risk_label",
            ));
        }
        if fall_risk_label {
            reason_details.push(RiskReasonDetail::code(
                "risk.patient_manager.reason.fall_risk_label",
            ));
        }
        if open_case_count >= 2 {
            reason_details.push(RiskReasonDetail::count(
                "risk.patient_manager.reason.multiple_open_cases",
                open_case_count,
            ));
        } else if open_case_count >= 1 && reason_details.is_empty() {
            reason_details.push(RiskReasonDetail::count(
                "risk.patient_manager.reason.open_case",
                open_case_count,
            ));
        }
        if overdue_appointment_count > 0 {
            reason_details.push(RiskReasonDetail::count(
                "risk.patient_manager.reason.overdue_appointments",
                overdue_appointment_count,
            ));
        }
        if open_appointment_count >= 3 {
            reason_details.push(RiskReasonDetail::count(
                "risk.patient_manager.reason.open_appointments_pressure",
                open_appointment_count,
            ));
        }
        if overdue_task_count > 0 {
            reason_details.push(RiskReasonDetail::count(
                "risk.patient_manager.reason.overdue_pm_tasks",
                overdue_task_count,
            ));
        }
        if overdue_checklist_count > 0 {
            reason_details.push(RiskReasonDetail::count(
                "risk.patient_manager.reason.overdue_checklist_items",
                overdue_checklist_count,
            ));
        }

        if reason_details.is_empty() {
            continue;
        }

        let severity = if overdue_appointment_count > 0
            || overdue_task_count > 0
            || overdue_checklist_count > 0
        {
            "urgent"
        } else if complex_case || open_appointment_count >= 3 {
            "high"
        } else {
            "medium"
        };

        match severity {
            "urgent" => urgent_alerts += 1,
            "high" => high_alerts += 1,
            _ => medium_alerts += 1,
        }
        if complex_case {
            complex_case_alerts += 1;
        }
        overdue_appointments += overdue_appointment_count;
        overdue_tasks += overdue_task_count;
        overdue_checklists += overdue_checklist_count;

        let reason_codes = risk_reason_codes(&reason_details);
        let reasons = reason_codes.clone();

        alerts.push(PatientManagerRiskAlert {
            patient_id: patient_id.to_string(),
            patient_label,
            severity,
            title_key: "risk.patient_manager.care_coordination",
            title: "risk.patient_manager.care_coordination".to_string(),
            reason_codes,
            reasons,
            reason_details,
            open_case_count,
            open_appointment_count,
            overdue_appointment_count,
            open_task_count,
            overdue_task_count,
            overdue_checklist_count,
            high_risk_label,
            fall_risk_label,
        });
    }

    alerts.sort_by(|left, right| {
        risk_severity_rank(right.severity)
            .cmp(&risk_severity_rank(left.severity))
            .then(
                right
                    .overdue_appointment_count
                    .cmp(&left.overdue_appointment_count),
            )
            .then(right.overdue_task_count.cmp(&left.overdue_task_count))
            .then(right.open_case_count.cmp(&left.open_case_count))
            .then(left.patient_label.cmp(&right.patient_label))
    });

    Ok(PatientManagerRiskPayload {
        summary: PatientManagerRiskSummary {
            total_alerts: alerts.len() as i64,
            urgent_alerts,
            high_alerts,
            medium_alerts,
            complex_case_alerts,
            overdue_appointments,
            overdue_tasks,
            overdue_checklists,
        },
        alerts,
    })
}

pub(super) async fn load_billing_risks(
    state: &AppState,
    not_denied: &str,
) -> Result<BillingRiskPayload, sqlx::Error> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH service_stats AS (
                SELECT
                    ol.order_id,
                    COALESCE(
                        SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                            CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                        ))),
                        0
                    ) AS service_gross
                FROM order_leistungen ol
                WHERE ol.status IN ('delivered', 'approved', 'invoiced')
                  AND UPPER(ol.currency) = 'EUR'
                  -- «Erfasst, nicht berechnen»: nothing is owed, no exposure.
                  AND ol.patient_billable
                GROUP BY ol.order_id
            ),
            invoice_stats AS (
                SELECT
                    i.order_id,
                    COUNT(*) FILTER (
                        WHERE i.status = 'overdue' AND i.invoice_type <> 'advance'
                    )::bigint AS overdue_invoice_count,
                    COUNT(*) FILTER (
                        WHERE i.status NOT IN ('paid', 'cancelled') AND i.invoice_type <> 'advance'
                    )::bigint AS open_invoice_count,
                    COUNT(*) FILTER (
                        WHERE i.invoice_type = 'advance'
                          AND i.status NOT IN ('paid', 'cancelled')
                    )::bigint AS unpaid_advance_invoice_count,
                    COALESCE(
                        SUM(GREATEST(i.total_gross - i.credited_amount, 0))
                            FILTER (WHERE i.status <> 'cancelled' AND i.invoice_type <> 'advance'),
                        0
                    ) AS invoiced_total,
                    COALESCE(
                        SUM(GREATEST(i.total_gross - i.credited_amount - i.paid_amount - i.prepayment_applied_amount, 0))
                            FILTER (WHERE i.status NOT IN ('paid', 'cancelled') AND i.invoice_type <> 'advance'),
                        0
                    ) AS outstanding_balance
                FROM invoices i
                -- A draft is not issued yet: it is neither billed nor owed.
                WHERE i.status <> 'draft'
                  AND UPPER(i.currency) = 'EUR'
                GROUP BY i.order_id
            )
            SELECT
                o.id,
                o.order_number,
                o.patient_id,
                p.first_name,
                p.last_name,
                o.phase,
                o.package_coverage_status,
                COALESCE(ss.service_gross, 0) AS service_gross,
                COALESCE(inv.invoiced_total, 0) AS invoiced_total,
                COALESCE(inv.outstanding_balance, 0) AS outstanding_balance,
                COALESCE(inv.overdue_invoice_count, 0) AS overdue_invoice_count,
                COALESCE(inv.unpaid_advance_invoice_count, 0) AS unpaid_advance_invoice_count
            FROM orders o
            JOIN patients p ON p.id = o.patient_id
            LEFT JOIN service_stats ss ON ss.order_id = o.id
            LEFT JOIN invoice_stats inv ON inv.order_id = o.id
            WHERE o.status = 'active'
              AND o.intake_state <> 'draft'
              AND {not_denied}
              AND (
                    COALESCE(inv.overdue_invoice_count, 0) > 0
                 OR COALESCE(inv.outstanding_balance, 0) > 0
                 OR COALESCE(inv.unpaid_advance_invoice_count, 0) > 0
                 OR (
                        COALESCE(ss.service_gross, 0) > COALESCE(inv.invoiced_total, 0)
                    AND o.phase IN ('execution', 'closure', 'followup')
                 )
              )
            ORDER BY
                COALESCE(inv.overdue_invoice_count, 0) DESC,
                COALESCE(inv.outstanding_balance, 0) DESC,
                COALESCE(ss.service_gross, 0) DESC,
                o.order_number"#
    )))
    .fetch_all(&state.db)
    .await?;

    let mut alerts = Vec::new();
    let mut urgent_alerts = 0;
    let mut high_alerts = 0;
    let mut medium_alerts = 0;
    let mut overdue_invoice_count = 0;
    let mut outstanding_balance_total = Decimal::ZERO;
    let mut exposure_gap_total = Decimal::ZERO;

    for row in rows {
        let order_id = row
            .try_get::<uuid::Uuid, _>("id")
            .unwrap_or_else(|_| uuid::Uuid::nil());
        let patient_id = row
            .try_get::<uuid::Uuid, _>("patient_id")
            .unwrap_or_else(|_| uuid::Uuid::nil());
        let patient_label = format!(
            "{} {}",
            row.try_get::<String, _>("first_name").unwrap_or_default(),
            row.try_get::<String, _>("last_name").unwrap_or_default()
        )
        .trim()
        .to_string();
        let phase = row.try_get::<String, _>("phase").unwrap_or_default();
        let package_coverage_status = row
            .try_get::<String, _>("package_coverage_status")
            .unwrap_or_else(|_| "unknown".to_string());
        let service_gross = row
            .try_get::<Decimal, _>("service_gross")
            .unwrap_or(Decimal::ZERO);
        let invoiced_total = row
            .try_get::<Decimal, _>("invoiced_total")
            .unwrap_or(Decimal::ZERO);
        let outstanding_balance = row
            .try_get::<Decimal, _>("outstanding_balance")
            .unwrap_or(Decimal::ZERO);
        let exposure_gap = if service_gross > invoiced_total {
            service_gross - invoiced_total
        } else {
            Decimal::ZERO
        };
        let overdue_invoices = row.try_get::<i64, _>("overdue_invoice_count").unwrap_or(0);
        let unpaid_advance_invoice_count = row
            .try_get::<i64, _>("unpaid_advance_invoice_count")
            .unwrap_or(0);

        let mut reason_details = Vec::new();
        if overdue_invoices > 0 {
            reason_details.push(RiskReasonDetail::count(
                "risk.billing.reason.overdue_invoices",
                overdue_invoices,
            ));
        }
        if unpaid_advance_invoice_count > 0 {
            reason_details.push(RiskReasonDetail::count(
                "risk.billing.reason.unpaid_advance_invoices",
                unpaid_advance_invoice_count,
            ));
        }
        if outstanding_balance > Decimal::ZERO {
            reason_details.push(RiskReasonDetail::amount(
                "risk.billing.reason.outstanding_balance",
                decimal_to_string(outstanding_balance),
            ));
        }
        if exposure_gap > Decimal::ZERO {
            reason_details.push(RiskReasonDetail::amount(
                "risk.billing.reason.exposure_gap",
                decimal_to_string(exposure_gap),
            ));
        }

        if reason_details.is_empty() {
            continue;
        }

        let severity = if overdue_invoices > 0 || outstanding_balance >= Decimal::from(5000) {
            "urgent"
        } else if unpaid_advance_invoice_count > 0 || exposure_gap > Decimal::ZERO {
            "high"
        } else {
            "medium"
        };

        match severity {
            "urgent" => urgent_alerts += 1,
            "high" => high_alerts += 1,
            _ => medium_alerts += 1,
        }
        overdue_invoice_count += overdue_invoices;
        outstanding_balance_total += outstanding_balance;
        exposure_gap_total += exposure_gap;

        let reason_codes = risk_reason_codes(&reason_details);
        let reasons = reason_codes.clone();

        alerts.push(BillingRiskAlert {
            order_id: order_id.to_string(),
            order_number: row.try_get::<String, _>("order_number").unwrap_or_default(),
            patient_id: patient_id.to_string(),
            patient_label,
            severity,
            title_key: "risk.billing.financial_exposure",
            title: "risk.billing.financial_exposure".to_string(),
            reason_codes,
            reasons,
            reason_details,
            phase,
            package_coverage_status,
            overdue_invoice_count: overdue_invoices,
            unpaid_advance_invoice_count,
            outstanding_balance: decimal_to_string(outstanding_balance),
            service_gross: decimal_to_string(service_gross),
            invoiced_total: decimal_to_string(invoiced_total),
            exposure_gap: decimal_to_string(exposure_gap),
        });
    }

    alerts.sort_by(|left, right| {
        risk_severity_rank(right.severity)
            .cmp(&risk_severity_rank(left.severity))
            .then(right.overdue_invoice_count.cmp(&left.overdue_invoice_count))
            .then(
                right
                    .unpaid_advance_invoice_count
                    .cmp(&left.unpaid_advance_invoice_count),
            )
            .then(left.order_number.cmp(&right.order_number))
    });

    Ok(BillingRiskPayload {
        summary: BillingRiskSummary {
            total_alerts: alerts.len() as i64,
            urgent_alerts,
            high_alerts,
            medium_alerts,
            overdue_invoice_count,
            outstanding_balance_total: decimal_to_string(outstanding_balance_total),
            exposure_gap_total: decimal_to_string(exposure_gap_total),
        },
        alerts,
    })
}
