use super::*;
use std::collections::{HashMap, HashSet};

pub(super) fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

pub fn order_closed_for_new_services() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        "order_closed_for_new_services",
        "A completed or cancelled order cannot receive new services",
    )
}

pub fn order_paused_for_new_work() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        "order_paused",
        "A paused order cannot receive new appointments or services",
    )
}

pub(super) fn prepayment_exceeds_total_err(
    total: Option<rust_decimal::Decimal>,
) -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "error": "prepayment_exceeds_order_total",
            "message": "prepayment_amount cannot exceed the current order total",
            "order_total": total.map(|value| value.to_string()),
            "order_total_label": total
                .map(|value| gmed_doc_engine::order_document_texts::format_money_de(value, "EUR"))
                .unwrap_or_else(|| "—".to_string()),
        })),
    )
        .into_response()
}

pub(super) async fn can_reuse_patient_contract(
    state: &AppState,
    auth: &AuthUser,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    deps: &impl OrdersDeps,
) -> Result<bool, axum::response::Response> {
    let (Some(lead_id), Some(patient_id)) = (lead_id, patient_id) else {
        return Ok(false);
    };
    let linked: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
            SELECT 1 FROM leads l
            JOIN patients p ON p.id = l.prospect_patient_id
            WHERE l.id = $1 AND p.id = $2
              AND l.intake_model = 'patient_first'
              AND p.lifecycle_status IN ('active', 'inactive')
        )"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, lead_id = %lead_id, "validate repeat intake contract owner");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate contract owner")
    })?;
    if linked {
        ensure_patient_access(state, auth, patient_id, deps).await?;
    }
    Ok(linked)
}

pub(super) async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &impl OrdersDeps,
) -> Result<(), axum::response::Response> {
    deps.ensure_assigned_patient_access(state, auth, patient_id)
        .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderReadScope {
    Full,
    ConciergeServices,
    InterpreterTeam,
}

impl OrderReadScope {
    pub fn for_role(role: Role) -> Self {
        match role {
            Role::Concierge => Self::ConciergeServices,
            Role::TeamleadInterpreter => Self::InterpreterTeam,
            _ => Self::Full,
        }
    }

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::ConciergeServices => "concierge_services",
            Self::InterpreterTeam => "interpreter_team",
        }
    }

    pub fn is_scoped(self) -> bool {
        self != Self::Full
    }
}

pub fn reads_full_orders(auth: &AuthUser) -> bool {
    auth.can(Capability::OrdersView) && !OrderReadScope::for_role(auth.role).is_scoped()
}

#[allow(clippy::result_large_err)]
pub fn require_full_order_read(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if OrderReadScope::for_role(auth.role).is_scoped() {
        Err(err(
            StatusCode::FORBIDDEN,
            "This role reads only its part of the order",
        ))
    } else {
        Ok(())
    }
}

pub(super) const INTERPRETER_TEAM_ORDER_SQL: &str = r#"(
    EXISTS (
        SELECT 1 FROM appointments a
        WHERE a.order_id = o.id
          AND (a.interpreter_id IS NOT NULL
               OR EXISTS (SELECT 1 FROM interpreter_reports ir
                          WHERE ir.appointment_id = a.id))
    )
    OR EXISTS (
        SELECT 1 FROM order_leistungen ol
        LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
        WHERE ol.order_id = o.id
          AND (ol.source_interpreter_report_id IS NOT NULL
               OR COALESCE(ol.agency_service_key_snapshot, catalog.service_key)
                  = 'interpreter_hours'
               OR catalog.service_key = 'interpreter_hours')
    )
)"#;

pub(super) async fn can_access_scoped_order(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Option<Uuid>,
    deps: &impl OrdersDeps,
) -> Result<bool, axum::response::Response> {
    if can_access_order(state, auth, order_id, patient_id, deps).await? {
        return Ok(true);
    }
    if OrderReadScope::for_role(auth.role) != OrderReadScope::InterpreterTeam {
        return Ok(false);
    }
    sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS(
               SELECT 1 FROM orders o
               WHERE o.id = $1
                 AND o.intake_state IS DISTINCT FROM 'draft'
                 AND {INTERPRETER_TEAM_ORDER_SQL}
           )"#,
    )))
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %order_id, "check interpreter team order access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order access",
        )
    })
}

pub const CONCIERGE_SERVICE_LINE_SQL: &str = r#"COALESCE(
    ol.source_medical_appointment_id IS NULL
    AND ol.source_interpreter_report_id IS NULL
    AND (
        (ol.provider_id IS NOT NULL AND pr.provider_type = 'non_medical')
        OR (
            ol.provider_id IS NULL
            AND ol.doctor_id IS NULL
            AND COALESCE(ol.agency_service_key_snapshot, catalog.service_key) IS NOT NULL
            AND COALESCE(ol.agency_service_key_snapshot, catalog.service_key)
                NOT IN ('interpreter_hours', 'treatment_organization')
            AND COALESCE(catalog.service_key, '') <> 'interpreter_hours'
            AND COALESCE(ol.agency_service_key_snapshot, catalog.service_key)
                NOT LIKE 'organisation\_treatment%' ESCAPE '\'
        )
    ),
    false
)"#;

pub(super) async fn scoped_order_detail(
    state: &AppState,
    order: &sqlx::postgres::PgRow,
    order_id: Uuid,
    scope: OrderReadScope,
) -> Result<serde_json::Value, axum::response::Response> {
    let appointment_day = gmed_ops_core::service_day::appointment_day_sql("ol");
    let lines_sql = format!(
        r#"SELECT ol.id, ol.description, ol.quantity, ol.currency, ol.status,
                  ol.delivered_at, ol.service_date, {appointment_day} AS appointment_day,
                  ol.approved_at, ol.cancelled_at,
                  ol.provider_id, pr.name AS provider_name,
                  ol.source_interpreter_report_id,
                  COALESCE(ol.agency_service_key_snapshot, catalog.service_key) AS agency_service_key,
                  COALESCE(ol.agency_service_name_snapshot, catalog.service_name) AS agency_service_name,
                  COALESCE(ol.agency_service_unit_label_snapshot, catalog.unit_label) AS agency_service_unit_label
           FROM order_leistungen ol
           LEFT JOIN providers pr ON pr.id = ol.provider_id
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.order_id = $1
             AND (
                 ($2::text = 'concierge_services' AND {CONCIERGE_SERVICE_LINE_SQL})
                 OR ($2::text = 'interpreter_team'
                     AND (ol.source_interpreter_report_id IS NOT NULL
                          OR COALESCE(ol.agency_service_key_snapshot, catalog.service_key)
                             = 'interpreter_hours'
                          OR catalog.service_key = 'interpreter_hours'))
             )
           ORDER BY ol.created_at, ol.id"#
    );
    let lines = sqlx::query(sqlx::AssertSqlSafe::<&str>(&lines_sql))
        .bind(order_id)
        .bind(scope.wire_name())
        .fetch_all(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %order_id, "load scoped order services");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order services",
            )
        })?;
    let period = sqlx::query("SELECT date_from, date_to FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %order_id, "load scoped order period");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    let leistungen = lines
        .iter()
        .map(|line| {
            serde_json::json!({
                "id": line.try_get::<Uuid, _>("id").unwrap_or_default(),
                "description": line.try_get::<String, _>("description").unwrap_or_default(),
                "quantity": line.try_get::<rust_decimal::Decimal, _>("quantity").unwrap_or(rust_decimal::Decimal::ZERO),
                "unit_price": serde_json::Value::Null,
                "currency": line.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                "vat_rate": serde_json::Value::Null,
                "is_cost_passthrough": false,
                "status": line.try_get::<String, _>("status").unwrap_or_default(),
                "delivered_at": line.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("delivered_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                "service_date": line.try_get::<Option<chrono::NaiveDate>, _>("service_date").unwrap_or_default().map(|v| v.to_string()),
                "appointment_day": line.try_get::<Option<chrono::NaiveDate>, _>("appointment_day").unwrap_or_default().map(|v| v.to_string()),
                "approved_at": line.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                "cancelled_at": line.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("cancelled_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                "notes": serde_json::Value::Null,
                "provider_id": line.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                "provider_name": line.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                "doctor_id": serde_json::Value::Null,
                "doctor_name": serde_json::Value::Null,
                "source_interpreter_report_id": line.try_get::<Option<Uuid>, _>("source_interpreter_report_id").unwrap_or_default(),
                "agency_service_key": line.try_get::<Option<String>, _>("agency_service_key").unwrap_or_default(),
                "agency_service_name": line.try_get::<Option<String>, _>("agency_service_name").unwrap_or_default(),
                "agency_service_unit_label": line.try_get::<Option<String>, _>("agency_service_unit_label").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();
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

    Ok(serde_json::json!({
        "id": order_id,
        "read_scope": scope.wire_name(),
        "order_number": order.try_get::<String, _>("order_number").unwrap_or_default(),
        "patient_id": order.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
        "patient_name": patient_name,
        "patient_pid": order.try_get::<Option<String>, _>("p_pid").unwrap_or_default(),
        "phase": order.try_get::<String, _>("phase").unwrap_or_default(),
        "status": order.try_get::<String, _>("status").unwrap_or_default(),
        "needs_description": serde_json::Value::Null,
        "date_from": period.try_get::<Option<chrono::NaiveDate>, _>("date_from").unwrap_or_default().map(|value| value.to_string()),
        "date_to": period.try_get::<Option<chrono::NaiveDate>, _>("date_to").unwrap_or_default().map(|value| value.to_string()),
        "total_estimated": serde_json::Value::Null,
        "total_actual": serde_json::Value::Null,
        "currency": order.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "leistungen": leistungen,
        "external_invoices": [],
        "created_at": order.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok(),
        "updated_at": order.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").ok(),
    }))
}

pub async fn can_access_order_preparation_with_deps(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Option<Uuid>,
    deps: &impl OrdersDeps,
) -> Result<bool, axum::response::Response> {
    let repeat_patient = sqlx::query_scalar::<_,Uuid>(
        "SELECT o.patient_id FROM orders o JOIN leads l ON l.id=o.source_lead_id
         WHERE o.id=$1 AND o.intake_state='draft' AND o.status='active'
           AND l.repeat_patient_id=o.patient_id AND l.converted_patient_id IS NULL AND l.failed_outcome_status='none'")
        .bind(order_id).fetch_optional(&state.db).await
        .map_err(|_|err(StatusCode::INTERNAL_SERVER_ERROR,"Failed to validate repeat preparation access"))?;
    if let Some(patient) = repeat_patient {
        if !matches!(auth.role, Role::Ceo | Role::PatientManager) {
            return Ok(false);
        }
        return deps.has_patient_edit_access(state, auth, patient).await;
    }
    can_access_order(state, auth, order_id, patient_id, deps).await
}

pub(super) const ORDER_DRAFT: &str = "order_draft";

pub(super) async fn order_draft_refusal(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
) -> axum::response::Response {
    let forbidden = || err(StatusCode::FORBIDDEN, "Insufficient permissions");
    let draft = match sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
        "SELECT patient_id, source_lead_id FROM orders WHERE id = $1 AND intake_state = 'draft'",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(draft)) => draft,
        Ok(None) => return forbidden(),
        Err(error) => {
            tracing::error!(%error, %order_id, "load order draft refusal");
            return forbidden();
        }
    };
    let (patient_id, lead_id) = draft;
    let reads_order = reads_every_order(auth.role)
        || match patient_id {
            Some(patient_id) => {
                access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
                    .await
                    .unwrap_or(false)
            }
            None => false,
        };
    if !reads_order {
        return forbidden();
    }
    (
        StatusCode::FORBIDDEN,
        Json(serde_json::json!({
            "error": ORDER_DRAFT,
            "code": ORDER_DRAFT,
            "message": "Order is a draft",
            "patient_id": patient_id,
            "lead_id": lead_id,
        })),
    )
        .into_response()
}

pub(super) fn reads_every_order(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::Billing | Role::CeoAssistant)
}

pub(super) fn reads_only_own_lead_orders(role: Role) -> bool {
    role == Role::PatientManager
}

/// A cancelled order of somebody who never became a patient leaves the
/// concierge nothing to do.
pub(super) fn hides_cancelled_lead_orders(role: Role) -> bool {
    role == Role::Concierge
}

pub(super) fn own_lead_order_sql(user_param: &str) -> String {
    format!(
        r#"(
    o.created_by = {user_param}
    OR EXISTS (
        SELECT 1 FROM cases own_case
        WHERE own_case.manager_id = {user_param}
          AND own_case.patient_id IS NULL
          AND own_case.lead_id = o.source_lead_id
    )
    OR EXISTS (
        SELECT 1
        FROM leads own_lead
        JOIN patient_assignments own_assignment
          ON own_assignment.patient_id = own_lead.prospect_patient_id
        WHERE own_lead.id = o.source_lead_id
          AND own_assignment.user_id = {user_param}
          AND own_assignment.revoked_at IS NULL
    )
    OR (
        NOT EXISTS (
            SELECT 1 FROM users starter
            WHERE starter.id = o.created_by
              AND starter.role = 'patient_manager'
        )
        AND NOT EXISTS (
            SELECT 1 FROM cases claimed_case
            WHERE claimed_case.lead_id = o.source_lead_id
              AND claimed_case.patient_id IS NULL
              AND claimed_case.manager_id IS NOT NULL
        )
        AND NOT EXISTS (
            SELECT 1
            FROM leads claimed_lead
            JOIN patient_assignments claimed_assignment
              ON claimed_assignment.patient_id = claimed_lead.prospect_patient_id
            WHERE claimed_lead.id = o.source_lead_id
              AND claimed_assignment.revoked_at IS NULL
        )
    )
)"#
    )
}

pub async fn owns_lead_order(
    state: &AppState,
    user_id: Uuid,
    order_id: Uuid,
) -> Result<bool, axum::response::Response> {
    sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS(SELECT 1 FROM orders o WHERE o.id = $1 AND {})",
        own_lead_order_sql("$2")
    )))
    .bind(order_id)
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %order_id, "check own lead order");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order access",
        )
    })
}

pub(super) async fn can_access_order(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Option<Uuid>,
    deps: &impl OrdersDeps,
) -> Result<bool, axum::response::Response> {
    let preparing: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM orders WHERE id=$1 AND intake_state='draft')",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error=%e,"check order preparation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order access",
        )
    })?;
    if preparing {
        return Ok(false);
    }
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    let (resolved_patient_id, has_source_lead) = if let Some(pid) = patient_id {
        (Some(pid), false)
    } else {
        let row = sqlx::query(
            r#"SELECT COALESCE(o.patient_id, l.converted_patient_id) AS patient_id,
                      o.source_lead_id, o.status
               FROM orders o
               LEFT JOIN leads l ON l.id = o.source_lead_id
               WHERE o.id = $1"#,
        )
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "Failed to load order access context");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate order access")
        })?;

        let Some(row) = row else {
            return Ok(false);
        };

        let pid: Option<Uuid> = row.try_get("patient_id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode order access context",
            )
        })?;
        let has_lead = row
            .try_get::<Option<Uuid>, _>("source_lead_id")
            .unwrap_or_default()
            .is_some();
        if pid.is_none()
            && hides_cancelled_lead_orders(auth.role)
            && row.try_get::<String, _>("status").unwrap_or_default() == "cancelled"
        {
            return Ok(false);
        }
        (pid, has_lead)
    };

    if let Some(pid) = resolved_patient_id
        && gmed_mod_appointments::appointments::patient_denied_by_explicit_rule(
            state, auth, pid, false,
        )
        .await?
    {
        return Ok(false);
    }

    if reads_every_order(auth.role) {
        return Ok(true);
    }

    let Some(pid) = resolved_patient_id else {
        if has_source_lead && reads_only_own_lead_orders(auth.role) {
            return owns_lead_order(state, auth.user_id, order_id).await;
        }
        return Ok(has_source_lead);
    };

    let assigned = access::has_active_patient_assignment(&state.db, pid, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %pid, "Failed to validate order assignment");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate order access",
            )
        })?;
    if !assigned {
        return Ok(false);
    }
    deps.has_patient_access(state, auth, pid).await
}

pub(super) struct OrderListAccessRow {
    pub(super) order_id: Uuid,
    pub(super) patient_id: Option<Uuid>,
    pub(super) access_patient_id: Option<Uuid>,
    pub(super) has_source_lead: bool,
    pub(super) is_draft: bool,
    pub(super) is_repeat_preparation: bool,
}

fn explicit_patient_view_decision(
    role: Role,
    view_rule_scope: &PatientViewRuleSummary,
    patient_id: Uuid,
) -> Option<bool> {
    if role == Role::Ceo {
        return Some(true);
    }
    let request = gmed_domain::access::resource_access::ResourceAccessRequest {
        resource_type: gmed_domain::access::resource_access::ResourceType::Patient,
        resource_id: patient_id,
        capability: gmed_domain::access::resource_access::AccessCapability::View,
        is_medical: false,
    };
    if !gmed_domain::access::resource_access::passes_absolute_resource_boundary(role, &request) {
        return Some(false);
    }
    view_rule_scope.decision(patient_id)
}

pub(super) struct OrderListAccessScope {
    read_scope: OrderReadScope,
    include_preparation: bool,
    view_rule_scope: PatientViewRuleSummary,
    assigned_patients: HashSet<Uuid>,
    owned_lead_orders: HashSet<Uuid>,
    interpreter_team_orders: HashSet<Uuid>,
    repeat_patient_edit_cache: HashMap<Uuid, bool>,
}

impl OrderListAccessScope {
    pub(super) async fn load(
        state: &AppState,
        auth: &AuthUser,
        read_scope: OrderReadScope,
        include_preparation: bool,
        rows: &[OrderListAccessRow],
        deps: &impl OrdersDeps,
    ) -> Result<Self, axum::response::Response> {
        if rows.is_empty() {
            return Ok(Self {
                read_scope,
                include_preparation,
                view_rule_scope: PatientViewRuleSummary::default(),
                assigned_patients: HashSet::new(),
                owned_lead_orders: HashSet::new(),
                interpreter_team_orders: HashSet::new(),
                repeat_patient_edit_cache: HashMap::new(),
            });
        }

        let has_non_draft_patient_row = rows
            .iter()
            .any(|row| !row.is_draft && row.access_patient_id.is_some());
        let need_view_rules = has_non_draft_patient_row
            && !matches!(auth.role, Role::Ceo | Role::Patient | Role::ItAdmin);
        let need_assignments = has_non_draft_patient_row && !reads_every_order(auth.role);
        let lead_order_ids: Vec<Uuid> =
            if !reads_every_order(auth.role) && reads_only_own_lead_orders(auth.role) {
                rows.iter()
                    .filter(|row| {
                        !row.is_draft && row.access_patient_id.is_none() && row.has_source_lead
                    })
                    .map(|row| row.order_id)
                    .collect()
            } else {
                Vec::new()
            };

        let view_rule_scope_fut = Box::pin(async {
            if need_view_rules {
                deps.load_patient_view_rule_scope(state, auth).await
            } else {
                Ok(PatientViewRuleSummary::default())
            }
        });
        let assigned_patients_fut = Box::pin(async {
            if need_assignments {
                access::load_active_patient_assignment_set(&state.db, auth.user_id)
                    .await
                    .map_err(|e| {
                        tracing::error!(
                            error = %e,
                            user_id = %auth.user_id,
                            "Failed to validate order assignment"
                        );
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to validate order access",
                        )
                    })
            } else {
                Ok(HashSet::new())
            }
        });
        let owned_lead_orders_fut = Box::pin(async {
            if lead_order_ids.is_empty() {
                Ok(HashSet::new())
            } else {
                sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(format!(
                    "SELECT o.id FROM orders o WHERE o.id = ANY($1) AND {}",
                    own_lead_order_sql("$2")
                )))
                .bind(lead_order_ids.as_slice())
                .bind(auth.user_id)
                .fetch_all(&state.db)
                .await
                .map(|ids| ids.into_iter().collect::<HashSet<Uuid>>())
                .map_err(|error| {
                    tracing::error!(%error, user_id = %auth.user_id, "check own lead orders");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate order access",
                    )
                })
            }
        });

        let (view_rule_scope, assigned_patients, owned_lead_orders) = tokio::try_join!(
            view_rule_scope_fut,
            assigned_patients_fut,
            owned_lead_orders_fut,
        )?;

        let mut scope = Self {
            read_scope,
            include_preparation,
            view_rule_scope,
            assigned_patients,
            owned_lead_orders,
            interpreter_team_orders: HashSet::new(),
            repeat_patient_edit_cache: HashMap::new(),
        };

        if read_scope == OrderReadScope::InterpreterTeam {
            let interpreter_fallback_ids: Vec<Uuid> = rows
                .iter()
                .filter(|row| !row.is_draft && !scope.can_access_order_in_memory(auth, row))
                .map(|row| row.order_id)
                .collect();
            if !interpreter_fallback_ids.is_empty() {
                let ids = sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(format!(
                    r#"SELECT o.id FROM orders o
                       WHERE o.id = ANY($1)
                         AND o.intake_state IS DISTINCT FROM 'draft'
                         AND {INTERPRETER_TEAM_ORDER_SQL}"#,
                )))
                .bind(interpreter_fallback_ids.as_slice())
                .fetch_all(&state.db)
                .await
                .map_err(|error| {
                    tracing::error!(%error, user_id = %auth.user_id, "check interpreter team order access");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate order access",
                    )
                })?;
                scope.interpreter_team_orders = ids.into_iter().collect();
            }
        }

        Ok(scope)
    }

    fn can_access_order_in_memory(&self, auth: &AuthUser, row: &OrderListAccessRow) -> bool {
        if row.is_draft {
            return false;
        }
        if auth.role == Role::Ceo {
            return true;
        }

        let resolved_patient_id = row.access_patient_id;
        if let Some(pid) = resolved_patient_id
            && auth.role != Role::Patient
            && explicit_patient_view_decision(auth.role, &self.view_rule_scope, pid) == Some(false)
        {
            return false;
        }

        if reads_every_order(auth.role) {
            return true;
        }

        let Some(pid) = resolved_patient_id else {
            if row.has_source_lead && reads_only_own_lead_orders(auth.role) {
                return self.owned_lead_orders.contains(&row.order_id);
            }
            return row.has_source_lead;
        };

        if !self.assigned_patients.contains(&pid) {
            return false;
        }

        explicit_patient_view_decision(auth.role, &self.view_rule_scope, pid)
            .unwrap_or_else(|| auth.can(Capability::PatientsView))
    }

    pub(super) async fn can_access_row(
        &mut self,
        state: &AppState,
        auth: &AuthUser,
        row: &OrderListAccessRow,
        deps: &impl OrdersDeps,
    ) -> Result<bool, axum::response::Response> {
        if self.read_scope.is_scoped() {
            if self.can_access_order_in_memory(auth, row) {
                return Ok(true);
            }
            return Ok(self.read_scope == OrderReadScope::InterpreterTeam
                && !row.is_draft
                && self.interpreter_team_orders.contains(&row.order_id));
        }

        if self.include_preparation && row.is_repeat_preparation {
            let Some(patient) = row.patient_id else {
                return Ok(false);
            };
            if !matches!(auth.role, Role::Ceo | Role::PatientManager) {
                return Ok(false);
            }
            if let Some(&allowed) = self.repeat_patient_edit_cache.get(&patient) {
                return Ok(allowed);
            }
            let allowed = deps.has_patient_edit_access(state, auth, patient).await?;
            self.repeat_patient_edit_cache.insert(patient, allowed);
            return Ok(allowed);
        }

        Ok(self.can_access_order_in_memory(auth, row))
    }
}

pub(super) async fn ensure_order_access(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    not_found_message: &str,
    deps: &impl OrdersDeps,
) -> Result<Option<Uuid>, axum::response::Response> {
    let patient_id = sqlx::query_scalar::<_, Option<Uuid>>(
        r#"SELECT COALESCE(o.patient_id, l.converted_patient_id)
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "Failed to load order access context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order access",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, not_found_message))?;

    match can_access_order(state, auth, order_id, patient_id, deps).await? {
        true => Ok(patient_id),
        false => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
    }
}

pub(super) async fn ensure_order_ids_access(
    state: &AppState,
    auth: &AuthUser,
    order_ids: &[Uuid],
    not_found_message: &str,
    deps: &impl OrdersDeps,
) -> Result<(), axum::response::Response> {
    for order_id in order_ids {
        ensure_order_access(state, auth, *order_id, not_found_message, deps).await?;
    }
    Ok(())
}

pub(super) async fn load_sub_order_ids(
    db: &sqlx::PgPool,
    head_ids: &[Uuid],
) -> Result<Vec<Uuid>, axum::response::Response> {
    if head_ids.is_empty() {
        return Ok(Vec::new());
    }

    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM orders WHERE head_order_id = ANY($1) AND id <> ALL($1)",
    )
    .bind(head_ids)
    .fetch_all(db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load source sub-orders for access validation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order access",
        )
    })
}

pub(super) async fn ensure_order_service_patient_allowed(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    requested_patient_id: Option<Uuid>,
    deps: &impl OrdersDeps,
) -> Result<Option<Uuid>, axum::response::Response> {
    let row = sqlx::query("SELECT patient_id, order_role FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load service order patient context");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate service patient",
            )
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Order not found"))?;
    let order_patient_id: Option<Uuid> = row.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to decode service patient context",
        )
    })?;
    let Some(order_patient_id) = order_patient_id else {
        if requested_patient_id.is_some() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Lead order service cannot be assigned to a patient before conversion",
            ));
        }
        return Ok(None);
    };
    let service_patient_id = requested_patient_id.unwrap_or(order_patient_id);
    if service_patient_id == order_patient_id {
        return Ok(Some(service_patient_id));
    }

    let order_role: String = row.try_get("order_role").unwrap_or_default();
    if order_role != "main" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Cross-patient services require a MAIN order",
        ));
    }
    ensure_patient_access(state, auth, service_patient_id, deps).await?;

    let covered = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM orders grouped
               WHERE (grouped.id = $1 OR grouped.head_order_id = $1)
                 AND grouped.patient_id = $2
               UNION
               SELECT 1
               FROM appointments appointment
               WHERE appointment.order_id = $1
                 AND appointment.patient_id = $2
               UNION
               SELECT 1
               FROM patient_relations relation
               WHERE relation.relation_type IN (
                   'parent', 'mother', 'father', 'child', 'spouse', 'wife', 'husband',
                   'sibling', 'relative', 'guardian', 'ward', 'caregiver'
               )
                 AND (
                     (relation.patient_id = $3 AND relation.related_patient_id = $2)
                     OR (relation.patient_id = $2 AND relation.related_patient_id = $3)
                 )
           )"#,
    )
    .bind(order_id)
    .bind(service_patient_id)
    .bind(order_patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, patient_id = %service_patient_id, "validate MAIN order service patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate service patient",
        )
    })?;

    if covered {
        Ok(Some(service_patient_id))
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient is not covered by this MAIN order",
        ))
    }
}
