use super::*;

pub(super) fn is_valid_order_phase(value: &str) -> bool {
    matches!(
        value,
        "discovery" | "intake" | "execution" | "closure" | "followup"
    )
}

pub(super) fn is_valid_order_status(value: &str) -> bool {
    matches!(value, "active" | "paused" | "completed" | "cancelled")
}

pub(super) fn is_valid_package_coverage_status(value: &str) -> bool {
    matches!(value, "unknown" | "covered" | "not_covered")
}

pub(super) fn is_valid_treatment_plan_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "sent" | "agreed" | "correction_requested" | "finalized"
    )
}

pub(super) fn is_valid_preparation_documents_status(value: &str) -> bool {
    matches!(value, "pending" | "sent" | "not_required")
}

pub(super) fn is_valid_interpreter_briefing_status(value: &str) -> bool {
    matches!(value, "not_needed" | "pending" | "completed")
}

pub(super) fn resolve_interpreter_briefing_status(
    effective_interpreter_required: bool,
    requested: Option<&str>,
    current: &str,
) -> String {
    if !effective_interpreter_required {
        return "not_needed".to_string();
    }
    let candidate = requested.unwrap_or(current);
    if candidate == "not_needed" {
        "pending".to_string()
    } else {
        candidate.to_string()
    }
}

pub(super) fn is_valid_execution_arrival_status(value: &str) -> bool {
    matches!(value, "pending" | "arrived" | "not_required")
}

pub(super) fn is_valid_execution_step_status(value: &str) -> bool {
    matches!(
        value,
        "pending" | "in_progress" | "completed" | "not_required"
    )
}

pub(super) fn is_valid_execution_issue_status(value: &str) -> bool {
    matches!(
        value,
        "pending" | "monitoring" | "resolved" | "not_required"
    )
}

pub(super) fn is_valid_followup_status(value: &str) -> bool {
    matches!(
        value,
        "pending" | "scheduled" | "completed" | "not_required"
    )
}

pub(super) fn is_valid_results_handoff_status(value: &str) -> bool {
    matches!(value, "pending" | "completed" | "not_required")
}

pub(super) struct OrderProcessReadiness {
    pub(super) execution_ready: bool,
    pub(super) blocking_reasons: Vec<String>,
    pub(super) estimate_outdated: bool,
    pub(super) payload: serde_json::Value,
}

#[derive(Clone, Copy)]
pub(super) struct OrderPlanningRequirements {
    pub(super) medical_required: bool,
    pub(super) non_medical_required: bool,
    pub(super) interpreter_required: bool,
}

pub(super) struct OrderPlanningReadiness {
    pub(super) planning_ready: bool,
    pub(super) blocking_reasons: Vec<String>,
    pub(super) requirements: OrderPlanningRequirements,
    pub(super) payload: serde_json::Value,
}

pub(super) struct OrderExecutionReadiness {
    pub(super) closure_ready: bool,
    pub(super) blocking_reasons: Vec<String>,
    pub(super) payload: serde_json::Value,
}

pub(super) struct OrderFollowupReadiness {
    pub(super) followup_ready: bool,
    pub(super) blocking_reasons: Vec<String>,
    pub(super) payload: serde_json::Value,
}

pub(super) fn next_order_phase(current: &str) -> Option<&'static str> {
    match current {
        "discovery" => Some("intake"),
        "intake" => Some("execution"),
        "execution" => Some("closure"),
        "closure" => Some("followup"),
        _ => None,
    }
}

pub(super) const ORDER_STEPS_LOCKED_CODE: &str = "order_steps_locked";

pub async fn ensure_order_steps_open(
    state: &AppState,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    let status = sqlx::query_scalar::<_, String>("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, %order_id, "load order status before a step change");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order")
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Order not found"))?;
    if matches!(status.as_str(), "completed" | "cancelled") {
        return Err((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Conflict",
                "message": "The steps of a completed or cancelled order cannot be changed",
                "code": ORDER_STEPS_LOCKED_CODE,
                "order_status": status,
            })),
        )
            .into_response());
    }
    Ok(())
}

pub(super) fn allowed_order_statuses(current: &str) -> &'static [&'static str] {
    match current {
        "active" => &["paused", "completed", "cancelled"],
        "paused" => &["active", "cancelled"],
        _ => &[],
    }
}

pub(super) struct FollowupMilestoneSpec {
    pub(super) key: &'static str,
    pub(super) status_column: &'static str,
    pub(super) date_column: Option<&'static str>,
    pub(super) label: &'static str,
}

pub(super) const FOLLOWUP_MILESTONE_SPECS: [FollowupMilestoneSpec; 5] = [
    FollowupMilestoneSpec {
        key: "doctor",
        status_column: "doctor_followup_status",
        date_column: None,
        label: "Doctor follow-up",
    },
    FollowupMilestoneSpec {
        key: "post_1w",
        status_column: "followup_1w_status",
        date_column: Some("followup_1w_date"),
        label: "1-week follow-up",
    },
    FollowupMilestoneSpec {
        key: "post_1m",
        status_column: "followup_1m_status",
        date_column: Some("followup_1m_date"),
        label: "1-month follow-up",
    },
    FollowupMilestoneSpec {
        key: "post_6m",
        status_column: "followup_6m_status",
        date_column: Some("followup_6m_date"),
        label: "6-month follow-up",
    },
    FollowupMilestoneSpec {
        key: "package_end",
        status_column: "package_end_status",
        date_column: None,
        label: "Package-end follow-up",
    },
];

pub(super) const FOLLOWUP_VISIT_MILESTONE_SQL: &str = r#"COALESCE(followup_milestone, CASE
        WHEN title ILIKE '1-week follow-up check-in%' OR title ILIKE 'Контроль%1 неделю%' OR title ILIKE 'Nachsorge nach 1 Woche%' THEN 'post_1w'
        WHEN title ILIKE '1-month follow-up check-in%' OR title ILIKE 'Контроль%1 месяц%' OR title ILIKE 'Nachsorge nach 1 Monat%' THEN 'post_1m'
        WHEN title ILIKE '6-month follow-up check-in%' OR title ILIKE 'Контроль%6 месяцев%' OR title ILIKE 'Nachsorge nach 6 Monaten%' THEN 'post_6m'
        WHEN title ILIKE 'Doctor-directed:%' THEN 'doctor'
        WHEN title ILIKE 'Package-end:%' THEN 'package_end'
    END)"#;

#[derive(Debug, Clone)]
pub(super) struct FollowupVisit {
    pub(super) id: Uuid,
    pub(super) milestone: Option<String>,
    pub(super) date: chrono::NaiveDate,
    pub(super) status: String,
}

impl FollowupVisit {
    pub(super) fn is_open(&self) -> bool {
        self.status != "completed"
    }
}

pub(super) async fn load_followup_visits<'e, E>(
    executor: E,
    order_id: Uuid,
) -> Result<Vec<FollowupVisit>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    Ok(load_followup_visits_scoped(executor, &[order_id], false)
        .await?
        .remove(&order_id)
        .unwrap_or_default())
}

pub(super) async fn load_followup_visits_scoped<'e, E>(
    executor: E,
    order_ids: &[Uuid],
    released_only: bool,
) -> Result<std::collections::HashMap<Uuid, Vec<FollowupVisit>>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT order_id, id, date, status, {FOLLOWUP_VISIT_MILESTONE_SQL} AS milestone
           FROM appointments
           WHERE order_id = ANY($1)
             AND (checklist_phase = 'followup' OR care_path_kind = 'followup')
             AND status <> 'cancelled'
             AND (NOT $2 OR portal_released_at IS NOT NULL)
           ORDER BY date, created_at, id"#
    )))
    .bind(order_ids)
    .bind(released_only)
    .fetch_all(executor)
    .await?;
    let mut visits = std::collections::HashMap::<Uuid, Vec<FollowupVisit>>::new();
    for row in rows {
        visits
            .entry(row.try_get("order_id")?)
            .or_default()
            .push(FollowupVisit {
                id: row.try_get("id")?,
                milestone: row.try_get("milestone")?,
                date: row.try_get("date")?,
                status: row.try_get("status")?,
            });
    }
    Ok(visits)
}

pub(super) fn followup_milestone_visits<'a>(
    visits: &'a [FollowupVisit],
    milestone: &'a str,
) -> impl Iterator<Item = &'a FollowupVisit> + 'a {
    visits
        .iter()
        .filter(move |visit| visit.milestone.as_deref() == Some(milestone))
}

pub(super) fn open_followup_visit<'a>(
    visits: &'a [FollowupVisit],
    milestone: &'a str,
) -> Option<&'a FollowupVisit> {
    followup_milestone_visits(visits, milestone).find(|visit| visit.is_open())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FollowupCompletionBlock {
    OpenVisit {
        appointment_id: Uuid,
        date: chrono::NaiveDate,
    },
    BeforeDate {
        date: chrono::NaiveDate,
    },
}

impl FollowupCompletionBlock {
    pub(super) fn reason(self, label: &str) -> String {
        match self {
            Self::OpenVisit { date, .. } => {
                format!("{label} visit on {} is still open", date.format("%d.%m.%Y"))
            }
            Self::BeforeDate { date } => format!(
                "{label} cannot be completed before {}",
                date.format("%d.%m.%Y")
            ),
        }
    }

    pub(super) fn details(self, milestone: &str) -> serde_json::Value {
        match self {
            Self::OpenVisit {
                appointment_id,
                date,
            } => serde_json::json!({
                "code": "followup_visit_open",
                "milestone": milestone,
                "appointment_id": appointment_id,
                "date": date,
            }),
            Self::BeforeDate { date } => serde_json::json!({
                "code": "followup_before_date",
                "milestone": milestone,
                "date": date,
            }),
        }
    }
}

pub(super) fn followup_completion_block(
    visits: &[FollowupVisit],
    milestone: &str,
    planned_date: Option<chrono::NaiveDate>,
    today: chrono::NaiveDate,
) -> Option<FollowupCompletionBlock> {
    if let Some(visit) = open_followup_visit(visits, milestone) {
        return Some(FollowupCompletionBlock::OpenVisit {
            appointment_id: visit.id,
            date: visit.date,
        });
    }
    let has_visits = followup_milestone_visits(visits, milestone)
        .next()
        .is_some();
    match planned_date {
        Some(date) if !has_visits && date > today => {
            Some(FollowupCompletionBlock::BeforeDate { date })
        }
        _ => None,
    }
}

pub(super) async fn load_order_completion_blockers(
    state: &AppState,
    order_id: Uuid,
    process_gates: &OrderProcessReadiness,
) -> Result<Vec<String>, axum::response::Response> {
    let mut reasons = Vec::new();
    if !process_gates.execution_ready {
        reasons.extend(process_gates.blocking_reasons.clone());
    }

    let followup_fut = async {
        sqlx::query(
            r#"SELECT doctor_followup_status, followup_1w_status, followup_1m_status,
                      followup_6m_status, package_end_status, results_handoff_status,
                      followup_1w_date, followup_1m_date, followup_6m_date
               FROM order_followup_flows
               WHERE order_id = $1"#,
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, order_id = %order_id, "load order completion follow-up state");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate order completion",
            )
        })
    };

    let visits_fut = async {
        load_followup_visits(&state.db, order_id)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, order_id = %order_id, "load follow-up visits before completion");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate order completion",
                )
            })
    };

    let open_checklist_count_fut = async {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT COUNT(*)
               FROM workflow_checklist_items
               WHERE scope_type = 'order'
                 AND order_id = $1
                 AND is_completed = false"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, order_id = %order_id, "count open order checklist items before completion");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate order completion",
            )
        })
    };

    let unsettled_service_count_fut = async {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT COUNT(*)
               FROM order_leistungen
               WHERE order_id = $1
                 AND status = 'planned'
                 -- Billed at 0 by the released final (waived): settled, no
                 -- approval by hand needed (verify2-A S3-10).
                 AND billing_waived_at IS NULL"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, order_id = %order_id, "count unsettled order services before completion");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate order completion",
            )
        })
    };

    let (followup, visits, open_checklist_count, unsettled_service_count) = tokio::try_join!(
        Box::pin(followup_fut),
        Box::pin(visits_fut),
        Box::pin(open_checklist_count_fut),
        Box::pin(unsettled_service_count_fut),
    )?;

    let Some(followup) = followup else {
        reasons.push("Follow-up state has not been prepared".to_string());
        return Ok(reasons);
    };

    let today = gmed_doc_engine::app_time::today();
    for spec in &FOLLOWUP_MILESTONE_SPECS {
        let value: String = followup.try_get(spec.status_column).unwrap_or_default();
        match value.as_str() {
            "completed" => {
                let planned_date = spec
                    .date_column
                    .and_then(|column| {
                        followup
                            .try_get::<Option<chrono::NaiveDate>, _>(column)
                            .ok()
                    })
                    .flatten();
                if let Some(block) =
                    followup_completion_block(&visits, spec.key, planned_date, today)
                {
                    reasons.push(block.reason(spec.label));
                }
            }
            "not_required" => {
                if let Some(visit) = open_followup_visit(&visits, spec.key) {
                    reasons.push(
                        FollowupCompletionBlock::OpenVisit {
                            appointment_id: visit.id,
                            date: visit.date,
                        }
                        .reason(spec.label),
                    );
                }
            }
            _ => reasons.push(format!(
                "{} must be completed or marked not required",
                spec.label
            )),
        }
    }
    let results_handoff_status: String = followup
        .try_get("results_handoff_status")
        .unwrap_or_default();
    if !matches!(
        results_handoff_status.as_str(),
        "completed" | "not_required"
    ) {
        reasons.push("Results handoff must be completed or marked not required".to_string());
    }

    if open_checklist_count > 0 {
        reasons.push(format!(
            "{open_checklist_count} workflow checklist item(s) are still open"
        ));
    }

    if unsettled_service_count > 0 {
        reasons.push(format!(
            "{unsettled_service_count} service item(s) are not approved or invoiced"
        ));
    }

    Ok(reasons)
}

pub(super) async fn load_order_billing_closure_batch(
    state: &AppState,
    order_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, Vec<String>>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT scope.id AS scope_id,
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = scope.id AND status = 'approved'
                   AND billing_waived_at IS NULL
                   -- Recorded as not billed to the patient (2026-12-01).
                   AND patient_billable) AS approved_uninvoiced,
               (SELECT COUNT(*) FROM invoices
                 WHERE order_id = scope.id AND status = 'draft') AS draft_invoices,
               COALESCE((
                   SELECT array_agg(
                              COALESCE(NULLIF(BTRIM(invoice_number), ''), id::text)
                              || '|' || status
                              ORDER BY created_at, id)
                   FROM invoices
                   WHERE order_id = scope.id
                     AND status IN ('sent', 'partially_paid', 'overdue')
               ), ARRAY[]::text[]) AS unpaid_invoices,
               EXISTS(
                   SELECT 1 FROM quotes
                   WHERE order_id = scope.id
                     AND status NOT IN ('rejected', 'expired', 'superseded')
               ) AS has_open_quote,
               (SELECT COUNT(*)
                  FROM concierge_services cs
                  LEFT JOIN appointments a ON a.id = cs.appointment_id
                  WHERE COALESCE(cs.order_id, a.order_id) = scope.id
                    AND cs.billing_status = 'ready'
                    AND cs.status <> 'cancelled'
                    AND cs.unit_price IS NOT NULL
                    AND cs.unit_price > 0
                    AND NOT EXISTS (
                        SELECT 1
                        FROM concierge_receipt_services crs
                        JOIN external_invoice_patient_invoice_allocations alloc
                          ON alloc.external_invoice_id = crs.external_invoice_id
                         AND alloc.reversed_at IS NULL
                        JOIN invoices inv ON inv.id = alloc.patient_invoice_id
                        WHERE crs.concierge_service_id = cs.id
                          AND inv.status <> 'cancelled'
                          AND NOT (inv.total_gross > 0 AND COALESCE(inv.credited_amount, 0) >= inv.total_gross)
                    )
                    AND NOT EXISTS (
                        SELECT 1
                        FROM invoice_concierge_service_lines link
                        JOIN invoices inv ON inv.id = link.invoice_id
                        WHERE link.concierge_service_id = cs.id
                          AND inv.status <> 'cancelled'
                          AND NOT (inv.total_gross > 0 AND COALESCE(inv.credited_amount, 0) >= inv.total_gross)
                    )) AS unbilled_concierge_services,
               overage.approved_unbilled,
               overage.approved_unpriced,
               overage.pending
           FROM unnest($1::uuid[]) scope(id)
           CROSS JOIN LATERAL (
               SELECT COUNT(*) FILTER (WHERE consumption.approval_status = 'approved'
                                         AND consumption.invoice_id IS NULL
                                         AND consumption.unit_price_net_snapshot > 0) AS approved_unbilled,
                      COUNT(*) FILTER (WHERE consumption.approval_status = 'approved'
                                         AND consumption.invoice_id IS NULL
                                         AND consumption.unit_price_net_snapshot <= 0) AS approved_unpriced,
                      COUNT(*) FILTER (WHERE consumption.approval_status = 'pending') AS pending
               FROM service_package_consumptions consumption
               JOIN patient_service_packages patient_package
                 ON patient_package.id = consumption.patient_service_package_id
               WHERE COALESCE(consumption.order_id, patient_package.order_id) = scope.id
                 AND consumption.overage_quantity > 0
           ) overage"#,
    )
    .bind(order_ids)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_count = order_ids.len(), "load order billing closure state");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order billing",
        )
    })?;
    Ok(rows
        .iter()
        .map(|row| (row.get("scope_id"), billing_closure_reasons_for_row(row)))
        .collect())
}

fn billing_closure_reasons_for_row(row: &sqlx::postgres::PgRow) -> Vec<String> {
    let approved_uninvoiced: i64 = row.try_get("approved_uninvoiced").unwrap_or(0);
    let draft_invoices: i64 = row.try_get("draft_invoices").unwrap_or(0);
    let unpaid_invoices: Vec<String> = row.try_get("unpaid_invoices").unwrap_or_default();
    let unbilled_concierge_services: i64 = row.try_get("unbilled_concierge_services").unwrap_or(0);
    let mut reasons =
        order_billing_closure_reasons(approved_uninvoiced, draft_invoices, &unpaid_invoices);
    if let Some(reason) = concierge_billing_closure_reason(unbilled_concierge_services) {
        reasons.push(reason);
    }
    reasons.extend(package_overage_closure_reasons(
        row.try_get("approved_unbilled").unwrap_or(0),
        row.try_get("approved_unpriced").unwrap_or(0),
        row.try_get("pending").unwrap_or(0),
        row.try_get("has_open_quote").unwrap_or(false),
    ));
    reasons
}

pub(super) fn package_overage_closure_reasons(
    approved_unbilled: i64,
    approved_unpriced: i64,
    pending: i64,
    has_open_quote: bool,
) -> Vec<String> {
    let mut reasons = Vec::new();
    if approved_unbilled > 0 {
        reasons.push(if has_open_quote {
            format!("{approved_unbilled} approved package overage(s) are not invoiced yet")
        } else {
            format!("{approved_unbilled} approved package overage(s) have no quote to bill them")
        });
    }
    if approved_unpriced > 0 {
        reasons.push(format!(
            "{approved_unpriced} approved package overage(s) have no price"
        ));
    }
    if pending > 0 {
        reasons.push(format!(
            "{pending} package overage(s) still await a decision"
        ));
    }
    reasons
}

pub(super) fn concierge_billing_closure_reason(unbilled_concierge_services: i64) -> Option<String> {
    (unbilled_concierge_services > 0).then(|| {
        format!("{unbilled_concierge_services} billable concierge service(s) are not invoiced yet")
    })
}

pub(super) fn order_billing_closure_reasons(
    approved_uninvoiced: i64,
    draft_invoices: i64,
    unpaid_invoices: &[String],
) -> Vec<String> {
    let mut reasons = Vec::new();
    if approved_uninvoiced > 0 {
        reasons.push(format!(
            "{approved_uninvoiced} approved service item(s) are not invoiced yet"
        ));
    }
    if draft_invoices > 0 {
        reasons.push(format!(
            "{draft_invoices} draft patient invoice(s) are not issued yet"
        ));
    }
    for invoice in unpaid_invoices {
        let (number, status) = invoice.rsplit_once('|').unwrap_or((invoice.as_str(), ""));
        reasons.push(format!(
            "Patient invoice {number} is not paid yet ({status})"
        ));
    }
    reasons
}

pub(super) struct OrderLifecycleGate {
    pub(super) blocked: bool,
    pub(super) reasons: Vec<String>,
}

pub(super) struct PreloadedOrderLifecycle<'a> {
    pub(super) process_gates: &'a OrderProcessReadiness,
    pub(super) planning: &'a OrderPlanningReadiness,
    pub(super) execution: &'a OrderExecutionReadiness,
    pub(super) followup: &'a OrderFollowupReadiness,
    pub(super) history: Vec<serde_json::Value>,
    pub(super) status_history: Vec<serde_json::Value>,
}

struct PreloadedPhaseReadiness<'a> {
    planning: &'a OrderPlanningReadiness,
    execution: &'a OrderExecutionReadiness,
    followup: &'a OrderFollowupReadiness,
}

pub(super) async fn load_order_transition_gate(
    state: &AppState,
    order_id: Uuid,
    current_phase: &str,
    process_gates: &OrderProcessReadiness,
) -> Result<OrderLifecycleGate, axum::response::Response> {
    load_order_transition_gate_with_preloaded(state, order_id, current_phase, process_gates, None)
        .await
}

async fn load_order_transition_gate_with_preloaded(
    state: &AppState,
    order_id: Uuid,
    current_phase: &str,
    process_gates: &OrderProcessReadiness,
    preloaded: Option<PreloadedPhaseReadiness<'_>>,
) -> Result<OrderLifecycleGate, axum::response::Response> {
    let mut reasons = Vec::new();

    match next_order_phase(current_phase) {
        Some("execution") => {
            if !process_gates.execution_ready {
                reasons.extend(process_gates.blocking_reasons.clone());
            }
            if process_gates.estimate_outdated {
                reasons.push(ESTIMATE_OUTDATED_REASON.to_string());
            }
            if let Some(preloaded) = preloaded {
                if !preloaded.planning.planning_ready {
                    reasons.extend(preloaded.planning.blocking_reasons.clone());
                }
            } else {
                let planning = load_order_planning_readiness(state, order_id).await?;
                if !planning.planning_ready {
                    reasons.extend(planning.blocking_reasons);
                }
            }
        }
        Some("closure") => {
            if process_gates
                .blocking_reasons
                .iter()
                .any(|reason| reason == SIGNATURE_RESET_REASON)
            {
                reasons.push(SIGNATURE_RESET_REASON.to_string());
            }
            if let Some(preloaded) = preloaded {
                if !preloaded.execution.closure_ready {
                    reasons.extend(preloaded.execution.blocking_reasons.clone());
                }
            } else {
                let execution = load_order_execution_readiness(state, order_id).await?;
                if !execution.closure_ready {
                    reasons.extend(execution.blocking_reasons);
                }
            }
        }
        Some("followup") => {
            if process_gates
                .blocking_reasons
                .iter()
                .any(|reason| reason == SIGNATURE_RESET_REASON)
            {
                reasons.push(SIGNATURE_RESET_REASON.to_string());
            }
            if let Some(preloaded) = preloaded {
                if !preloaded.followup.followup_ready {
                    reasons.extend(preloaded.followup.blocking_reasons.clone());
                }
            } else {
                let followup = load_order_followup_readiness(state, order_id).await?;
                if !followup.followup_ready {
                    reasons.extend(followup.blocking_reasons);
                }
            }
        }
        _ => {}
    }

    Ok(OrderLifecycleGate {
        blocked: !reasons.is_empty(),
        reasons,
    })
}

pub(super) async fn load_order_lifecycle(
    state: &AppState,
    order_id: Uuid,
    current_phase: &str,
    current_status: &str,
    created_at: chrono::DateTime<chrono::Utc>,
    preloaded: PreloadedOrderLifecycle<'_>,
) -> Result<serde_json::Value, axum::response::Response> {
    let PreloadedOrderLifecycle {
        process_gates,
        planning,
        execution,
        followup,
        mut history,
        status_history,
    } = preloaded;
    if history.is_empty() {
        history.push(serde_json::json!({
            "from_stage": serde_json::Value::Null,
            "to_stage": current_phase,
            "transition_kind": "created",
            "note": serde_json::Value::Null,
            "metadata": {},
            "changed_by": serde_json::Value::Null,
            "created_at": created_at.to_rfc3339(),
        }));
    }

    let next_phase = next_order_phase(current_phase);
    let mut transition_gate = load_order_transition_gate_with_preloaded(
        state,
        order_id,
        current_phase,
        process_gates,
        Some(PreloadedPhaseReadiness {
            planning,
            execution,
            followup,
        }),
    )
    .await?;
    if current_status != "active" && next_phase.is_some() {
        transition_gate.blocked = true;
        transition_gate.reasons.insert(
            0,
            format!("Order status must be active (currently {current_status})"),
        );
    }

    let allowed_transitions = next_phase
        .map(|phase| {
            vec![serde_json::json!({
                "phase": phase,
                "blocked": transition_gate.blocked,
                "reasons": transition_gate.reasons,
            })]
        })
        .unwrap_or_default();

    let mut status_transitions = Vec::new();
    for status in allowed_order_statuses(current_status) {
        let mut reasons = Vec::new();
        if *status == "completed" {
            if current_phase != "followup" {
                reasons.push("Order must reach the follow-up phase before completion".to_string());
            } else {
                reasons
                    .extend(load_order_completion_blockers(state, order_id, process_gates).await?);
            }
        }
        status_transitions.push(serde_json::json!({
            "status": status,
            "blocked": !reasons.is_empty(),
            "reasons": reasons,
        }));
    }

    Ok(serde_json::json!({
        "current_stage": current_phase,
        "stage_entered_at": gmed_server_core::workflow_lifecycle::stage_entered_at(&history, current_phase)
            .or_else(|| Some(created_at.to_rfc3339())),
        "next_stage": next_phase,
        "allowed_transitions": allowed_transitions,
        "allowed_status_transitions": status_transitions,
        "history": history,
        "status_history": status_history,
    }))
}

pub(super) async fn load_order_status_history(
    state: &AppState,
    order_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT log.context ->> 'from_status' AS from_status,
                  COALESCE(log.context ->> 'status', 'cancelled') AS status,
                  CASE log.action
                      WHEN 'update_order_status' THEN log.context ->> 'note'
                      WHEN 'cancel_order' THEN log.context ->> 'reason'
                  END AS note,
                  log.action = 'terminate_order_for_contract' AS contract_terminated,
                  log.user_id AS changed_by,
                  actor.name AS changed_by_name,
                  log.created_at
           FROM audit_log log
           LEFT JOIN users actor ON actor.id = log.user_id
           WHERE log.entity_type = 'order'
             AND log.entity_id = $1
             AND log.action IN (
                 'update_order_status', 'cancel_order', 'terminate_order_for_contract'
             )
           ORDER BY log.created_at DESC
           LIMIT 50"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "load order status history");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order lifecycle",
        )
    })?;
    Ok(rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "from_status": row.try_get::<Option<String>, _>("from_status").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
                "contract_terminated": row.try_get::<bool, _>("contract_terminated").unwrap_or(false),
                "changed_by": row.try_get::<Option<Uuid>, _>("changed_by").unwrap_or_default(),
                "changed_by_name": row.try_get::<Option<String>, _>("changed_by_name").unwrap_or_default(),
                "created_at": row
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default(),
            })
        })
        .collect())
}

pub(super) fn lifecycle_gate_err(phase: &str, reasons: &[String]) -> axum::response::Response {
    let mut body = serde_json::json!({
        "error": StatusCode::UNPROCESSABLE_ENTITY
            .canonical_reason()
            .unwrap_or("error"),
        "message": format!("Order cannot move to {phase} yet"),
        "blocking_reasons": reasons,
    });
    if reasons
        .iter()
        .any(|reason| reason == ESTIMATE_OUTDATED_REASON)
    {
        body["code"] = serde_json::json!(ESTIMATE_OUTDATED_CODE);
    }
    (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response()
}

pub const ESTIMATE_OUTDATED_REASON: &str =
    "The signed cost estimate no longer matches the order; a new estimate must be signed";

pub(super) const ESTIMATE_OUTDATED_CODE: &str = "estimate_outdated";

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn estimate_outdated_includes_order_line(
    is_cancelled: bool,
    is_basket_item: bool,
    added_keeping_signature: bool,
    is_invoiced: bool,
    referenced_by_quote: bool,
) -> bool {
    !is_cancelled
        && !is_basket_item
        && (!added_keeping_signature || referenced_by_quote)
        && (!is_invoiced || referenced_by_quote)
}

pub(super) async fn load_estimate_outdated(
    state: &AppState,
    order_id: Uuid,
    open_quote: bool,
) -> Result<Option<serde_json::Value>, axum::response::Response> {
    sqlx::query_scalar::<_, serde_json::Value>(
        r#"WITH current_quote AS (
               SELECT q.id, q.quote_number, q.status, q.total_gross, q.line_items
               FROM quotes q
               WHERE q.order_id = $1 AND q.status <> 'superseded'
               ORDER BY q.created_at DESC, q.id DESC
               LIMIT 1
           ), quoted AS (
               SELECT ROUND(CASE WHEN line.value ->> 'quantity' ~ '^-?[0-9]+(\.[0-9]+)?$'
                                 THEN (line.value ->> 'quantity')::numeric END, 4) AS quantity,
                      ROUND(CASE WHEN line.value ->> 'unit_price' ~ '^-?[0-9]+(\.[0-9]+)?$'
                                 THEN (line.value ->> 'unit_price')::numeric END, 2) AS unit_price,
                      ROUND(CASE WHEN line.value ->> 'vat_rate' IS NULL THEN 0
                                 WHEN line.value ->> 'vat_rate' ~ '^-?[0-9]+(\.[0-9]+)?$'
                                 THEN (line.value ->> 'vat_rate')::numeric END, 2) AS vat_rate,
                      -- A changed discount counts like a changed price (owner 2026-11-18).
                      ROUND(CASE WHEN line.value ->> 'discount_percent' ~ '^[0-9]+([.][0-9]+)?$'
                                 THEN (line.value ->> 'discount_percent')::numeric
                                 ELSE 0 END, 2) AS discount,
                      line.value ->> 'source_order_leistung_id' AS source_id
               FROM current_quote q
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(q.line_items) = 'array' THEN q.line_items
                        ELSE '[]'::jsonb END) AS line(value)
           ), order_lines AS (
               SELECT ROUND(s.quantity::numeric, 4) AS quantity,
                      ROUND(s.unit_price_snapshot::numeric, 2) AS unit_price,
                      ROUND(CASE WHEN s.is_cost_passthrough THEN 0 ELSE s.vat_rate_snapshot END::numeric, 2) AS vat_rate,
                      ROUND(s.discount_percent::numeric, 2) AS discount
               FROM order_leistungen s
               WHERE s.order_id = $1
                 AND s.status <> 'cancelled'
                 -- Basket items are delivered actuals billed at the end, not
                 -- terms the client signed (client 2026-12-01): they never
                 -- make the accepted estimate outdated.
                 AND s.basket_added_at IS NULL
                 -- Services added with «Добавить без сброса подписи» on a signed
                 -- order in execution/closure stay out of `estimate_outdated`
                 -- until a newer quote includes them (QA 2026-12-08, T1-11).
                 AND (s.added_keeping_signature_at IS NULL
                      OR s.id::text IN (SELECT source_id FROM quoted
                                        WHERE source_id IS NOT NULL))
                 AND (s.status <> 'invoiced'
                      OR s.id::text IN (SELECT source_id FROM quoted
                                        WHERE source_id IS NOT NULL))
           ), all_lines AS (
               SELECT unit_price, vat_rate, discount, COALESCE(quantity, 0) AS order_quantity,
                      0::numeric AS quoted_quantity
               FROM order_lines
               UNION ALL
               SELECT unit_price, vat_rate, discount, 0::numeric, COALESCE(quantity, 0)
               FROM quoted
           ), money_buckets AS (
               SELECT unit_price, SUM(order_quantity) AS order_quantity,
                      SUM(quoted_quantity) AS quoted_quantity
               FROM all_lines
               GROUP BY unit_price, vat_rate, discount
           ), price_buckets AS (
               SELECT unit_price, SUM(order_quantity) AS order_quantity,
                      SUM(quoted_quantity) AS quoted_quantity
               FROM all_lines
               GROUP BY unit_price, discount
           ), estimate AS (
               SELECT COALESCE(
                          (SELECT original.created_at FROM documents original
                           WHERE original.id = d.replaces_document_id
                             AND d.ursprung IN ('paper_signature', 'electronic_signature')),
                          d.created_at) AS generated_at
               FROM documents d
               WHERE d.order_id = $1
                 AND d.generated_template_id = 'order_cost_estimate'
                 AND d.status = 'active'
                 AND d.file_deleted_at IS NULL
               ORDER BY d.created_at DESC, d.id DESC
               LIMIT 1
           ), checks AS (
               SELECT
                   EXISTS (
                       SELECT 1 FROM money_buckets b
                       WHERE CASE WHEN b.unit_price IS NULL
                                      THEN b.order_quantity <> b.quoted_quantity
                                  WHEN b.unit_price >= 0
                                      THEN b.order_quantity > b.quoted_quantity
                                  ELSE b.order_quantity < b.quoted_quantity END)
                       AS money_changed,
                   EXISTS (
                       SELECT 1 FROM price_buckets b
                       WHERE CASE WHEN b.unit_price IS NULL
                                      THEN b.order_quantity <> b.quoted_quantity
                                  WHEN b.unit_price >= 0
                                      THEN b.order_quantity > b.quoted_quantity
                                  ELSE b.order_quantity < b.quoted_quantity END)
                       AS lines_changed,
                   EXISTS (
                       SELECT 1 FROM estimate e JOIN orders po ON po.id = $1
                       WHERE po.prepayment_terms_changed_at > e.generated_at)
                       AS prepayment_changed,
                   EXISTS (
                       SELECT 1 FROM estimate e JOIN orders po ON po.id = $1
                       WHERE po.contracting_party_changed_at > e.generated_at)
                       AS party_changed
           )
           SELECT jsonb_build_object(
                      'quote_id', q.id,
                      'quote_number', q.quote_number,
                      'quote_total_gross', q.total_gross::text,
                      'order_total_gross', COALESCE(order_service_total_gross(o.id), o.total_estimated)::text,
                      'reasons', to_jsonb(array_remove(ARRAY[
                          CASE WHEN c.lines_changed THEN 'lines'
                               WHEN c.money_changed THEN 'vat' END,
                          CASE WHEN c.prepayment_changed AND NOT $2 THEN 'prepayment' END,
                          CASE WHEN c.party_changed AND NOT $2 THEN 'contracting_party' END
                      ]::text[], NULL)))
           FROM current_quote q
           JOIN orders o ON o.id = $1
           CROSS JOIN checks c
           WHERE CASE WHEN $2
                      THEN q.status IN ('draft', 'sent') AND c.money_changed
                      ELSE q.status = 'accepted'
                           AND (c.money_changed OR c.prepayment_changed OR c.party_changed)
                 END"#,
    )
    .bind(order_id)
    .bind(open_quote)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %order_id, "load outdated estimate");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order process gates",
        )
    })
}

pub(super) async fn load_order_process_readiness(
    state: &AppState,
    order_id: Uuid,
    patient_id: Option<Uuid>,
) -> Result<OrderProcessReadiness, axum::response::Response> {
    let gate_row_fut = async {
        sqlx::query(
            r#"SELECT package_coverage_status,
                      package_coverage_note,
                      package_coverage_decided_by,
                      package_coverage_decided_at,
                      signed_patient,
                      signed_agency,
                      UPPER(currency) AS currency,
                      (client_signed_terms IS NOT NULL AND NOT signed_patient) AS signature_reset
               FROM orders
               WHERE id = $1"#,
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load order process gates");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order process gates",
            )
        })
    };

    let finance_row_fut = async {
        sqlx::query(
            r#"WITH order_currency AS (
                   SELECT COALESCE(
                       (SELECT UPPER(currency) FROM orders WHERE id = $2),
                       'EUR'
                   ) AS currency
               )
               SELECT COUNT(*) FILTER (
                          WHERE i.status = 'overdue'
                            AND i.total_gross - COALESCE(i.credited_amount, 0) > COALESCE(i.paid_amount, 0)
                                               + COALESCE(i.prepayment_applied_amount, 0)
                      ) AS overdue_invoice_count,
                      COALESCE(
                          SUM(
                              CASE
                                  WHEN i.status NOT IN ('draft', 'paid', 'cancelled')
                                   AND UPPER(i.currency) = oc.currency
                                  THEN GREATEST(
                                      i.total_gross
                                      - COALESCE(i.credited_amount, 0)
                                      - COALESCE(i.paid_amount, 0)
                                      - COALESCE(i.prepayment_applied_amount, 0),
                                      0
                                  )
                                  ELSE 0
                              END
                          ),
                          0
                      ) AS invoice_outstanding_balance,
                      COALESCE((
                          SELECT SUM(balance.released_remaining_receivable_gross)
                          FROM external_invoices external
                          JOIN external_invoice_receivable_balances balance
                            ON balance.external_invoice_id = external.id
                          WHERE external.patient_id = $1
                            AND UPPER(external.currency) = oc.currency
                      ), 0) AS external_receivable,
                      COUNT(*) FILTER (
                          WHERE i.order_id = $2
                            AND i.invoice_type = 'advance'
                            AND i.status NOT IN ('draft', 'cancelled')
                            AND (i.total_gross <= 0 OR COALESCE(i.credited_amount, 0) < i.total_gross)
                      ) AS advance_invoice_count,
                      COUNT(*) FILTER (
                          WHERE i.order_id = $2
                            AND i.invoice_type = 'advance'
                            AND i.status = 'paid'
                            AND COALESCE(i.paid_amount, 0) > 0
                            AND (i.total_gross <= 0 OR COALESCE(i.credited_amount, 0) < i.total_gross)
                      ) AS paid_advance_invoice_count
               FROM order_currency oc
               LEFT JOIN invoices i ON i.patient_id = $1
               GROUP BY oc.currency"#,
        )
        .bind(patient_id)
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = ?patient_id, order_id = %order_id, "load order finance gates");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order process gates",
            )
        })
    };

    let net_invoices_fut = async {
        match patient_id {
            Some(patient_id) => {
                gmed_mod_invoices::debt_management::load_net_open_invoices(state, patient_id)
                    .await
                    .map(Some)
                    .map_err(|e| {
                        tracing::error!(error = %e, %order_id, "load net open invoices");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load order process gates",
                        )
                    })
            }
            None => Ok(None),
        }
    };

    let payment_tracking_fut = async {
        sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT jsonb_build_object('status',payment_status,'required_amount',required_amount::text,'received_amount',received_amount::text,'remaining_amount',remaining_amount::text,'currency',currency,'due_at',prepayment_due_at) FROM order_payment_tracking WHERE order_id=$1",
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map(|value| value.unwrap_or(serde_json::Value::Null))
        .map_err(|error| {
            tracing::error!(%error, "load order payment tracking");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load payment tracking",
            )
        })
    };

    let (
        gate_row,
        finance_row,
        net_invoices,
        payment_tracking,
        estimate_outdated_opt,
        open_estimate_outdated_opt,
    ) = tokio::try_join!(
        Box::pin(gate_row_fut),
        Box::pin(finance_row_fut),
        Box::pin(net_invoices_fut),
        Box::pin(payment_tracking_fut),
        Box::pin(load_estimate_outdated(state, order_id, false)),
        Box::pin(load_estimate_outdated(state, order_id, true)),
    )?;

    let Some(gate_row) = gate_row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };
    let order_currency = gate_row
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());

    let package_coverage_status: String = gate_row
        .try_get("package_coverage_status")
        .unwrap_or_else(|_| "unknown".to_string());
    let package_coverage_note: Option<String> = gate_row
        .try_get("package_coverage_note")
        .unwrap_or_default();
    let package_coverage_decided_by: Option<Uuid> = gate_row
        .try_get("package_coverage_decided_by")
        .unwrap_or_default();
    let package_coverage_decided_at: Option<chrono::DateTime<chrono::Utc>> = gate_row
        .try_get("package_coverage_decided_at")
        .unwrap_or_default();
    let signed_patient: bool = gate_row.try_get("signed_patient").unwrap_or(false);
    let signed_agency: bool = gate_row.try_get("signed_agency").unwrap_or(false);
    let signature_reset: bool = gate_row.try_get("signature_reset").unwrap_or(false);
    let overdue_invoice_count: i64 = finance_row
        .try_get("overdue_invoice_count")
        .unwrap_or_default();
    let invoice_outstanding_balance: rust_decimal::Decimal = finance_row
        .try_get("invoice_outstanding_balance")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let external_receivable: rust_decimal::Decimal = finance_row
        .try_get("external_receivable")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let advance_invoice_count: i64 = finance_row
        .try_get("advance_invoice_count")
        .unwrap_or_default();
    let paid_advance_invoice_count: i64 = finance_row
        .try_get("paid_advance_invoice_count")
        .unwrap_or_default();

    let (overdue_invoice_count, outstanding_balance) = match net_invoices {
        Some(net_invoices) => {
            let (overdue, open) = gmed_mod_invoices::debt_management::net_debt_figures_for_currency(
                net_invoices.iter(),
                &order_currency,
            );
            (overdue, open + external_receivable)
        }
        None => (
            overdue_invoice_count,
            invoice_outstanding_balance + external_receivable,
        ),
    };
    let debt_management = gmed_mod_invoices::debt_management::load_order_debt_management_state(
        state,
        order_id,
        overdue_invoice_count,
        outstanding_balance,
    )
    .await?;
    let debt_hold = debt_management.blocking;
    let contract_gate_ready =
        package_coverage_status == "covered" || (signed_patient && signed_agency);
    let payment_gate_required = package_coverage_status != "covered" && advance_invoice_count > 0;
    let payment_gate_ready =
        !payment_gate_required || paid_advance_invoice_count == advance_invoice_count;

    let mut blocking_reasons = Vec::new();
    if let Some(reason) = debt_management.blocking_reason.clone() {
        blocking_reasons.push(reason);
    }
    if !contract_gate_ready {
        blocking_reasons.push(if signature_reset {
            SIGNATURE_RESET_REASON.to_string()
        } else {
            "Order signatures are still incomplete".to_string()
        });
    }

    let has_estimate_outdated = estimate_outdated_opt.is_some();
    let estimate_outdated = estimate_outdated_opt.unwrap_or(serde_json::Value::Null);
    let open_estimate_outdated = open_estimate_outdated_opt.unwrap_or(serde_json::Value::Null);
    let execution_ready = blocking_reasons.is_empty();

    Ok(OrderProcessReadiness {
        execution_ready,
        blocking_reasons: blocking_reasons.clone(),
        estimate_outdated: has_estimate_outdated,
        payload: serde_json::json!({
            "execution_ready": execution_ready,
            "debt_hold": debt_hold,
            "overdue_invoice_count": overdue_invoice_count,
            "outstanding_balance": outstanding_balance.round_cents().normalize().to_string(),
            "debt_management": debt_management.payload,
            "package_coverage_status": package_coverage_status,
            "package_coverage_note": package_coverage_note,
            "package_coverage_decided_by": package_coverage_decided_by,
            "package_coverage_decided_at": package_coverage_decided_at.map(|value| value.to_rfc3339()),
            "contract_gate_ready": contract_gate_ready,
            "signed_patient": signed_patient,
            "signed_agency": signed_agency,
            "payment_tracking": payment_tracking,
            "payment_gate_required": payment_gate_required,
            "payment_gate_ready": payment_gate_ready,
            "advance_invoice_count": advance_invoice_count,
            "paid_advance_invoice_count": paid_advance_invoice_count,
            "blocking_reasons": blocking_reasons,
            "estimate_outdated": estimate_outdated,
            "open_estimate_outdated": open_estimate_outdated,
        }),
    })
}
