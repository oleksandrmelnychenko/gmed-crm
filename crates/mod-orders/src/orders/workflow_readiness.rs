use super::*;

pub(super) async fn ensure_order_planning_preparation_state(
    state: &AppState,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    let created = sqlx::query(
        r#"INSERT INTO order_planning_preparation (order_id)
           VALUES ($1)
           ON CONFLICT (order_id) DO NOTHING"#,
    )
    .bind(order_id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "ensure order planning state");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order planning state",
        )
    })?
    .rows_affected()
        == 1;
    if created {
        let source_lead = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT source_lead_id FROM orders WHERE id = $1",
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .flatten();
        if let Some(lead_id) = source_lead
            && let Err(error) = carry_lead_needs_into_order_planning(state, order_id, lead_id).await
        {
            tracing::warn!(%error, %order_id, %lead_id, "carry lead needs into new planning row");
        }
    }

    Ok(())
}

pub(super) async fn load_order_planning_readiness(
    state: &AppState,
    order_id: Uuid,
) -> Result<OrderPlanningReadiness, axum::response::Response> {
    let planning_row_fut = async {
        ensure_order_planning_preparation_state(state, order_id).await?;
        sqlx::query(
            r#"SELECT opp.treatment_plan_status,
                      opp.treatment_plan_note,
                      opp.medical_required,
                      opp.non_medical_required,
                      opp.interpreter_required,
                      opp.preparation_documents_status,
                      opp.interpreter_briefing_status,
                      opp.plan_finalized_at,
                      opp.plan_finalized_by,
                      finalized_by_user.name AS plan_finalized_by_name,
                      opp.treatment_plan_status_updated_at,
                      opp.treatment_plan_status_updated_by,
                      status_by_user.name AS treatment_plan_status_updated_by_name,
                      opp.preparation_documents_sent_at,
                      opp.preparation_documents_sent_by,
                      prep_docs_user.name AS preparation_documents_sent_by_name,
                      opp.interpreter_briefed_at,
                      opp.interpreter_briefed_by,
                      briefed_by_user.name AS interpreter_briefed_by_name
               FROM order_planning_preparation opp
               LEFT JOIN users finalized_by_user ON finalized_by_user.id = opp.plan_finalized_by
               LEFT JOIN users status_by_user ON status_by_user.id = opp.treatment_plan_status_updated_by
               LEFT JOIN users prep_docs_user ON prep_docs_user.id = opp.preparation_documents_sent_by
               LEFT JOIN users briefed_by_user ON briefed_by_user.id = opp.interpreter_briefed_by
               WHERE opp.order_id = $1"#,
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load order planning state");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order planning state",
            )
        })
    };

    let appointment_counts_fut = async {
        sqlx::query(
            r#"SELECT
                    COUNT(*) FILTER (
                        WHERE appointment_type = 'medical'
                          AND status <> 'cancelled'
                    ) AS medical_total,
                    COUNT(*) FILTER (
                        WHERE appointment_type = 'medical'
                          AND status IN ('confirmed', 'in_progress', 'completed')
                    ) AS medical_confirmed,
                    COUNT(*) FILTER (
                        WHERE appointment_type = 'non_medical'
                          AND status <> 'cancelled'
                    ) AS non_medical_total,
                    COUNT(*) FILTER (
                        WHERE appointment_type = 'non_medical'
                          AND status IN ('confirmed', 'in_progress', 'completed')
                    ) AS non_medical_confirmed,
                    COUNT(*) FILTER (
                        WHERE interpreter_id IS NOT NULL
                          AND interpreter_response IS DISTINCT FROM 'declined'
                          AND status <> 'cancelled'
                    ) AS interpreter_assigned,
                    COUNT(*) FILTER (
                        WHERE interpreter_id IS NOT NULL
                          AND interpreter_response = 'accepted'
                          AND status <> 'cancelled'
                    ) AS interpreter_confirmed,
                    -- Every open medical visit where interpreter_needed is not
                    -- explicitly disabled, plus every open non-medical visit with
                    -- interpreter_needed = true, needs its own interpreter; a
                    -- declined booking counts as missing (planning stage 5).
                    COUNT(*) FILTER (
                        WHERE status NOT IN ('cancelled', 'completed')
                          AND (
                              (appointment_type = 'medical' AND COALESCE(interpreter_needed, true))
                              OR (appointment_type = 'non_medical' AND interpreter_needed IS TRUE)
                          )
                    ) AS interpreter_needed,
                    COUNT(*) FILTER (
                        WHERE status NOT IN ('cancelled', 'completed')
                          AND (
                              (appointment_type = 'medical' AND COALESCE(interpreter_needed, true))
                              OR (appointment_type = 'non_medical' AND interpreter_needed IS TRUE)
                          )
                          AND (interpreter_id IS NULL OR interpreter_response = 'declined')
                    ) AS interpreter_missing,
                    COUNT(*) FILTER (
                        WHERE status NOT IN ('cancelled', 'completed')
                          AND (
                              (appointment_type = 'medical' AND COALESCE(interpreter_needed, true))
                              OR (appointment_type = 'non_medical' AND interpreter_needed IS TRUE)
                          )
                          AND interpreter_id IS NOT NULL
                          AND interpreter_response IS DISTINCT FROM 'accepted'
                          AND interpreter_response IS DISTINCT FROM 'declined'
                    ) AS interpreter_unconfirmed,
                    -- Track the latest create, edit or cancellation of any visit
                    -- or linked concierge service so «План для пациента» detects
                    -- reschedules, edits, cancellations and concierge additions.
                    -- Showing the plan to the patient is no change of a visit: a
                    -- row whose last write was its release counts with the
                    -- change before it, logged by the release (QA T2-08). Without
                    -- such a log (older releases, a release inside an edit) the
                    -- write counts as a change.
                    GREATEST(
                        MAX(GREATEST(
                            created_at,
                            CASE
                                WHEN updated_at IS NOT DISTINCT FROM portal_released_at THEN COALESCE(
                                    (SELECT MAX((log.context ->> 'previous_updated_at')::timestamptz)
                                     FROM audit_log log
                                     WHERE log.entity_type = 'appointment'
                                       AND log.entity_id = appointments.id
                                       AND log.action = 'release_appointment_to_portal'),
                                    updated_at
                                )
                                ELSE updated_at
                            END
                        )),
                        (SELECT MAX(GREATEST(created_at, updated_at))
                         FROM concierge_services
                         WHERE order_id = $1)
                    ) AS appointments_last_added_at
               FROM appointments
               WHERE order_id = $1"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load order planning appointment counts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order planning state",
            )
        })
    };
    let linked_services_fut = async {
        sqlx::query_as::<_, (i64, i64)>(
            r#"SELECT
                    COUNT(*) FILTER (WHERE status <> 'cancelled'),
                    COUNT(*) FILTER (WHERE status IN ('confirmed', 'in_service', 'completed'))
               FROM concierge_services
               WHERE order_id = $1
                 AND appointment_id IS NULL"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load order linked concierge services");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order planning state",
            )
        })
    };
    let appointment_linked_services_fut = async {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT COUNT(DISTINCT cs.appointment_id)
               FROM concierge_services cs
               JOIN appointments a ON a.id = cs.appointment_id
               WHERE a.order_id = $1
                 AND a.appointment_type = 'non_medical'
                 AND a.status = 'planned'
                 AND cs.status IN ('confirmed', 'in_service', 'completed')"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load appointment-linked confirmed concierge services");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order planning state",
            )
        })
    };
    let (
        planning_row,
        appointment_counts,
        (linked_services_total, linked_services_confirmed),
        appointment_linked_services_confirmed,
    ) = tokio::try_join!(
        Box::pin(planning_row_fut),
        Box::pin(appointment_counts_fut),
        Box::pin(linked_services_fut),
        Box::pin(appointment_linked_services_fut),
    )?;

    let Some(planning_row) = planning_row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };

    let treatment_plan_status: String = planning_row
        .try_get("treatment_plan_status")
        .unwrap_or_else(|_| "draft".to_string());
    let treatment_plan_note: Option<String> = planning_row
        .try_get("treatment_plan_note")
        .unwrap_or_default();
    let medical_required: bool = planning_row.try_get("medical_required").unwrap_or(true);
    let non_medical_required: bool = planning_row
        .try_get("non_medical_required")
        .unwrap_or(false);
    let interpreter_required: bool = planning_row
        .try_get("interpreter_required")
        .unwrap_or(false);
    let preparation_documents_status: String = planning_row
        .try_get("preparation_documents_status")
        .unwrap_or_else(|_| "pending".to_string());
    let interpreter_briefing_status: String = planning_row
        .try_get("interpreter_briefing_status")
        .unwrap_or_else(|_| "not_needed".to_string());
    let plan_finalized_at: Option<chrono::DateTime<chrono::Utc>> = planning_row
        .try_get("plan_finalized_at")
        .unwrap_or_default();
    let plan_finalized_by: Option<Uuid> = planning_row
        .try_get("plan_finalized_by")
        .unwrap_or_default();
    let plan_finalized_by_name: Option<String> = planning_row
        .try_get("plan_finalized_by_name")
        .unwrap_or_default();
    let treatment_plan_status_updated_at: Option<chrono::DateTime<chrono::Utc>> = planning_row
        .try_get("treatment_plan_status_updated_at")
        .unwrap_or_default();
    let treatment_plan_status_updated_by: Option<Uuid> = planning_row
        .try_get("treatment_plan_status_updated_by")
        .unwrap_or_default();
    let treatment_plan_status_updated_by_name: Option<String> = planning_row
        .try_get("treatment_plan_status_updated_by_name")
        .unwrap_or_default();
    let preparation_documents_sent_at: Option<chrono::DateTime<chrono::Utc>> = planning_row
        .try_get("preparation_documents_sent_at")
        .unwrap_or_default();
    let preparation_documents_sent_by: Option<Uuid> = planning_row
        .try_get("preparation_documents_sent_by")
        .unwrap_or_default();
    let preparation_documents_sent_by_name: Option<String> = planning_row
        .try_get("preparation_documents_sent_by_name")
        .unwrap_or_default();
    let interpreter_briefed_at: Option<chrono::DateTime<chrono::Utc>> = planning_row
        .try_get("interpreter_briefed_at")
        .unwrap_or_default();
    let interpreter_briefed_by: Option<Uuid> = planning_row
        .try_get("interpreter_briefed_by")
        .unwrap_or_default();
    let interpreter_briefed_by_name: Option<String> = planning_row
        .try_get("interpreter_briefed_by_name")
        .unwrap_or_default();
    let appointments_last_added_at: Option<chrono::DateTime<chrono::Utc>> = appointment_counts
        .try_get("appointments_last_added_at")
        .unwrap_or_default();

    let medical_total: i64 = appointment_counts
        .try_get("medical_total")
        .unwrap_or_default();
    let medical_confirmed: i64 = appointment_counts
        .try_get("medical_confirmed")
        .unwrap_or_default();
    let non_medical_total: i64 = appointment_counts
        .try_get::<i64, _>("non_medical_total")
        .unwrap_or_default()
        + linked_services_total;
    let non_medical_confirmed: i64 = appointment_counts
        .try_get::<i64, _>("non_medical_confirmed")
        .unwrap_or_default()
        + linked_services_confirmed
        + appointment_linked_services_confirmed;
    let interpreter_assigned: i64 = appointment_counts
        .try_get("interpreter_assigned")
        .unwrap_or_default();
    let interpreter_confirmed: i64 = appointment_counts
        .try_get("interpreter_confirmed")
        .unwrap_or_default();

    let treatment_plan_ready = treatment_plan_status == "finalized";
    let medical_bookings_ready = !medical_required || medical_confirmed > 0;
    let non_medical_bookings_ready = !non_medical_required || non_medical_confirmed > 0;
    let interpreter_needed: i64 = appointment_counts
        .try_get("interpreter_needed")
        .unwrap_or_default();
    let interpreter_missing: i64 = appointment_counts
        .try_get("interpreter_missing")
        .unwrap_or_default();
    let interpreter_unconfirmed: i64 = appointment_counts
        .try_get("interpreter_unconfirmed")
        .unwrap_or_default();

    let interpreter_assignment_ready = !interpreter_required
        || if interpreter_needed > 0 {
            interpreter_missing == 0
        } else {
            medical_total > 0 || interpreter_assigned > 0
        };
    let interpreter_confirmation_ready = !interpreter_required
        || if interpreter_needed > 0 {
            interpreter_missing == 0 && interpreter_unconfirmed == 0
        } else {
            medical_total > 0 || interpreter_confirmed > 0
        };
    let interpreter_briefing_ready =
        !interpreter_required || interpreter_briefing_status == "completed";
    let preparation_documents_ready = preparation_documents_status != "pending";

    let blocking_reasons = build_planning_blocking_reasons(
        medical_bookings_ready,
        non_medical_bookings_ready,
        treatment_plan_ready,
        interpreter_required,
        interpreter_assignment_ready,
        interpreter_confirmation_ready,
        preparation_documents_ready,
        interpreter_briefing_ready,
    );

    let planning_ready = blocking_reasons.is_empty();

    Ok(OrderPlanningReadiness {
        planning_ready,
        blocking_reasons: blocking_reasons.clone(),
        requirements: OrderPlanningRequirements {
            medical_required,
            non_medical_required,
            interpreter_required,
        },
        payload: serde_json::json!({
            "planning_ready": planning_ready,
            "treatment_plan_status": treatment_plan_status,
            "treatment_plan_note": treatment_plan_note,
            "medical_required": medical_required,
            "non_medical_required": non_medical_required,
            "interpreter_required": interpreter_required,
            "preparation_documents_status": preparation_documents_status,
            "interpreter_briefing_status": interpreter_briefing_status,
            "treatment_plan_ready": treatment_plan_ready,
            "medical_bookings_ready": medical_bookings_ready,
            "medical_total": medical_total,
            "medical_confirmed": medical_confirmed,
            "non_medical_bookings_ready": non_medical_bookings_ready,
            "non_medical_total": non_medical_total,
            "non_medical_confirmed": non_medical_confirmed,
            "interpreter_assignment_ready": interpreter_assignment_ready,
            "interpreter_confirmation_ready": interpreter_confirmation_ready,
            "interpreter_assigned": interpreter_assigned,
            "interpreter_confirmed": interpreter_confirmed,
            "interpreter_needed": interpreter_needed,
            "interpreter_missing": interpreter_missing,
            "interpreter_unconfirmed": interpreter_unconfirmed,
            "interpreter_briefing_ready": interpreter_briefing_ready,
            "preparation_documents_ready": preparation_documents_ready,
            "plan_finalized_at": plan_finalized_at.map(|value| value.to_rfc3339()),
            "plan_finalized_by": plan_finalized_by,
            "plan_finalized_by_name": plan_finalized_by_name,
            "treatment_plan_status_updated_at": treatment_plan_status_updated_at.map(|value| value.to_rfc3339()),
            "treatment_plan_status_updated_by": treatment_plan_status_updated_by,
            "treatment_plan_status_updated_by_name": treatment_plan_status_updated_by_name,
            "appointments_last_added_at": appointments_last_added_at.map(|value| value.to_rfc3339()),
            "preparation_documents_sent_at": preparation_documents_sent_at.map(|value| value.to_rfc3339()),
            "preparation_documents_sent_by": preparation_documents_sent_by,
            "preparation_documents_sent_by_name": preparation_documents_sent_by_name,
            "interpreter_briefed_at": interpreter_briefed_at.map(|value| value.to_rfc3339()),
            "interpreter_briefed_by": interpreter_briefed_by,
            "interpreter_briefed_by_name": interpreter_briefed_by_name,
            "blocking_reasons": blocking_reasons,
        }),
    })
}

pub(super) async fn ensure_order_execution_flow_state(
    state: &AppState,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"INSERT INTO order_execution_flows (order_id)
           VALUES ($1)
           ON CONFLICT (order_id) DO NOTHING"#,
    )
    .bind(order_id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "ensure order execution flow");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order execution flow",
        )
    })?;

    Ok(())
}

pub(super) async fn ensure_order_followup_flow_state(
    state: &AppState,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"INSERT INTO order_followup_flows (order_id)
           VALUES ($1)
           ON CONFLICT (order_id) DO NOTHING"#,
    )
    .bind(order_id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "ensure order follow-up flow");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order follow-up flow",
        )
    })?;

    Ok(())
}

pub(super) fn pending_when_required(status: String, required: bool) -> String {
    if required && status == "not_required" {
        "pending".to_string()
    } else {
        status
    }
}

pub(super) struct RawOrderExecutionState {
    execution_row: sqlx::postgres::PgRow,
    evidence_row: sqlx::postgres::PgRow,
    delivered_leistungen: i64,
    concierge_completed: i64,
    concierge_open: i64,
    approved_interpreter_reports: i64,
    open_execution_checklist_count: i64,
    execution_documents: i64,
}

pub(super) async fn load_order_execution_state(
    state: &AppState,
    order_id: Uuid,
) -> Result<RawOrderExecutionState, axum::response::Response> {
    let execution_row_fut = async {
        ensure_order_execution_flow_state(state, order_id).await?;
        sqlx::query(
            r#"SELECT oef.arrival_status,
                      oef.medical_execution_status,
                      oef.non_medical_execution_status,
                      oef.interpreter_service_status,
                      oef.issue_status,
                      oef.deviation_note,
                      oef.execution_summary,
                      oef.arrival_recorded_at,
                      oef.medical_completed_at,
                      oef.non_medical_completed_at,
                      oef.interpreter_completed_at,
                      oef.issues_resolved_at,
                      COALESCE(opp.medical_required, true) AS medical_required,
                      COALESCE(opp.non_medical_required, false) AS non_medical_required,
                      COALESCE(opp.interpreter_required, false) AS interpreter_required
               FROM order_execution_flows oef
               LEFT JOIN order_planning_preparation opp ON opp.order_id = oef.order_id
               WHERE oef.order_id = $1"#,
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load order execution flow");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order execution flow",
            )
        })
    };

    let evidence_row_fut = async {
        sqlx::query(
            r#"SELECT
                    COUNT(*) FILTER (
                        WHERE appointment_type = 'medical'
                          AND status = 'completed'
                    ) AS medical_completed,
                    COUNT(*) FILTER (
                        WHERE appointment_type = 'medical'
                          AND status NOT IN ('completed', 'cancelled')
                    ) AS medical_open,
                    COUNT(*) FILTER (
                        WHERE appointment_type = 'non_medical'
                          AND status = 'completed'
                    ) AS non_medical_completed,
                    COUNT(*) FILTER (
                        WHERE appointment_type = 'non_medical'
                          AND status NOT IN ('completed', 'cancelled')
                    ) AS non_medical_open,
                    COUNT(*) FILTER (
                        WHERE interpreter_id IS NOT NULL
                          AND status = 'completed'
                    ) AS interpreter_completed,
                    COUNT(*) FILTER (
                        WHERE (interpreter_id IS NOT NULL OR interpreter_needed IS TRUE)
                          AND status NOT IN ('completed', 'cancelled')
                    ) AS interpreter_open,
                    COUNT(*) FILTER (
                        WHERE interpreter_id IS NOT NULL
                          AND interpreter_response = 'accepted'
                          AND status = 'completed'
                    ) AS interpreter_confirmed_completed
               FROM appointments
               WHERE order_id = $1"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load execution evidence");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order execution flow",
            )
        })
    };

    let delivered_leistungen_fut = async {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT COUNT(*)
               FROM order_leistungen
               WHERE order_id = $1
                 AND status IN ('delivered', 'approved', 'invoiced')"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load delivered leistungen");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order execution flow",
            )
        })
    };

    let concierge_counts_fut = async {
        let counts = sqlx::query(
            r#"SELECT
                    COUNT(*) FILTER (WHERE cs.status = 'completed') AS concierge_completed,
                    COUNT(*) FILTER (WHERE cs.status NOT IN ('completed', 'cancelled')) AS concierge_open
               FROM concierge_services cs
               LEFT JOIN appointments a ON a.id = cs.appointment_id
               WHERE COALESCE(cs.order_id, a.order_id) = $1"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await;
        Ok::<(i64, i64), axum::response::Response>(match counts {
            Ok(row) => (
                row.try_get("concierge_completed").unwrap_or_default(),
                row.try_get("concierge_open").unwrap_or_default(),
            ),
            Err(_) => (0, 0),
        })
    };

    let approved_interpreter_reports_fut = async {
        Ok::<i64, axum::response::Response>(
            sqlx::query_scalar::<_, i64>(
                r#"SELECT COUNT(*)
                   FROM interpreter_reports ir
                   JOIN appointments a ON a.id = ir.appointment_id
                   WHERE a.order_id = $1
                     AND ir.approval_status = 'approved'"#,
            )
            .bind(order_id)
            .fetch_one(&state.db)
            .await
            .unwrap_or_default(),
        )
    };

    let open_execution_checklist_count_fut = async {
        Ok::<i64, axum::response::Response>(
            sqlx::query_scalar::<_, i64>(
                r#"SELECT COUNT(*)
                   FROM workflow_checklist_items
                   WHERE order_id = $1
                     AND checklist_key = 'order_execution'
                     AND NOT is_completed"#,
            )
            .bind(order_id)
            .fetch_one(&state.db)
            .await
            .unwrap_or_default(),
        )
    };

    let execution_documents_fut = async {
        Ok::<i64, axum::response::Response>(
            sqlx::query_scalar::<_, i64>(
                r#"SELECT COUNT(*)
                   FROM documents
                   WHERE order_id = $1"#,
            )
            .bind(order_id)
            .fetch_one(&state.db)
            .await
            .unwrap_or_default(),
        )
    };

    let (
        execution_row,
        evidence_row,
        delivered_leistungen,
        (concierge_completed, concierge_open),
        approved_interpreter_reports,
        open_execution_checklist_count,
        execution_documents,
    ) = tokio::try_join!(
        Box::pin(execution_row_fut),
        Box::pin(evidence_row_fut),
        Box::pin(delivered_leistungen_fut),
        Box::pin(concierge_counts_fut),
        Box::pin(approved_interpreter_reports_fut),
        Box::pin(open_execution_checklist_count_fut),
        Box::pin(execution_documents_fut),
    )?;

    let Some(execution_row) = execution_row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };

    Ok(RawOrderExecutionState {
        execution_row,
        evidence_row,
        delivered_leistungen,
        concierge_completed,
        concierge_open,
        approved_interpreter_reports,
        open_execution_checklist_count,
        execution_documents,
    })
}

pub(super) async fn load_order_execution_readiness(
    state: &AppState,
    order_id: Uuid,
) -> Result<OrderExecutionReadiness, axum::response::Response> {
    let raw = load_order_execution_state(state, order_id).await?;
    let requirements = OrderPlanningRequirements {
        medical_required: raw
            .execution_row
            .try_get("medical_required")
            .unwrap_or(true),
        non_medical_required: raw
            .execution_row
            .try_get("non_medical_required")
            .unwrap_or(false),
        interpreter_required: raw
            .execution_row
            .try_get("interpreter_required")
            .unwrap_or(false),
    };
    Ok(build_order_execution_readiness(raw, requirements))
}

pub(super) fn build_order_execution_readiness(
    raw: RawOrderExecutionState,
    requirements: OrderPlanningRequirements,
) -> OrderExecutionReadiness {
    let RawOrderExecutionState {
        execution_row,
        evidence_row,
        delivered_leistungen,
        concierge_completed,
        concierge_open,
        approved_interpreter_reports,
        open_execution_checklist_count,
        execution_documents,
    } = raw;
    let OrderPlanningRequirements {
        medical_required,
        non_medical_required,
        interpreter_required,
    } = requirements;

    let arrival_status: String = execution_row
        .try_get("arrival_status")
        .unwrap_or_else(|_| "pending".to_string());
    let medical_execution_status: String = execution_row
        .try_get("medical_execution_status")
        .unwrap_or_else(|_| "pending".to_string());
    let non_medical_execution_status: String = execution_row
        .try_get("non_medical_execution_status")
        .unwrap_or_else(|_| "not_required".to_string());
    let interpreter_service_status: String = execution_row
        .try_get("interpreter_service_status")
        .unwrap_or_else(|_| "not_required".to_string());
    let issue_status: String = execution_row
        .try_get("issue_status")
        .unwrap_or_else(|_| "not_required".to_string());
    let deviation_note: Option<String> =
        execution_row.try_get("deviation_note").unwrap_or_default();
    let execution_summary: Option<String> = execution_row
        .try_get("execution_summary")
        .unwrap_or_default();
    let arrival_recorded_at: Option<chrono::DateTime<chrono::Utc>> = execution_row
        .try_get("arrival_recorded_at")
        .unwrap_or_default();
    let medical_completed_at: Option<chrono::DateTime<chrono::Utc>> = execution_row
        .try_get("medical_completed_at")
        .unwrap_or_default();
    let non_medical_completed_at: Option<chrono::DateTime<chrono::Utc>> = execution_row
        .try_get("non_medical_completed_at")
        .unwrap_or_default();
    let interpreter_completed_at: Option<chrono::DateTime<chrono::Utc>> = execution_row
        .try_get("interpreter_completed_at")
        .unwrap_or_default();
    let issues_resolved_at: Option<chrono::DateTime<chrono::Utc>> = execution_row
        .try_get("issues_resolved_at")
        .unwrap_or_default();
    let non_medical_execution_status =
        pending_when_required(non_medical_execution_status, non_medical_required);
    let interpreter_service_status =
        pending_when_required(interpreter_service_status, interpreter_required);

    let medical_completed: i64 = evidence_row
        .try_get("medical_completed")
        .unwrap_or_default();
    let medical_open: i64 = evidence_row.try_get("medical_open").unwrap_or_default();
    let non_medical_completed: i64 = evidence_row
        .try_get("non_medical_completed")
        .unwrap_or_default();
    let non_medical_open: i64 = evidence_row.try_get("non_medical_open").unwrap_or_default();
    let interpreter_completed: i64 = evidence_row
        .try_get("interpreter_completed")
        .unwrap_or_default();
    let interpreter_open: i64 = evidence_row.try_get("interpreter_open").unwrap_or_default();
    let interpreter_confirmed_completed: i64 = evidence_row
        .try_get("interpreter_confirmed_completed")
        .unwrap_or_default();

    let arrival_ready =
        arrival_status != "pending" || medical_completed > 0 || non_medical_completed > 0;
    let medical_execution_ready = !medical_required
        || medical_execution_status == "not_required"
        || (medical_execution_status == "completed"
            && (medical_completed > 0 || delivered_leistungen > 0))
        || (medical_completed > 0 && medical_open == 0);
    let non_medical_execution_ready = !non_medical_required
        || (non_medical_execution_status == "completed"
            && (non_medical_completed > 0 || concierge_completed > 0))
        || ((non_medical_completed > 0 || concierge_completed > 0)
            && non_medical_open == 0
            && concierge_open == 0);
    let interpreter_execution_ready = !interpreter_required
        || (interpreter_service_status == "completed"
            && (approved_interpreter_reports > 0 || interpreter_confirmed_completed > 0))
        || (interpreter_open == 0
            && (approved_interpreter_reports > 0 || interpreter_confirmed_completed > 0));
    let issue_ready = issue_status != "monitoring";
    let execution_checklist_ready = open_execution_checklist_count == 0;

    let mut blocking_reasons = Vec::new();
    if !arrival_ready {
        blocking_reasons.push("Patient arrival or execution start is not recorded yet".to_string());
    }
    if !medical_execution_ready {
        blocking_reasons.push(
            "Medical execution must be completed and backed by delivered appointments or services"
                .to_string(),
        );
    }
    if !non_medical_execution_ready {
        blocking_reasons
            .push("Required non-medical services still need execution confirmation".to_string());
    }
    if !interpreter_execution_ready {
        blocking_reasons.push(
            "Interpreter-supported execution still needs completion or report confirmation"
                .to_string(),
        );
    }
    if !issue_ready {
        blocking_reasons.push(
            "Execution deviations or incidents must be resolved or marked as not required"
                .to_string(),
        );
    }
    if !execution_checklist_ready {
        blocking_reasons.push(format!(
            "{open_execution_checklist_count} execution checklist item(s) remain open"
        ));
    }

    let closure_ready = blocking_reasons.is_empty();

    OrderExecutionReadiness {
        closure_ready,
        blocking_reasons: blocking_reasons.clone(),
        payload: serde_json::json!({
            "closure_ready": closure_ready,
            "arrival_status": arrival_status,
            "medical_execution_status": medical_execution_status,
            "non_medical_execution_status": non_medical_execution_status,
            "interpreter_service_status": interpreter_service_status,
            "issue_status": issue_status,
            "deviation_note": deviation_note,
            "execution_summary": execution_summary,
            "medical_required": medical_required,
            "non_medical_required": non_medical_required,
            "interpreter_required": interpreter_required,
            "arrival_ready": arrival_ready,
            "medical_execution_ready": medical_execution_ready,
            "non_medical_execution_ready": non_medical_execution_ready,
            "interpreter_execution_ready": interpreter_execution_ready,
            "issue_ready": issue_ready,
            "execution_checklist_ready": execution_checklist_ready,
            "medical_completed": medical_completed,
            "medical_open": medical_open,
            "non_medical_completed": non_medical_completed,
            "non_medical_open": non_medical_open,
            "interpreter_completed": interpreter_completed,
            "interpreter_open": interpreter_open,
            "interpreter_confirmed_completed": interpreter_confirmed_completed,
            "approved_interpreter_reports": approved_interpreter_reports,
            "delivered_leistungen": delivered_leistungen,
            "concierge_completed": concierge_completed,
            "concierge_open": concierge_open,
            "execution_documents": execution_documents,
            "open_execution_checklist_count": open_execution_checklist_count,
            "arrival_recorded_at": arrival_recorded_at.map(|value| value.to_rfc3339()),
            "medical_completed_at": medical_completed_at.map(|value| value.to_rfc3339()),
            "non_medical_completed_at": non_medical_completed_at.map(|value| value.to_rfc3339()),
            "interpreter_completed_at": interpreter_completed_at.map(|value| value.to_rfc3339()),
            "issues_resolved_at": issues_resolved_at.map(|value| value.to_rfc3339()),
            "blocking_reasons": blocking_reasons,
        }),
    }
}

pub(super) async fn load_order_followup_readiness(
    state: &AppState,
    order_id: Uuid,
) -> Result<OrderFollowupReadiness, axum::response::Response> {
    load_order_followup_readiness_scoped(state, order_id, FollowupVisitScope::All).await
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FollowupVisitScope {
    All,
    ReleasedToPortal,
}

pub(super) async fn load_order_followup_readiness_scoped(
    state: &AppState,
    order_id: Uuid,
    scope: FollowupVisitScope,
) -> Result<OrderFollowupReadiness, axum::response::Response> {
    let released_only = scope == FollowupVisitScope::ReleasedToPortal;

    let followup_row_fut = async {
        ensure_order_followup_flow_state(state, order_id).await?;
        sqlx::query(
            r#"SELECT off.doctor_followup_status,
                      off.followup_1w_status,
                      off.followup_1m_status,
                      off.followup_6m_status,
                      off.followup_1w_date,
                      off.followup_1m_date,
                      off.followup_6m_date,
                      off.package_end_date,
                      off.package_end_status,
                      off.results_handoff_status,
                      off.followup_summary
               FROM order_followup_flows off
               JOIN orders o ON o.id = off.order_id
               WHERE off.order_id = $1"#,
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load order follow-up flow");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order follow-up flow",
            )
        })
    };

    let followup_visits_fut = async {
        load_followup_visits_scoped(&state.db, order_id, released_only)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, order_id = %order_id, "load follow-up appointment activity");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load order follow-up flow",
                )
            })
    };

    let reminder_row_fut = async {
        sqlx::query(
            r#"SELECT
                    COUNT(*) FILTER (
                        WHERE r.title ILIKE '1-week follow-up check-in%'
                           OR r.title ILIKE 'Контроль%1 неделю%'
                           OR r.title ILIKE 'Nachsorge nach 1 Woche%'
                    ) AS followup_1w_reminders,
                    COUNT(*) FILTER (
                        WHERE r.title ILIKE '1-month follow-up check-in%'
                           OR r.title ILIKE 'Контроль%1 месяц%'
                           OR r.title ILIKE 'Nachsorge nach 1 Monat%'
                    ) AS followup_1m_reminders,
                    COUNT(*) FILTER (
                        WHERE r.title ILIKE '6-month follow-up check-in%'
                           OR r.title ILIKE 'Контроль%6 месяцев%'
                           OR r.title ILIKE 'Nachsorge nach 6 Monaten%'
                    ) AS followup_6m_reminders,
                    COUNT(*) FILTER (
                        WHERE r.title ILIKE 'Package-end:%'
                           OR r.title ILIKE 'Завершение пакета:%'
                           OR r.title ILIKE 'Paketende:%'
                    ) AS package_end_reminders
               FROM reminders r
               JOIN appointments a ON a.id = r.appointment_id
               WHERE a.order_id = $1
                 -- A cancelled visit closed its reminders; they plan nothing.
                 AND a.status <> 'cancelled'
                 AND (NOT $2 OR a.portal_released_at IS NOT NULL)"#,
        )
        .bind(order_id)
        .bind(released_only)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load follow-up reminder activity");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order follow-up flow",
            )
        })
    };

    let task_row_fut = async {
        sqlx::query(
            r#"SELECT
                    COUNT(*) FILTER (
                        WHERE title ILIKE 'Doctor-directed:%'
                          AND status <> 'cancelled'
                    ) AS doctor_followup_tasks,
                    COUNT(*) FILTER (
                        WHERE (
                            title ILIKE 'Package-end:%'
                            OR title ILIKE 'Завершение пакета:%'
                            OR title ILIKE 'Paketende:%'
                        )
                          AND status <> 'cancelled'
                    ) AS package_end_tasks
               FROM tasks
               WHERE order_id = $1"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load follow-up task activity");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order follow-up flow",
            )
        })
    };

    let results_portal_shares_fut = async {
        Ok::<i64, axum::response::Response>(
            sqlx::query_scalar::<_, i64>(
                r#"SELECT COUNT(*)
                   FROM document_shares ds
                   JOIN documents d ON d.id = ds.document_id
                   JOIN orders o ON o.id = d.order_id
                   JOIN patient_assignments pa ON pa.user_id = ds.shared_with_user_id
                   WHERE d.order_id = $1
                     AND pa.patient_id = o.patient_id
                     AND pa.revoked_at IS NULL
                     AND ds.revoked_at IS NULL
                     AND ds.channel = 'patient_portal'"#,
            )
            .bind(order_id)
            .fetch_one(&state.db)
            .await
            .unwrap_or_default(),
        )
    };

    let reminder_anchor_fut = async {
        Ok::<Option<sqlx::postgres::PgRow>, axum::response::Response>(
            sqlx::query(
                r#"SELECT id, date
                   FROM appointments
                   WHERE order_id = $1 AND status <> 'cancelled'
                     AND (NOT $2 OR portal_released_at IS NOT NULL)
                   ORDER BY (status = 'completed') DESC, date DESC, created_at DESC
                   LIMIT 1"#,
            )
            .bind(order_id)
            .bind(released_only)
            .fetch_optional(&state.db)
            .await
            .unwrap_or_default(),
        )
    };

    let closure_anchor_at_fut = async {
        Ok::<Option<chrono::DateTime<chrono::Utc>>, axum::response::Response>(
            sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
                r#"SELECT created_at
                   FROM workflow_lifecycle_events
                   WHERE entity_type = 'order'
                     AND entity_id = $1
                     AND to_stage = 'closure'
                   ORDER BY created_at DESC
                   LIMIT 1"#,
            )
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .unwrap_or_default(),
        )
    };

    let suggested_package_end_date_fut = async {
        Ok::<Option<chrono::NaiveDate>, axum::response::Response>(
            sqlx::query_scalar::<_, Option<chrono::NaiveDate>>(
                r#"SELECT COALESCE(contract.valid_to, latest.valid_to)
                   FROM orders o
                   LEFT JOIN framework_contracts contract ON contract.id = o.contract_id
                   LEFT JOIN LATERAL (
                       SELECT fc.valid_to
                       FROM framework_contracts fc
                       WHERE fc.patient_id = o.patient_id
                         AND fc.status = 'signed'
                       ORDER BY COALESCE(fc.valid_to, fc.valid_from) DESC NULLS LAST
                       LIMIT 1
                   ) latest ON true
                   WHERE o.id = $1"#,
            )
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .unwrap_or_default()
            .flatten(),
        )
    };

    let (
        followup_row,
        followup_visits,
        reminder_row,
        task_row,
        results_portal_shares,
        reminder_anchor,
        closure_anchor_at,
        suggested_package_end_date,
        billing_closure_reasons,
    ) = tokio::try_join!(
        Box::pin(followup_row_fut),
        Box::pin(followup_visits_fut),
        Box::pin(reminder_row_fut),
        Box::pin(task_row_fut),
        Box::pin(results_portal_shares_fut),
        Box::pin(reminder_anchor_fut),
        Box::pin(closure_anchor_at_fut),
        Box::pin(suggested_package_end_date_fut),
        Box::pin(load_order_billing_closure_blockers(state, order_id)),
    )?;

    let Some(followup_row) = followup_row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };

    let milestone_visits = |milestone: &str| -> i64 {
        followup_milestone_visits(&followup_visits, milestone).count() as i64
    };
    let open_milestone_visits = |milestone: &str| -> i64 {
        followup_milestone_visits(&followup_visits, milestone)
            .filter(|visit| visit.is_open())
            .count() as i64
    };
    let open_milestone_visit_date = |milestone: &str| -> Option<String> {
        open_followup_visit(&followup_visits, milestone).map(|visit| visit.date.to_string())
    };
    let reminder_anchor_appointment_id = reminder_anchor
        .as_ref()
        .and_then(|row| row.try_get::<Uuid, _>("id").ok());

    let doctor_followup_status: String = followup_row
        .try_get("doctor_followup_status")
        .unwrap_or_else(|_| "not_required".to_string());
    let followup_1w_status: String = followup_row
        .try_get("followup_1w_status")
        .unwrap_or_else(|_| "pending".to_string());
    let followup_1m_status: String = followup_row
        .try_get("followup_1m_status")
        .unwrap_or_else(|_| "pending".to_string());
    let followup_6m_status: String = followup_row
        .try_get("followup_6m_status")
        .unwrap_or_else(|_| "pending".to_string());
    let followup_1w_date: Option<chrono::NaiveDate> =
        followup_row.try_get("followup_1w_date").unwrap_or_default();
    let followup_1m_date: Option<chrono::NaiveDate> =
        followup_row.try_get("followup_1m_date").unwrap_or_default();
    let followup_6m_date: Option<chrono::NaiveDate> =
        followup_row.try_get("followup_6m_date").unwrap_or_default();
    let package_end_date: Option<chrono::NaiveDate> =
        followup_row.try_get("package_end_date").unwrap_or_default();
    let package_end_status: String = followup_row
        .try_get("package_end_status")
        .unwrap_or_else(|_| "not_required".to_string());
    let results_handoff_status: String = followup_row
        .try_get("results_handoff_status")
        .unwrap_or_else(|_| "pending".to_string());
    let followup_summary: Option<String> =
        followup_row.try_get("followup_summary").unwrap_or_default();

    let followup_appointments_total = followup_visits.len() as i64;
    let doctor_followup_visits = milestone_visits("doctor");
    let followup_1w_visits = milestone_visits("post_1w");
    let followup_1m_visits = milestone_visits("post_1m");
    let followup_6m_visits = milestone_visits("post_6m");

    let followup_1w_reminders: i64 = reminder_row
        .try_get("followup_1w_reminders")
        .unwrap_or_default();
    let followup_1m_reminders: i64 = reminder_row
        .try_get("followup_1m_reminders")
        .unwrap_or_default();
    let followup_6m_reminders: i64 = reminder_row
        .try_get("followup_6m_reminders")
        .unwrap_or_default();
    let package_end_reminders: i64 = reminder_row
        .try_get("package_end_reminders")
        .unwrap_or_default();

    let doctor_followup_tasks: i64 = task_row
        .try_get("doctor_followup_tasks")
        .unwrap_or_default();
    let package_end_tasks: i64 = task_row.try_get("package_end_tasks").unwrap_or_default();

    let doctor_followup_ready = matches!(
        doctor_followup_status.as_str(),
        "not_required" | "completed"
    ) || doctor_followup_visits + doctor_followup_tasks > 0;
    let followup_1w_planned = followup_1w_status == "scheduled" && followup_1w_date.is_some();
    let followup_1m_planned = followup_1m_status == "scheduled" && followup_1m_date.is_some();
    let followup_6m_planned = followup_6m_status == "scheduled" && followup_6m_date.is_some();
    let followup_1w_ready = matches!(followup_1w_status.as_str(), "not_required" | "completed")
        || followup_1w_visits + followup_1w_reminders > 0
        || followup_1w_planned;
    let followup_1m_ready = matches!(followup_1m_status.as_str(), "not_required" | "completed")
        || followup_1m_visits + followup_1m_reminders > 0
        || followup_1m_planned;
    let followup_6m_ready = matches!(followup_6m_status.as_str(), "not_required" | "completed")
        || followup_6m_visits + followup_6m_reminders > 0
        || followup_6m_planned;

    let effective_package_end_date = package_end_date.or(suggested_package_end_date);
    let package_end_required =
        effective_package_end_date.is_some() && package_end_status != "not_required";
    let package_end_planned = package_end_status == "scheduled" && package_end_date.is_some();
    let package_end_ready = if !package_end_required {
        true
    } else {
        match package_end_status.as_str() {
            "completed" => true,
            "scheduled" => package_end_tasks + package_end_reminders > 0 || package_end_planned,
            _ => false,
        }
    };
    let results_handoff_ready = matches!(
        results_handoff_status.as_str(),
        "completed" | "not_required"
    ) || results_portal_shares > 0;
    let followup_activity_present = followup_appointments_total > 0
        || doctor_followup_tasks > 0
        || package_end_tasks > 0
        || followup_1w_reminders > 0
        || followup_1m_reminders > 0
        || followup_6m_reminders > 0
        || package_end_reminders > 0
        || followup_1w_planned
        || followup_1m_planned
        || followup_6m_planned
        || package_end_planned
        || doctor_followup_status == "completed"
        || followup_1w_status == "completed"
        || followup_1m_status == "completed"
        || followup_6m_status == "completed"
        || (package_end_required && package_end_status == "completed");
    let followup_activity_required = doctor_followup_status != "not_required"
        || followup_1w_status != "not_required"
        || followup_1m_status != "not_required"
        || followup_6m_status != "not_required"
        || (package_end_required && package_end_status != "not_required");
    let followup_activity_ready = !followup_activity_required || followup_activity_present;

    let recommended_followup_1w_at =
        closure_anchor_at.map(|value| gmed_doc_engine::app_time::add_local_days(value, 7));
    let recommended_followup_1m_at =
        closure_anchor_at.map(|value| gmed_doc_engine::app_time::add_local_months(value, 1));
    let recommended_followup_6m_at =
        closure_anchor_at.map(|value| gmed_doc_engine::app_time::add_local_months(value, 6));
    let recommended_package_end_followup_at = effective_package_end_date
        .and_then(|value| value.checked_sub_signed(chrono::Duration::days(30)));

    let mut blocking_reasons = Vec::new();
    if !results_handoff_ready {
        blocking_reasons.push(
            "Results, Arztbrief or final patient handoff still need to be released".to_string(),
        );
    }
    if !doctor_followup_ready {
        blocking_reasons
            .push("Doctor-directed follow-up is required but not scheduled yet".to_string());
    }
    if !followup_1w_ready {
        blocking_reasons.push("1-week follow-up is not scheduled yet".to_string());
    }
    if !followup_1m_ready {
        blocking_reasons.push("1-month follow-up is not scheduled yet".to_string());
    }
    if !followup_6m_ready {
        blocking_reasons.push("6-month follow-up is not scheduled yet".to_string());
    }
    if !package_end_ready {
        blocking_reasons
            .push("Package-end follow-up is required but not scheduled yet".to_string());
    }
    if !followup_activity_ready
        && doctor_followup_ready
        && followup_1w_ready
        && followup_1m_ready
        && followup_6m_ready
        && package_end_ready
    {
        blocking_reasons
            .push("No follow-up reminder, task or appointment has been launched yet".to_string());
    }
    let billing_closed = billing_closure_reasons.is_empty();
    let billing_closure_reasons = if released_only {
        serde_json::Value::Null
    } else {
        serde_json::json!(billing_closure_reasons)
    };

    let followup_ready = blocking_reasons.is_empty();

    Ok(OrderFollowupReadiness {
        followup_ready,
        blocking_reasons: blocking_reasons.clone(),
        payload: serde_json::json!({
            "followup_ready": followup_ready,
            "doctor_followup_status": doctor_followup_status,
            "followup_1w_status": followup_1w_status,
            "followup_1m_status": followup_1m_status,
            "followup_6m_status": followup_6m_status,
            "followup_1w_date": followup_1w_date.map(|value| value.to_string()),
            "followup_1m_date": followup_1m_date.map(|value| value.to_string()),
            "followup_6m_date": followup_6m_date.map(|value| value.to_string()),
            "reminder_anchor_appointment_id": reminder_anchor_appointment_id,
            "package_end_date": package_end_date.map(|value| value.to_string()),
            "suggested_package_end_date": suggested_package_end_date.map(|value| value.to_string()),
            "package_end_status": package_end_status,
            "results_handoff_status": results_handoff_status,
            "followup_summary": followup_summary,
            "doctor_followup_ready": doctor_followup_ready,
            "followup_1w_ready": followup_1w_ready,
            "followup_1m_ready": followup_1m_ready,
            "followup_6m_ready": followup_6m_ready,
            "package_end_required": package_end_required,
            "package_end_ready": package_end_ready,
            "results_handoff_ready": results_handoff_ready,
            "followup_activity_ready": followup_activity_ready,
            "billing_closed": billing_closed,
            "billing_closure_reasons": billing_closure_reasons,
            "closure_anchor_at": closure_anchor_at.map(|value| value.to_rfc3339()),
            "recommended_followup_1w_at": recommended_followup_1w_at.map(|value| value.to_rfc3339()),
            "recommended_followup_1m_at": recommended_followup_1m_at.map(|value| value.to_rfc3339()),
            "recommended_followup_6m_at": recommended_followup_6m_at.map(|value| value.to_rfc3339()),
            "recommended_package_end_followup_at": recommended_package_end_followup_at.map(|value| value.to_string()),
            "followup_appointments_total": followup_appointments_total,
            "doctor_followup_visits": doctor_followup_visits,
            "doctor_followup_tasks": doctor_followup_tasks,
            "followup_1w_visits": followup_1w_visits,
            "followup_1m_visits": followup_1m_visits,
            "followup_6m_visits": followup_6m_visits,
            "doctor_followup_open_visits": open_milestone_visits("doctor"),
            "followup_1w_open_visits": open_milestone_visits("post_1w"),
            "followup_1m_open_visits": open_milestone_visits("post_1m"),
            "followup_6m_open_visits": open_milestone_visits("post_6m"),
            "package_end_open_visits": open_milestone_visits("package_end"),
            "doctor_followup_open_visit_date": open_milestone_visit_date("doctor"),
            "followup_1w_open_visit_date": open_milestone_visit_date("post_1w"),
            "followup_1m_open_visit_date": open_milestone_visit_date("post_1m"),
            "followup_6m_open_visit_date": open_milestone_visit_date("post_6m"),
            "package_end_open_visit_date": open_milestone_visit_date("package_end"),
            "followup_1w_reminders": followup_1w_reminders,
            "followup_1m_reminders": followup_1m_reminders,
            "followup_6m_reminders": followup_6m_reminders,
            "package_end_tasks": package_end_tasks,
            "package_end_reminders": package_end_reminders,
            "results_portal_shares": results_portal_shares,
            "blocking_reasons": blocking_reasons,
        }),
    })
}

pub(super) fn patient_recheck_err(
    readiness: &PatientRecheckReadinessSummary,
) -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "error": StatusCode::UNPROCESSABLE_ENTITY
                .canonical_reason()
                .unwrap_or("error"),
            "message": "Existing customer re-check is incomplete",
            "blocking_reasons": readiness.blocking_reasons,
            "recheck": readiness.payload,
        })),
    )
        .into_response()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_planning_blocking_reasons(
    medical_bookings_ready: bool,
    non_medical_bookings_ready: bool,
    treatment_plan_ready: bool,
    interpreter_required: bool,
    interpreter_assignment_ready: bool,
    interpreter_confirmation_ready: bool,
    preparation_documents_ready: bool,
    interpreter_briefing_ready: bool,
) -> Vec<String> {
    let mut blocking_reasons = Vec::new();
    if !medical_bookings_ready {
        blocking_reasons.push("At least one confirmed medical appointment is required".to_string());
    }
    if !non_medical_bookings_ready {
        blocking_reasons
            .push("Required non-medical services still need a confirmed booking".to_string());
    }
    if !treatment_plan_ready {
        blocking_reasons.push("Treatment plan must be finalized before execution".to_string());
    }
    if interpreter_required {
        if !interpreter_assignment_ready {
            blocking_reasons.push("Interpreter is required but not assigned yet".to_string());
        } else if !interpreter_confirmation_ready {
            blocking_reasons.push("Assigned interpreter has not confirmed yet".to_string());
        }
    }
    if !preparation_documents_ready {
        blocking_reasons.push("Preparation documents still need to be sent".to_string());
    }
    if interpreter_required
        && interpreter_assignment_ready
        && interpreter_confirmation_ready
        && !interpreter_briefing_ready
    {
        blocking_reasons.push("Interpreter briefing is still pending".to_string());
    }
    blocking_reasons
}
