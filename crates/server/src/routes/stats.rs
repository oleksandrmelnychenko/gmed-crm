use axum::{
    Json, Router,
    extract::{Extension, Query, State},
    http::{
        HeaderValue, StatusCode,
        header::{CONTENT_DISPOSITION, CONTENT_TYPE},
    },
    response::IntoResponse,
    routing::get,
};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;

use crate::auth::middleware::AuthUser;
use crate::money::CommercialRounding;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/stats/overview", get(overview))
        .route("/stats/ceo/dashboard", get(ceo_dashboard))
        .route("/stats/my-kpis", get(my_kpis))
        .route("/stats/reports/workspace", get(reports_workspace))
        .route("/stats/reports/export", get(reports_export))
        .route("/stats/forecasting", get(forecasting_workspace))
        .route("/stats/risk-analysis", get(risk_analysis))
        .route("/stats/leads", get(leads_stats))
        .route("/stats/leads/monthly", get(leads_monthly))
        .route("/stats/leads/by-status", get(leads_by_status))
        .route("/stats/orders/by-phase", get(orders_by_phase))
        .route("/stats/appointments/upcoming", get(upcoming_appointments))
        .route("/stats/dashboard/demographics", get(dashboard_demographics))
        .route("/stats/dashboard/clinical", get(dashboard_clinical))
        .route("/stats/dashboard/operations", get(dashboard_operations))
}

#[derive(Deserialize)]
struct PeriodQuery {
    period: Option<String>,
}

#[derive(Deserialize, Default)]
struct ReportsWorkspaceQuery {
    taxonomy_node_id: Option<uuid::Uuid>,
    taxonomy_code: Option<String>,
}

#[derive(Deserialize)]
struct ReportsExportQuery {
    section: Option<String>,
    provider_id: Option<uuid::Uuid>,
    taxonomy_node_id: Option<uuid::Uuid>,
    taxonomy_code: Option<String>,
}

struct ReportTaxonomyFilter {
    node_id: Option<uuid::Uuid>,
    code: Option<String>,
}

impl ReportTaxonomyFilter {
    fn new(node_id: Option<uuid::Uuid>, code: Option<String>) -> Self {
        let code = code.and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        });

        Self { node_id, code }
    }

    fn code_param(&self) -> Option<&str> {
        self.code.as_deref()
    }
}

#[derive(Serialize)]
struct RiskAnalysisPayload {
    allowed_sections: Vec<&'static str>,
    patient_manager: Option<PatientManagerRiskPayload>,
    billing: Option<BillingRiskPayload>,
}

#[derive(Serialize)]
struct PatientManagerRiskPayload {
    summary: PatientManagerRiskSummary,
    alerts: Vec<PatientManagerRiskAlert>,
}

#[derive(Serialize)]
struct PatientManagerRiskSummary {
    total_alerts: i64,
    urgent_alerts: i64,
    high_alerts: i64,
    medium_alerts: i64,
    complex_case_alerts: i64,
    overdue_appointments: i64,
    overdue_tasks: i64,
    overdue_checklists: i64,
}

#[derive(Serialize)]
struct PatientManagerRiskAlert {
    patient_id: String,
    patient_label: String,
    severity: &'static str,
    title_key: &'static str,
    title: String,
    reason_codes: Vec<String>,
    reasons: Vec<String>,
    reason_details: Vec<RiskReasonDetail>,
    open_case_count: i64,
    open_appointment_count: i64,
    overdue_appointment_count: i64,
    open_task_count: i64,
    overdue_task_count: i64,
    overdue_checklist_count: i64,
    high_risk_label: bool,
    fall_risk_label: bool,
}

#[derive(Serialize)]
struct BillingRiskPayload {
    summary: BillingRiskSummary,
    alerts: Vec<BillingRiskAlert>,
}

#[derive(Serialize)]
struct BillingRiskSummary {
    total_alerts: i64,
    urgent_alerts: i64,
    high_alerts: i64,
    medium_alerts: i64,
    overdue_invoice_count: i64,
    outstanding_balance_total: String,
    exposure_gap_total: String,
}

#[derive(Serialize)]
struct BillingRiskAlert {
    order_id: String,
    order_number: String,
    patient_id: String,
    patient_label: String,
    severity: &'static str,
    title_key: &'static str,
    title: String,
    reason_codes: Vec<String>,
    reasons: Vec<String>,
    reason_details: Vec<RiskReasonDetail>,
    phase: String,
    package_coverage_status: String,
    overdue_invoice_count: i64,
    unpaid_advance_invoice_count: i64,
    outstanding_balance: String,
    service_gross: String,
    invoiced_total: String,
    exposure_gap: String,
}

#[derive(Clone, Serialize)]
struct RiskReasonDetail {
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    amount: Option<String>,
}

impl RiskReasonDetail {
    fn code(code: &'static str) -> Self {
        Self {
            code,
            count: None,
            amount: None,
        }
    }

    fn count(code: &'static str, count: i64) -> Self {
        Self {
            count: Some(count),
            ..Self::code(code)
        }
    }

    fn amount(code: &'static str, amount: String) -> Self {
        Self {
            amount: Some(amount),
            ..Self::code(code)
        }
    }
}

fn risk_reason_codes(details: &[RiskReasonDetail]) -> Vec<String> {
    details.iter().map(|item| item.code.to_string()).collect()
}

fn decimal_to_string(value: Decimal) -> String {
    crate::money::money_string(value)
}

fn quote_status_weight(status: &str) -> Decimal {
    match status {
        "accepted" => Decimal::ONE,
        "sent" => Decimal::new(60, 2),
        "draft" => Decimal::new(25, 2),
        _ => Decimal::ZERO,
    }
}

fn optional_decimal_to_f64(value: Option<Decimal>) -> Option<f64> {
    value.and_then(|current| current.round_commercial(2).to_f64())
}

fn percentage(value: i64, total: i64) -> Option<f64> {
    if total <= 0 {
        None
    } else {
        Some(((value as f64 / total as f64) * 100.0 * 10.0).round() / 10.0)
    }
}

fn decimal_percentage(value: Decimal, total: Decimal) -> Option<f64> {
    if total <= Decimal::ZERO {
        None
    } else {
        ((value / total) * Decimal::from(100))
            .round_commercial(1)
            .to_f64()
    }
}

async fn overview(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ReportsView) {
        return e;
    }

    let patients =
        sqlx::query_scalar!(r#"SELECT COUNT(*) AS "c!" FROM patients WHERE is_active = true"#)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
    let leads = sqlx::query_scalar!(r#"SELECT COUNT(*) AS "c!" FROM leads WHERE qualification_status NOT IN ('archived', 'converted')"#)
        .fetch_one(&state.db).await.unwrap_or(0);
    let orders = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM orders WHERE status = 'active' AND intake_state <> 'draft'",
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);
    let appointments = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "c!" FROM appointments WHERE status IN ('planned', 'confirmed')"#
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);
    let cases =
        sqlx::query_scalar!(r#"SELECT COUNT(*) AS "c!" FROM cases WHERE status != 'closed'"#)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
    let users = sqlx::query_scalar!(r#"SELECT COUNT(*) AS "c!" FROM users WHERE is_active = true"#)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);

    Json(serde_json::json!({
        "patients": patients,
        "leads": leads,
        "orders": orders,
        "appointments": appointments,
        "cases": cases,
        "users": users,
    }))
    .into_response()
}

async fn ceo_dashboard(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Ceo, Role::CeoAssistant]) {
        return resp;
    }

    let summary = match load_ceo_summary(&state).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "load ceo dashboard summary");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load CEO dashboard summary",
            );
        }
    };
    let countries = match load_ceo_countries(&state).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "load ceo dashboard countries");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load CEO dashboard countries",
            );
        }
    };
    let service_mix = match load_ceo_service_mix(&state).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "load ceo dashboard service mix");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load CEO dashboard service mix",
            );
        }
    };
    let patient_manager_kpis = match load_patient_manager_kpis(&state).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "load patient manager kpis");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient manager KPIs",
            );
        }
    };
    let interpreter_kpis = match load_interpreter_kpis(&state).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "load interpreter kpis");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter KPIs",
            );
        }
    };
    let concierge_kpis = match load_concierge_kpis(&state).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "load concierge kpis");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load concierge KPIs",
            );
        }
    };
    let provider_kpis = match load_provider_kpis(&state).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "load provider kpis");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load clinic KPIs",
            );
        }
    };

    Json(json!({
        "summary": summary,
        "countries": countries,
        "service_mix": service_mix,
        "patient_manager_kpis": patient_manager_kpis,
        "interpreter_kpis": interpreter_kpis,
        "concierge_kpis": concierge_kpis,
        "provider_kpis": provider_kpis,
    }))
    .into_response()
}

/// The `/stats/my-kpis` scorecard a caller may load: its role's preset, but
/// only when the role still holds the capability behind that preset's data.
fn my_kpis_section(auth: &AuthUser) -> Option<&'static str> {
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

async fn my_kpis(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    let user_id = auth.user_id.to_string();
    // Each scorecard is gated by the capability that opens the data it
    // aggregates, so a preset can never surface numbers the cabinet may not
    // see (finance stays with billing, medical with the care roles, and the
    // IT admin sees only technical counters).
    let Some(section) = my_kpis_section(&auth) else {
        return err(StatusCode::FORBIDDEN, "Forbidden");
    };
    let kpi_result = match section {
        "ceo" => load_ceo_summary(&state).await.map(Some),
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
        "billing" => load_billing_kpis(&state).await.map(Some),
        "sales" => load_sales_kpis(&state).await.map(Some),
        "it_admin" => load_it_admin_kpis(&state, super::users::can_see_portal_accounts(&auth))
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

async fn reports_workspace(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ReportsWorkspaceQuery>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ReportsView) {
        return resp;
    }

    let role = auth.role;
    let full_access = role.has_full_access();
    let include_clinics = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
        );
    let include_countries = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Sales
        );
    let include_service_types = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing | Role::Sales
        );
    let include_medical_providers = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing | Role::Sales
        );
    let include_provider_costs = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
        );
    let include_billing_kpis =
        full_access || matches!(role, Role::Ceo | Role::CeoAssistant | Role::Billing);
    let include_doctors = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
        );
    let include_non_medical_providers = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing | Role::Sales
        );
    let include_sales_kpis =
        full_access || matches!(role, Role::Ceo | Role::CeoAssistant | Role::Sales);
    let can_see_financial = role.can_see_financial_data();
    let taxonomy_filter = ReportTaxonomyFilter::new(query.taxonomy_node_id, query.taxonomy_code);

    let summary = match load_reports_summary(&state, can_see_financial).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "load reports summary");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load reports workspace",
            );
        }
    };

    let clinics = if include_clinics {
        match load_report_clinics(&state, can_see_financial, &taxonomy_filter).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "load report clinics");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        Vec::new()
    };
    let countries = if include_countries {
        match load_report_countries(&state, can_see_financial).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "load report countries");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        Vec::new()
    };
    let service_types = if include_service_types {
        match load_report_service_types(&state, can_see_financial).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "load report service types");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        Vec::new()
    };
    let medical_providers = if include_medical_providers {
        match load_report_medical_providers(&state, can_see_financial, &taxonomy_filter).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "load report medical providers");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        Vec::new()
    };
    let provider_costs = if include_provider_costs {
        match load_report_provider_costs(&state, None, &taxonomy_filter).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "load report provider costs");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        Vec::new()
    };
    let billing_kpis = if include_billing_kpis {
        match load_billing_kpis(&state).await {
            Ok(value) => Some(value),
            Err(e) => {
                tracing::error!(error = %e, "load billing kpis");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        None
    };
    let doctors = if include_doctors {
        match load_report_doctors(&state, can_see_financial, None, &taxonomy_filter).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "load report doctors");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        Vec::new()
    };
    let non_medical_providers = if include_non_medical_providers {
        match load_report_non_medical_providers(&state, can_see_financial, &taxonomy_filter).await {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, "load report non medical providers");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        Vec::new()
    };
    let sales_kpis = if include_sales_kpis {
        match load_sales_kpis(&state).await {
            Ok(value) => Some(value),
            Err(e) => {
                tracing::error!(error = %e, "load sales kpis");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load reports workspace",
                );
            }
        }
    } else {
        None
    };

    let mut allowed_sections = Vec::new();
    if include_clinics {
        allowed_sections.push("clinics");
    }
    if include_countries {
        allowed_sections.push("countries");
    }
    if include_service_types {
        allowed_sections.push("service_types");
    }
    if include_medical_providers {
        allowed_sections.push("medical_providers");
    }
    if include_provider_costs {
        allowed_sections.push("provider_costs");
    }
    if include_billing_kpis {
        allowed_sections.push("billing_kpis");
    }
    if include_doctors {
        allowed_sections.push("doctors");
    }
    if include_non_medical_providers {
        allowed_sections.push("non_medical_providers");
    }
    if include_sales_kpis {
        allowed_sections.push("sales_kpis");
    }

    Json(json!({
        "summary": summary,
        "allowed_sections": allowed_sections,
        "clinics": clinics,
        "countries": countries,
        "service_types": service_types,
        "medical_providers": medical_providers,
        "provider_costs": provider_costs,
        "billing_kpis": billing_kpis,
        "doctors": doctors,
        "non_medical_providers": non_medical_providers,
        "sales_kpis": sales_kpis,
        "financial_metrics_visible": can_see_financial,
    }))
    .into_response()
}

async fn reports_export(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ReportsExportQuery>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ReportsView) {
        return resp;
    }

    let section = query
        .section
        .as_deref()
        .unwrap_or("clinics")
        .trim()
        .to_lowercase();
    let role = auth.role;
    let full_access = role.has_full_access();
    let can_see_financial = role.can_see_financial_data();
    let taxonomy_filter = ReportTaxonomyFilter::new(query.taxonomy_node_id, query.taxonomy_code);

    let (filename, csv_result) = match section.as_str() {
        "clinics"
            if full_access
                || matches!(
                    role,
                    Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
                ) =>
        {
            (
                "clinic-report.csv",
                load_report_clinics(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map(export_clinics_csv),
            )
        }
        "countries"
            if full_access
                || matches!(
                    role,
                    Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Sales
                ) =>
        {
            (
                "country-report.csv",
                load_report_countries(&state, can_see_financial)
                    .await
                    .map(export_countries_csv),
            )
        }
        "service_types"
            if full_access
                || matches!(
                    role,
                    Role::Ceo
                        | Role::CeoAssistant
                        | Role::PatientManager
                        | Role::Billing
                        | Role::Sales
                ) =>
        {
            (
                "service-type-report.csv",
                load_report_service_types(&state, can_see_financial)
                    .await
                    .map(export_service_types_csv),
            )
        }
        "medical_providers"
            if full_access
                || matches!(
                    role,
                    Role::Ceo
                        | Role::CeoAssistant
                        | Role::PatientManager
                        | Role::Billing
                        | Role::Sales
                ) =>
        {
            (
                "medical-provider-report.csv",
                load_report_medical_providers(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map(export_medical_providers_csv),
            )
        }
        "provider_costs"
            if full_access
                || matches!(
                    role,
                    Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
                ) =>
        {
            (
                "provider-cost-report.csv",
                load_report_provider_costs(&state, query.provider_id, &taxonomy_filter)
                    .await
                    .map(export_provider_costs_csv),
            )
        }
        "doctors"
            if full_access
                || matches!(
                    role,
                    Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
                ) =>
        {
            (
                "doctor-report.csv",
                load_report_doctors(
                    &state,
                    can_see_financial,
                    query.provider_id,
                    &taxonomy_filter,
                )
                .await
                .map(export_doctors_csv),
            )
        }
        "non_medical_providers"
            if full_access
                || matches!(
                    role,
                    Role::Ceo
                        | Role::CeoAssistant
                        | Role::PatientManager
                        | Role::Billing
                        | Role::Sales
                ) =>
        {
            (
                "non-medical-provider-report.csv",
                load_report_non_medical_providers(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map(export_non_medical_providers_csv),
            )
        }
        "clinics"
        | "countries"
        | "service_types"
        | "medical_providers"
        | "provider_costs"
        | "doctors"
        | "non_medical_providers" => {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid report export section",
            );
        }
    };

    match csv_result {
        Ok(csv) => {
            let content_disposition =
                HeaderValue::from_str(&crate::content_disposition::attachment(filename))
                    .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
            (
                [
                    (
                        CONTENT_TYPE,
                        HeaderValue::from_static("text/csv; charset=utf-8"),
                    ),
                    (CONTENT_DISPOSITION, content_disposition),
                ],
                csv,
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, section = %section, "export reports workspace");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to export reports workspace",
            )
        }
    }
}

async fn forecasting_workspace(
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

    let quote_pipeline = if include_quote_pipeline {
        match load_forecast_quote_pipeline(&state, can_see_financial).await {
            Ok(value) => Some(value),
            Err(e) => {
                tracing::error!(error = %e, "load forecast quote pipeline");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load forecasting workspace",
                );
            }
        }
    } else {
        None
    };

    let collections = if include_collections {
        match load_forecast_collections(&state, can_see_financial).await {
            Ok(value) => Some(value),
            Err(e) => {
                tracing::error!(error = %e, "load forecast collections");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load forecasting workspace",
                );
            }
        }
    } else {
        None
    };

    let followup = if include_followup {
        match load_forecast_followup(&state).await {
            Ok(value) => Some(value),
            Err(e) => {
                tracing::error!(error = %e, "load forecast followup");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load forecasting workspace",
                );
            }
        }
    } else {
        None
    };

    let clinic_capacity = if include_clinic_capacity {
        match load_forecast_clinic_capacity(&state).await {
            Ok(value) => Some(value),
            Err(e) => {
                tracing::error!(error = %e, "load forecast clinic capacity");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load forecasting workspace",
                );
            }
        }
    } else {
        None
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

async fn risk_analysis(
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

    let patient_manager = if include_pm {
        let manager_scope = if auth.role == Role::PatientManager {
            Some(auth.user_id)
        } else {
            None
        };
        let not_denied =
            match crate::routes::patients::patient_not_denied_sql(&state, &auth, "p.id").await {
                Ok(sql) => sql,
                Err(response) => return response,
            };
        match load_patient_manager_risks(&state, manager_scope, &not_denied).await {
            Ok(value) => Some(value),
            Err(e) => {
                tracing::error!(error = %e, user_id = %auth.user_id, "load patient-manager risk analysis");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load risk analysis",
                );
            }
        }
    } else {
        None
    };

    let billing = if include_billing {
        let not_denied =
            match crate::routes::patients::patient_not_denied_sql(&state, &auth, "o.patient_id")
                .await
            {
                Ok(sql) => sql,
                Err(response) => return response,
            };
        match load_billing_risks(&state, &not_denied).await {
            Ok(value) => Some(value),
            Err(e) => {
                tracing::error!(error = %e, user_id = %auth.user_id, "load billing risk analysis");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load risk analysis",
                );
            }
        }
    } else {
        None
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

async fn leads_stats(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(q): Query<PeriodQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Sales,
    ]) {
        return e;
    }

    let period = q.period.as_deref().unwrap_or("this_month");

    let total_this = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "c!" FROM leads WHERE created_at >= date_trunc('month', now())"#
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let total_last = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "c!" FROM leads WHERE created_at >= date_trunc('month', now()) - interval '1 month' AND created_at < date_trunc('month', now())"#
    ).fetch_one(&state.db).await.unwrap_or(0);

    let qualified_this = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "c!" FROM leads WHERE qualification_status = 'qualified' AND updated_at >= date_trunc('month', now())"#
    ).fetch_one(&state.db).await.unwrap_or(0);

    let converted_this = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "c!" FROM leads WHERE qualification_status = 'converted' AND updated_at >= date_trunc('month', now())"#
    ).fetch_one(&state.db).await.unwrap_or(0);

    let total_all = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "c!" FROM leads WHERE qualification_status NOT IN ('archived')"#
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let growth_pct = if total_last > 0 {
        ((total_this - total_last) as f64 / total_last as f64 * 100.0).round() as i64
    } else {
        0
    };

    Json(serde_json::json!({
        "period": period,
        "total_this_month": total_this,
        "total_last_month": total_last,
        "growth_pct": growth_pct,
        "growth_abs": total_this - total_last,
        "qualified_this_month": qualified_this,
        "converted_this_month": converted_this,
        "total_all": total_all,
    }))
    .into_response()
}

async fn leads_monthly(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Sales,
    ]) {
        return e;
    }

    match sqlx::query!(
        r#"SELECT
            to_char(date_trunc('month', created_at), 'YYYY-MM') AS "month!",
            COUNT(*)::int AS "count!: i32"
         FROM leads
         WHERE created_at >= now() - interval '12 months'
         GROUP BY 1
         ORDER BY 1"#
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut data: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
            for r in rows {
                data.push(serde_json::json!({"month": r.month, "count": r.count}));
            }
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "leads monthly");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn leads_by_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsView) {
        return e;
    }

    match sqlx::query!(
        r#"SELECT qualification_status AS "status!", COUNT(*)::int AS "count!: i32"
         FROM leads
         GROUP BY qualification_status
         ORDER BY 2 DESC"#
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut data: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
            for r in rows {
                data.push(serde_json::json!({"status": r.status, "count": r.count}));
            }
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "leads by status");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn orders_by_phase(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
    ]) {
        return e;
    }

    match sqlx::query_as::<_, (String, i64)>(
        "SELECT phase, COUNT(*)
         FROM orders WHERE status = 'active' AND intake_state <> 'draft'
         GROUP BY phase ORDER BY 2 DESC",
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut data: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
            for r in rows {
                data.push(serde_json::json!({"phase": r.0, "count": r.1}));
            }
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "orders by phase");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn upcoming_appointments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::TeamleadInterpreter,
    ]) {
        return e;
    }

    // Row scope of the appointments list (`GET /appointments`): the same
    // `access::AppointmentScope` predicates, so a patient manager sees only
    // the visits of its own patients and the interpreter team lead only its
    // team context (QA final-C S1-C1 2026-11-13).
    let scope = crate::access::AppointmentScope::for_role(auth.role);
    // Explicit patient deny rules apply before the LIMIT, as on the card.
    let not_denied = match crate::routes::patients::patient_not_denied_sql(
        &state,
        &auth,
        "a.patient_id",
    )
    .await
    {
        Ok(sql) => sql,
        Err(response) => return response,
    };
    let sql = format!(
        r#"SELECT a.id, a.title, a.date, a.time_start, a.appointment_type,
                  a.status, a.location,
                  p.first_name, p.last_name
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           WHERE a.date >= CURRENT_DATE AND a.status IN ('planned', 'confirmed')
             AND (
                $1::boolean
                OR ($2::boolean AND a.interpreter_id = $5)
                OR ($3::boolean AND a.owner_user_id = $5)
                OR ($4::boolean AND EXISTS (
                    SELECT 1
                    FROM patient_assignments scoped_assignment
                    WHERE scoped_assignment.patient_id = a.patient_id
                      AND scoped_assignment.user_id = $5
                      AND scoped_assignment.revoked_at IS NULL
                ))
                OR ($6::boolean AND (
                    a.interpreter_id IS NOT NULL
                    OR EXISTS (
                        SELECT 1 FROM interpreter_reports team_report
                        WHERE team_report.appointment_id = a.id
                    )
                    OR {awaits_first_interpreter}
                ))
             )
             AND {not_denied}
           ORDER BY a.date, a.time_start LIMIT 10"#,
        awaits_first_interpreter = crate::access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL,
    );

    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(scope.all)
        .bind(scope.as_interpreter)
        .bind(scope.as_owner)
        .bind(scope.via_patient_assignment)
        .bind(auth.user_id)
        .bind(scope.interpreter_team)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let mut data: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
            for r in rows {
                let appointment_type: String = r.try_get("appointment_type").unwrap_or_default();
                // Same medical redaction as the appointments list.
                let blocked =
                    crate::routes::appointments::is_blocked_slot(&auth, &appointment_type);
                let first_name: String = r.try_get("first_name").unwrap_or_default();
                let last_name: String = r.try_get("last_name").unwrap_or_default();
                data.push(serde_json::json!({
                    "id": r.try_get::<uuid::Uuid, _>("id").ok(),
                    "title": if blocked {
                        "Blocked medical slot".to_string()
                    } else {
                        r.try_get::<String, _>("title").unwrap_or_default()
                    },
                    "date": r.try_get::<chrono::NaiveDate, _>("date").ok(),
                    "time_start": r
                        .try_get::<Option<chrono::NaiveTime>, _>("time_start")
                        .unwrap_or_default(),
                    "type": appointment_type,
                    "status": r.try_get::<String, _>("status").unwrap_or_default(),
                    "location": if blocked {
                        None
                    } else {
                        r.try_get::<Option<String>, _>("location").unwrap_or_default()
                    },
                    "patient_name": format!("{} {}", first_name, last_name),
                }));
            }
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "upcoming appointments");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn load_ceo_summary(state: &AppState) -> Result<Value, sqlx::Error> {
    let finance = sqlx::query(
        r#"SELECT
                COALESCE(SUM(CASE
                    WHEN status NOT IN ('draft', 'cancelled')
                     AND invoice_type <> 'advance'
                     AND UPPER(currency) = 'EUR'
                     AND issued_at >= date_trunc('month', now())
                    THEN GREATEST(total_gross - credited_amount, 0) ELSE 0 END), 0) AS invoiced_this_month,
                (
                    COALESCE((
                        SELECT SUM(CASE
                            WHEN ipt.transaction_type = 'payment' THEN ipt.amount_gross
                            ELSE -ipt.amount_gross
                        END)
                        FROM invoice_payment_transactions ipt
                        JOIN invoices inv ON inv.id = ipt.invoice_id
                        WHERE UPPER(inv.currency) = 'EUR'
                          AND ipt.payment_method <> 'credit_transfer'
                          AND ipt.received_on >= date_trunc('month', now())::date
                    ), 0)
                    - COALESCE((
                        SELECT SUM(CASE
                            WHEN irt.transaction_type = 'refund' THEN irt.amount_gross
                            ELSE -irt.amount_gross
                        END)
                        FROM invoice_refund_transactions irt
                        JOIN invoices inv ON inv.id = irt.invoice_id
                        WHERE UPPER(inv.currency) = 'EUR'
                          AND irt.payment_method <> 'credit_transfer'
                          AND irt.refunded_on >= date_trunc('month', now())::date
                    ), 0)
                    + COALESCE(SUM(CASE
                        WHEN status <> 'cancelled'
                         AND UPPER(currency) = 'EUR'
                         AND paid_at IS NOT NULL
                         AND paid_at >= date_trunc('month', now())
                         AND NOT EXISTS (
                             SELECT 1 FROM invoice_payment_transactions ipt
                             WHERE ipt.invoice_id = invoices.id
                         )
                        THEN paid_amount ELSE 0 END), 0)
                ) AS collected_this_month,
                COALESCE(SUM(CASE
                    WHEN status NOT IN ('draft', 'cancelled')
                     AND invoice_type <> 'advance'
                     AND UPPER(currency) = 'EUR'
                     AND issued_at >= date_trunc('quarter', now())
                    THEN GREATEST(total_gross - credited_amount, 0) ELSE 0 END), 0) AS invoiced_this_quarter
           FROM invoices"#,
    )
    .fetch_one(&state.db)
    .await?;
    // The one receivables definition of the company finance page.
    let outstanding_receivables =
        super::company_financials::open_patient_receivables(&state.db, "EUR").await?;

    let average_revenue_row = sqlx::query(
        r#"SELECT COALESCE(
                SUM(GREATEST(total_gross - credited_amount, 0)) / NULLIF(COUNT(DISTINCT patient_id), 0),
                0
            ) AS average_revenue_per_patient
           FROM invoices
           WHERE status NOT IN ('draft', 'cancelled')
             AND invoice_type <> 'advance'
             AND UPPER(currency) = 'EUR'"#,
    )
    .fetch_one(&state.db)
    .await?;

    let on_time_row = sqlx::query(
        r#"SELECT COALESCE(
                ROUND((
                    100.0
                    * COUNT(*) FILTER (
                        WHERE status = 'paid'
                          AND due_date IS NOT NULL
                          AND total_gross - credited_amount > 0
                          AND paid_at::date <= due_date
                    )
                    / NULLIF(COUNT(*) FILTER (
                        WHERE status = 'paid'
                          AND due_date IS NOT NULL
                          AND total_gross - credited_amount > 0
                    ), 0)
                )::numeric, 1),
                0
            ) AS on_time_payment_rate_pct
           FROM invoices"#,
    )
    .fetch_one(&state.db)
    .await?;

    let patients = sqlx::query(
        r#"SELECT
                COUNT(*) FILTER (
                    WHERE created_at >= date_trunc('month', now())
                )::bigint AS new_patients_this_month,
                COUNT(*) FILTER (WHERE is_active = true)::bigint AS active_patients_total,
                (
                    SELECT COUNT(DISTINCT patient_id)::bigint
                    FROM orders
                    WHERE status = 'active' AND intake_state <> 'draft'
                ) AS active_patients_under_care
           FROM patients"#,
    )
    .fetch_one(&state.db)
    .await?;

    let retention = sqlx::query(
        r#"WITH per_patient AS (
                SELECT patient_id, COUNT(*)::bigint AS order_count
                FROM orders
                WHERE intake_state <> 'draft'
                  AND status <> 'cancelled'
                GROUP BY patient_id
            )
            SELECT
                COUNT(*) FILTER (WHERE order_count >= 2)::bigint AS returning_patients,
                COUNT(*)::bigint AS patients_with_orders,
                COALESCE(
                    ROUND((
                        100.0 * COUNT(*) FILTER (WHERE order_count >= 2)
                        / NULLIF(COUNT(*), 0)
                    )::numeric, 1),
                    0
                ) AS retention_rate_pct
            FROM per_patient"#,
    )
    .fetch_one(&state.db)
    .await?;

    Ok(json!({
        "invoiced_this_month": decimal_to_string(
            finance
                .try_get::<Decimal, _>("invoiced_this_month")
                .unwrap_or(Decimal::ZERO)
        ),
        "collected_this_month": decimal_to_string(
            finance
                .try_get::<Decimal, _>("collected_this_month")
                .unwrap_or(Decimal::ZERO)
        ),
        "invoiced_this_quarter": decimal_to_string(
            finance
                .try_get::<Decimal, _>("invoiced_this_quarter")
                .unwrap_or(Decimal::ZERO)
        ),
        "outstanding_receivables": decimal_to_string(outstanding_receivables),
        "average_revenue_per_patient": decimal_to_string(
            average_revenue_row
                .try_get::<Decimal, _>("average_revenue_per_patient")
                .unwrap_or(Decimal::ZERO)
        ),
        "on_time_payment_rate_pct": optional_decimal_to_f64(
            on_time_row
                .try_get::<Option<Decimal>, _>("on_time_payment_rate_pct")
                .unwrap_or_default()
        ).unwrap_or(0.0),
        "new_patients_this_month": patients
            .try_get::<i64, _>("new_patients_this_month")
            .unwrap_or(0),
        "active_patients_total": patients
            .try_get::<i64, _>("active_patients_total")
            .unwrap_or(0),
        "active_patients_under_care": patients
            .try_get::<i64, _>("active_patients_under_care")
            .unwrap_or(0),
        "returning_patients": retention
            .try_get::<i64, _>("returning_patients")
            .unwrap_or(0),
        "patients_with_orders": retention
            .try_get::<i64, _>("patients_with_orders")
            .unwrap_or(0),
        "retention_rate_pct": optional_decimal_to_f64(
            retention
                .try_get::<Option<Decimal>, _>("retention_rate_pct")
                .unwrap_or_default()
        ).unwrap_or(0.0),
        "retention_definition": "patients with two or more orders divided by patients with at least one order",
    }))
}

async fn load_ceo_countries(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                COALESCE(
                    NULLIF(TRIM(residence_country), ''),
                    NULLIF(TRIM(address_country), ''),
                    NULLIF(TRIM(nationality), ''),
                    'Unknown'
                ) AS country,
                COUNT(*)::bigint AS patient_count
           FROM patients
           WHERE is_active = true
           GROUP BY 1
           ORDER BY 2 DESC, 1
           LIMIT 10"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "country": row.try_get::<String, _>("country").unwrap_or_else(|_| "Unknown".to_string()),
                "patient_count": row.try_get::<i64, _>("patient_count").unwrap_or(0),
            })
        })
        .collect())
}

async fn load_ceo_service_mix(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                CASE
                    WHEN ol.is_cost_passthrough THEN 'cost_passthrough'
                    WHEN COALESCE(p.provider_type, 'medical') = 'non_medical' THEN 'non_medical'
                    ELSE 'medical'
                END AS service_type,
                COUNT(*)::bigint AS item_count,
                -- Pass-through lines are re-billed at 0 %.
                COALESCE(
                    SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                        CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                    ))),
                    0
                ) AS gross_total
           FROM order_leistungen ol
           JOIN orders o ON o.id = ol.order_id
           LEFT JOIN providers p ON p.id = ol.provider_id
           WHERE ol.status IN ('delivered', 'approved', 'invoiced')
             AND o.status <> 'cancelled'
             AND o.intake_state <> 'draft'
             AND UPPER(COALESCE(o.currency, 'EUR')) = 'EUR'
           GROUP BY 1
           ORDER BY 2 DESC, 1"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "service_type": row.try_get::<String, _>("service_type").unwrap_or_default(),
                "item_count": row.try_get::<i64, _>("item_count").unwrap_or(0),
                "gross_total": decimal_to_string(
                    row.try_get::<Decimal, _>("gross_total").unwrap_or(Decimal::ZERO)
                ),
            })
        })
        .collect())
}

async fn load_ceo_assistant_kpis(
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

async fn load_it_admin_kpis(
    state: &AppState,
    include_portal_sessions: bool,
) -> Result<Value, sqlx::Error> {
    // One definition with /admin/health and the sessions tab of /admin/settings
    // (QA 2026-11-12 S3-4: the dashboard counted users with a session).
    let active_sessions =
        super::admin_settings::count_active_sessions(&state.db, include_portal_sessions).await?;
    let row = sqlx::query(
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
    .fetch_one(&state.db)
    .await?;

    // Technical counters only: the IT admin cabinet never aggregates patient,
    // lead, order or finance data (see docs/role-cabinets-plan-2026-09-20_ua.md).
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

async fn load_patient_manager_kpis(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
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

/// Share of submitted interpreter hours (approved + still pending) that is
/// approved. `utilization_rate_pct` compares approved report hours with the
/// scheduled length of completed visits, so it can read 100 % while a report
/// is still waiting for review; this rate drops below 100 % as soon as one is
/// pending. `None` when nothing was submitted in the window.
fn hours_approval_rate_pct(approved: Decimal, pending: Decimal) -> Option<f64> {
    let submitted = approved + pending;
    (submitted > Decimal::ZERO).then(|| {
        ((approved / submitted) * Decimal::from(100))
            .round_commercial(1)
            .to_f64()
            .unwrap_or(0.0)
    })
}

async fn load_interpreter_team_kpis(state: &AppState) -> Result<Value, sqlx::Error> {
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

async fn load_interpreter_kpis(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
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

async fn load_concierge_kpis(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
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

async fn load_billing_kpis(state: &AppState) -> Result<Value, sqlx::Error> {
    let row = sqlx::query(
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
    .fetch_one(&state.db)
    .await?;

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
    // The one receivables definition of the company finance page; open
    // advance invoices are requests and are shown apart.
    let outstanding_receivables_total =
        super::company_financials::open_patient_receivables(&state.db, "EUR").await?;
    let open_advance_requests_total =
        super::company_financials::open_advance_requests(&state.db, "EUR").await?;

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

async fn load_sales_kpis(state: &AppState) -> Result<Value, sqlx::Error> {
    // "Qualified / converted in 30 days" count the status change, not any later
    // edit of the lead: the leads list filters the same column when a counter
    // opens it (QA 2026-11-12, B S3-4).
    let summary = sqlx::query(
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
    .fetch_one(&state.db)
    .await?;

    // Stored values mix ISO codes (new leads) and free-text names (older
    // leads): "DE", "Germany", "Deutschland" are one country (QA E3-06).
    let country_rows = sqlx::query(
        r#"SELECT NULLIF(BTRIM(country), '') AS country, COUNT(*)::bigint AS lead_count
           FROM leads
           WHERE created_at >= now() - interval '90 days'
           GROUP BY 1"#,
    )
    .fetch_all(&state.db)
    .await?;
    let lead_countries = LeadCountryTally::from_rows(country_rows.iter().map(|row| {
        (
            row.try_get::<Option<String>, _>("country")
                .unwrap_or_default(),
            row.try_get::<i64, _>("lead_count").unwrap_or(0),
        )
    }));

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

/// One bar of the "top lead countries" KPI.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum LeadCountryKey {
    /// ISO 3166-1 alpha-2 code; the UI shows the localized name.
    Code(String),
    /// Stored text naming no known country, compared case-insensitively.
    Text(String),
    /// No country stored; the UI shows "not specified" in its language.
    Unspecified,
}

/// Names of countries the sanctions normaliser does not know, as older
/// leads stored them (English, German, Russian).
fn lead_country_name_code(name: &str) -> Option<&'static str> {
    Some(match name {
        "france" | "frankreich" | "франция" => "FR",
        "italy" | "italien" | "italia" | "италия" => "IT",
        "spain" | "spanien" | "españa" | "espana" | "испания" => "ES",
        "portugal" | "португалия" => "PT",
        "netherlands"
        | "the netherlands"
        | "niederlande"
        | "holland"
        | "нидерланды"
        | "голландия" => "NL",
        "belgium" | "belgien" | "бельгия" => "BE",
        "luxembourg" | "luxemburg" | "люксембург" => "LU",
        "ireland" | "irland" | "ирландия" => "IE",
        "greece" | "griechenland" | "греция" => "GR",
        "cyprus" | "zypern" | "кипр" => "CY",
        "malta" | "мальта" => "MT",
        "denmark" | "dänemark" | "дания" => "DK",
        "sweden" | "schweden" | "швеция" => "SE",
        "norway" | "norwegen" | "норвегия" => "NO",
        "finland" | "finnland" | "финляндия" => "FI",
        "iceland" | "island" | "исландия" => "IS",
        "hungary" | "ungarn" | "венгрия" => "HU",
        "romania" | "rumänien" | "румыния" => "RO",
        "bulgaria" | "bulgarien" | "болгария" => "BG",
        "slovakia" | "slowakei" | "словакия" => "SK",
        "slovenia" | "slowenien" | "словения" => "SI",
        "croatia" | "kroatien" | "хорватия" => "HR",
        "serbia" | "serbien" | "сербия" => "RS",
        "montenegro" | "черногория" => "ME",
        "bosnia and herzegovina" | "bosnien und herzegowina" | "босния и герцеговина" => {
            "BA"
        }
        "albania" | "albanien" | "албания" => "AL",
        "north macedonia" | "nordmazedonien" | "северная македония" => "MK",
        "kosovo" | "косово" => "XK",
        "liechtenstein" | "лихтенштейн" => "LI",
        "monaco" | "монако" => "MC",
        "saudi arabia" | "saudi-arabien" | "саудовская аравия" => "SA",
        "qatar" | "katar" | "катар" => "QA",
        "kuwait" | "кувейт" => "KW",
        "bahrain" | "бахрейн" => "BH",
        "oman" | "оман" => "OM",
        "iraq" | "irak" | "ирак" => "IQ",
        "jordan" | "jordanien" | "иордания" => "JO",
        "lebanon" | "libanon" | "ливан" => "LB",
        "egypt" | "ägypten" | "египет" => "EG",
        "libya" | "libyen" | "ливия" => "LY",
        "morocco" | "marokko" | "марокко" => "MA",
        "tunisia" | "tunesien" | "тунис" => "TN",
        "algeria" | "algerien" | "алжир" => "DZ",
        "nigeria" | "нигерия" => "NG",
        "india" | "indien" | "индия" => "IN",
        "pakistan" | "пакистан" => "PK",
        "japan" | "япония" => "JP",
        "south korea" | "südkorea" | "южная корея" => "KR",
        "mongolia" | "mongolei" | "монголия" => "MN",
        "canada" | "kanada" | "канада" => "CA",
        "mexico" | "mexiko" | "мексика" => "MX",
        "brazil" | "brasilien" | "бразилия" => "BR",
        "argentina" | "argentinien" | "аргентина" => "AR",
        "australia" | "australien" | "австралия" => "AU",
        "великобритания" | "англия" | "england" => "GB",
        "германия" | "фрг" => "DE",
        "австрия" | "österreich" => "AT",
        "украина" | "україна" => "UA",
        "чехия" | "czech republic" => "CZ",
        _ => return None,
    })
}

impl LeadCountryKey {
    fn of(raw: Option<&str>) -> Self {
        let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::Unspecified;
        };
        let known =
            |code: &str| crate::services::citizenships::is_country_code(code) || code == "XK";
        if value.chars().count() == 2 && known(value) {
            return Self::Code(value.to_ascii_uppercase());
        }
        if let Some(code) = crate::sanctions::normalize::country_code(value)
            && known(&code)
        {
            return Self::Code(code);
        }
        let lower = value.to_lowercase();
        if let Some(code) = lead_country_name_code(&lower) {
            return Self::Code(code.to_string());
        }
        Self::Text(lower)
    }
}

/// Lead counts per country after normalising the stored values.
struct LeadCountryTally {
    /// Key, count, and the first spelling seen (for free-text values).
    groups: Vec<(LeadCountryKey, i64, String)>,
}

impl LeadCountryTally {
    fn from_rows(rows: impl IntoIterator<Item = (Option<String>, i64)>) -> Self {
        let mut groups: Vec<(LeadCountryKey, i64, String)> = Vec::new();
        for (raw, count) in rows {
            let key = LeadCountryKey::of(raw.as_deref());
            match groups.iter_mut().find(|(existing, _, _)| *existing == key) {
                Some((_, total, _)) => *total += count,
                None => groups.push((key, count, raw.unwrap_or_default().trim().to_string())),
            }
        }
        // Most leads first; ties by code or text, "not specified" last.
        groups.sort_by(|a, b| {
            b.1.cmp(&a.1).then_with(|| {
                let rank = |key: &LeadCountryKey| match key {
                    LeadCountryKey::Code(code) => (0, code.clone()),
                    LeadCountryKey::Text(text) => (1, text.clone()),
                    LeadCountryKey::Unspecified => (2, String::new()),
                };
                rank(&a.0).cmp(&rank(&b.0))
            })
        });
        Self { groups }
    }

    /// Countries with leads; leads without a country are not a country.
    fn known_country_count(&self) -> i64 {
        self.groups
            .iter()
            .filter(|(key, _, _)| *key != LeadCountryKey::Unspecified)
            .count() as i64
    }

    /// `country` is the ISO code (null when not specified or unknown);
    /// `label` carries the stored text of a value naming no known country.
    fn top(&self, limit: usize) -> Vec<Value> {
        self.groups
            .iter()
            .take(limit)
            .map(|(key, count, spelling)| match key {
                LeadCountryKey::Code(code) => {
                    json!({ "country": code, "label": Value::Null, "lead_count": count })
                }
                LeadCountryKey::Text(_) => {
                    json!({ "country": Value::Null, "label": spelling, "lead_count": count })
                }
                LeadCountryKey::Unspecified => {
                    json!({ "country": Value::Null, "label": Value::Null, "lead_count": count })
                }
            })
            .collect()
    }
}

async fn load_provider_kpis(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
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

async fn load_reports_summary(
    state: &AppState,
    can_see_financial: bool,
) -> Result<Value, sqlx::Error> {
    let summary = sqlx::query(
        r#"SELECT
                (
                    SELECT COUNT(*)::bigint
                    FROM patients
                    WHERE is_active = true
                ) AS active_patients,
                (
                    SELECT COUNT(*)::bigint
                    FROM orders
                    WHERE status = 'active'
                      AND intake_state <> 'draft'
                ) AS active_orders,
                (
                    SELECT COUNT(*)::bigint
                    FROM providers
                    WHERE is_active = true
                      AND provider_type = 'medical'
                ) AS active_clinics,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen
                    WHERE status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_service_items,
                (
                    SELECT COALESCE(
                        SUM(order_line_net(quantity, unit_price, discount_percent) * (1 + (
                            CASE WHEN is_cost_passthrough THEN 0 ELSE vat_rate END / 100
                        ))),
                        0
                    )
                    FROM order_leistungen
                    WHERE status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_service_volume"#,
    )
    .fetch_one(&state.db)
    .await?;

    let delivered_service_volume = if can_see_financial {
        Some(decimal_to_string(
            summary
                .try_get::<Decimal, _>("delivered_service_volume")
                .unwrap_or(Decimal::ZERO),
        ))
    } else {
        None
    };

    Ok(json!({
        "active_patients": summary.try_get::<i64, _>("active_patients").unwrap_or(0),
        "active_orders": summary.try_get::<i64, _>("active_orders").unwrap_or(0),
        "active_clinics": summary.try_get::<i64, _>("active_clinics").unwrap_or(0),
        "delivered_service_items": summary.try_get::<i64, _>("delivered_service_items").unwrap_or(0),
        "delivered_service_volume": delivered_service_volume,
    }))
}

async fn load_report_clinics(
    state: &AppState,
    can_see_financial: bool,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                p.id,
                p.name,
                p.address_city,
                p.address_country,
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
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_items,
                (
                    SELECT COUNT(*)::bigint
                    FROM provider_doctor_links l
                    WHERE l.provider_id = p.id
                ) AS doctor_count,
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
                ) AS followup_completed_orders,
                (
                    SELECT ROUND(
                        AVG(
                            EXTRACT(
                                EPOCH FROM (COALESCE(ac.responded_at, ac.closed_at) - ac.created_at)
                            ) / 3600.0
                        )::numeric,
                        2
                    )
                    FROM appointment_communications ac
                    WHERE ac.provider_id = p.id
                      AND ac.target_type = 'clinic'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('answered', 'closed')
                      AND COALESCE(ac.responded_at, ac.closed_at) IS NOT NULL
                ) AS avg_response_hours,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointment_communications ac
                    WHERE ac.provider_id = p.id
                      AND ac.target_type = 'clinic'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('answered', 'closed')
                      AND COALESCE(ac.responded_at, ac.closed_at) IS NOT NULL
                ) AS response_sample_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointment_communications ac
                    WHERE ac.provider_id = p.id
                      AND ac.target_type = 'clinic'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('planned', 'sent')
                ) AS open_communication_count,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.organization_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_organization_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.service_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_service_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.infrastructure_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_infrastructure_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.price_value_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_price_value_score,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                      AND f.treatment_success = 'yes'
                ) AS treatment_success_yes_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                      AND f.treatment_success = 'partial'
                ) AS treatment_success_partial_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                      AND f.treatment_success IS NOT NULL
                ) AS treatment_success_sample_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                      AND f.complication_reported = true
                ) AS complication_count,
                (
                    SELECT ROUND(AVG(item.turnaround_hours)::numeric, 2)
                    FROM (
                        SELECT EXTRACT(
                                   EPOCH FROM (
                                       MIN(d.created_at) - (
                                           (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                           AT TIME ZONE 'Europe/Berlin'
                                       )
                                   )
                               ) / 3600.0 AS turnaround_hours
                        FROM documents d
                        JOIN appointments a ON a.id = d.appointment_id
                        WHERE a.provider_id = p.id
                          AND d.art = 'arztbrief'
                          AND d.status IN ('active', 'archived')
                          AND d.created_at >= (
                                (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin'
                          )
                        GROUP BY a.id, a.date, a.end_date, a.time_start, a.time_end
                    ) item
                ) AS avg_findings_turnaround_hours,
                (
                    SELECT COUNT(*)::bigint
                    FROM (
                        SELECT a.id
                        FROM documents d
                        JOIN appointments a ON a.id = d.appointment_id
                        WHERE a.provider_id = p.id
                          AND d.art = 'arztbrief'
                          AND d.status IN ('active', 'archived')
                          AND d.created_at >= (
                                (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin'
                          )
                        GROUP BY a.id
                    ) item
                ) AS findings_sample_count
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
                  AND n.provider_kind = p.provider_type
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
             AND (
                ($1::uuid IS NULL AND NULLIF(TRIM($2::text), '') IS NULL)
                OR EXISTS (
                    WITH RECURSIVE selected_taxonomy AS (
                        SELECT n.id
                        FROM provider_taxonomy_nodes n
                        WHERE ($1::uuid IS NOT NULL AND n.id = $1)
                           OR (
                                NULLIF(TRIM($2::text), '') IS NOT NULL
                                AND n.code = NULLIF(TRIM($2::text), '')
                           )
                        UNION ALL
                        SELECT child.id
                        FROM provider_taxonomy_nodes child
                        JOIN selected_taxonomy parent
                          ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM provider_taxonomy_assignments pta_filter
                    JOIN selected_taxonomy st
                      ON st.id = pta_filter.taxonomy_node_id
                    WHERE pta_filter.provider_id = p.id
                )
             )
           ORDER BY appointments_90d DESC, active_patients_90d DESC, p.name
           LIMIT 25"#,
    )
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_service_volume = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_service_volume")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };
            let followup_orders_total = row
                .try_get::<i64, _>("followup_orders_total")
                .unwrap_or_default();
            let followup_completed_orders = row
                .try_get::<i64, _>("followup_completed_orders")
                .unwrap_or_default();
            let treatment_success_yes_count = row
                .try_get::<i64, _>("treatment_success_yes_count")
                .unwrap_or_default();
            let treatment_success_partial_count = row
                .try_get::<i64, _>("treatment_success_partial_count")
                .unwrap_or_default();
            let treatment_success_sample_count = row
                .try_get::<i64, _>("treatment_success_sample_count")
                .unwrap_or_default();
            let complication_count = row
                .try_get::<i64, _>("complication_count")
                .unwrap_or_default();
            let feedback_count = row.try_get::<i64, _>("feedback_count").unwrap_or(0);

            json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "provider_type": row.try_get::<String, _>("provider_type").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or(0),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or(0),
                "delivered_items": row.try_get::<i64, _>("delivered_items").unwrap_or(0),
                "doctor_count": row.try_get::<i64, _>("doctor_count").unwrap_or(0),
                "feedback_count": feedback_count,
                "gross_service_volume": gross_service_volume,
                "avg_feedback_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_feedback_score").unwrap_or_default()
                ),
                "avg_treatment_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_treatment_score").unwrap_or_default()
                ),
                "avg_doctor_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_doctor_score").unwrap_or_default()
                ),
                "avg_organization_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_organization_score").unwrap_or_default()
                ),
                "avg_service_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_service_score").unwrap_or_default()
                ),
                "avg_infrastructure_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_infrastructure_score").unwrap_or_default()
                ),
                "avg_price_value_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_price_value_score").unwrap_or_default()
                ),
                "avg_response_hours": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_response_hours").unwrap_or_default()
                ),
                "avg_findings_turnaround_hours": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_findings_turnaround_hours").unwrap_or_default()
                ),
                "response_sample_count": row.try_get::<i64, _>("response_sample_count").unwrap_or(0),
                "open_communication_count": row.try_get::<i64, _>("open_communication_count").unwrap_or(0),
                "findings_sample_count": row.try_get::<i64, _>("findings_sample_count").unwrap_or(0),
                "treatment_success_yes_rate": percentage(
                    treatment_success_yes_count,
                    treatment_success_sample_count,
                ),
                "treatment_success_partial_rate": percentage(
                    treatment_success_partial_count,
                    treatment_success_sample_count,
                ),
                "complication_rate": percentage(complication_count, feedback_count),
                "followup_orders_total": followup_orders_total,
                "followup_completed_orders": followup_completed_orders,
                "followup_completion_rate": percentage(
                    followup_completed_orders,
                    followup_orders_total,
                ),
            })
        })
        .collect())
}

async fn load_report_countries(
    state: &AppState,
    can_see_financial: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"WITH patient_country AS (
                SELECT
                    id,
                    COALESCE(
                        NULLIF(TRIM(residence_country), ''),
                        NULLIF(TRIM(address_country), ''),
                        NULLIF(TRIM(nationality), ''),
                        'Unknown'
                    ) AS country
                FROM patients
                WHERE is_active = true
            )
            SELECT
                pc.country,
                COUNT(*)::bigint AS patient_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM orders o
                    JOIN patient_country pc_inner ON pc_inner.id = o.patient_id
                    WHERE pc_inner.country = pc.country
                      AND o.status = 'active'
                      AND o.intake_state <> 'draft'
                ) AS active_orders,
                (
                    SELECT COALESCE(SUM(GREATEST(i.total_gross - i.credited_amount, 0)), 0)
                    FROM invoices i
                    JOIN patient_country pc_inner ON pc_inner.id = i.patient_id
                    WHERE pc_inner.country = pc.country
                      AND i.status NOT IN ('draft', 'cancelled')
                      AND i.invoice_type <> 'advance'
                      AND UPPER(i.currency) = 'EUR'
                ) AS gross_invoiced
            FROM patient_country pc
            GROUP BY pc.country
            ORDER BY patient_count DESC, pc.country
            LIMIT 20"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_invoiced = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_invoiced")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };

            json!({
                "country": row.try_get::<String, _>("country").unwrap_or_else(|_| "Unknown".to_string()),
                "patient_count": row.try_get::<i64, _>("patient_count").unwrap_or(0),
                "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or(0),
                "gross_invoiced": gross_invoiced,
            })
        })
        .collect())
}

async fn load_report_service_types(
    state: &AppState,
    can_see_financial: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                CASE
                    WHEN ol.is_cost_passthrough THEN 'cost_passthrough'
                    WHEN COALESCE(p.provider_type, 'medical') = 'non_medical' THEN 'non_medical'
                    ELSE 'medical'
                END AS service_type,
                COUNT(*)::bigint AS item_count,
                COUNT(DISTINCT o.patient_id)::bigint AS patient_count,
                COUNT(DISTINCT ol.order_id)::bigint AS order_count,
                COALESCE(
                    SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                        CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                    ))),
                    0
                ) AS gross_total
           FROM order_leistungen ol
           LEFT JOIN providers p ON p.id = ol.provider_id
           LEFT JOIN orders o ON o.id = ol.order_id
           WHERE ol.status IN ('delivered', 'approved', 'invoiced')
           GROUP BY 1
           ORDER BY item_count DESC, service_type"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_total = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_total")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };

            json!({
                "service_type": row.try_get::<String, _>("service_type").unwrap_or_default(),
                "item_count": row.try_get::<i64, _>("item_count").unwrap_or(0),
                "patient_count": row.try_get::<i64, _>("patient_count").unwrap_or(0),
                "order_count": row.try_get::<i64, _>("order_count").unwrap_or(0),
                "gross_total": gross_total,
            })
        })
        .collect())
}

/// `can_see_financial`: without it (Sales) the provider's service volume is
/// `null` like every other amount of the reports (QA E-24, 2026-10-11).
async fn load_report_medical_providers(
    state: &AppState,
    can_see_financial: bool,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"WITH patient_country AS (
                SELECT
                    id,
                    COALESCE(
                        NULLIF(TRIM(residence_country), ''),
                        NULLIF(TRIM(address_country), ''),
                        NULLIF(TRIM(nationality), ''),
                        'Unknown'
                    ) AS country
                FROM patients
            )
            SELECT
                p.id,
                p.name,
                p.address_city,
                p.address_country,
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
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS active_orders,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_items,
                (
                    SELECT COUNT(*)::bigint
                    FROM provider_doctor_links l
                    WHERE l.provider_id = p.id
                ) AS doctor_count,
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
                    SELECT COALESCE(json_agg(item.label ORDER BY item.label), '[]'::json)
                    FROM (
                        SELECT
                            COALESCE(NULLIF(TRIM(pd.fachbereich), ''), 'provider_specialty.unknown') AS label,
                            COUNT(*) AS usage_count
                        FROM provider_doctor_links l
                        JOIN provider_doctors pd ON pd.id = l.doctor_id
                        WHERE l.provider_id = p.id
                        GROUP BY 1
                        ORDER BY usage_count DESC, label
                        LIMIT 5
                    ) item
                ) AS doctor_specialties,
                (
                    SELECT COALESCE(json_agg(item.label ORDER BY item.label), '[]'::json)
                    FROM (
                        SELECT
                            COALESCE(NULLIF(TRIM(ol.description), ''), 'order_service.unnamed') AS label,
                            COUNT(*) AS usage_count
                        FROM order_leistungen ol
                        WHERE ol.provider_id = p.id
                          AND ol.status IN ('delivered', 'approved', 'invoiced')
                        GROUP BY 1
                        ORDER BY usage_count DESC, label
                        LIMIT 5
                    ) item
                ) AS service_focus,
                (
                    SELECT COALESCE(json_agg(item.country ORDER BY item.country), '[]'::json)
                    FROM (
                        SELECT
                            pc.country,
                            COUNT(DISTINCT linked.patient_id) AS patient_count
                        FROM (
                            SELECT a.patient_id
                            FROM appointments a
                            WHERE a.provider_id = p.id
                              AND a.status <> 'cancelled'
                              AND a.date >= CURRENT_DATE - 365
                            UNION
                            SELECT o.patient_id
                            FROM order_leistungen ol
                            JOIN orders o ON o.id = ol.order_id
                            WHERE ol.provider_id = p.id
                              AND ol.status IN ('delivered', 'approved', 'invoiced')
                              AND COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) >=
                                  now() - INTERVAL '365 days'
                        ) linked
                        JOIN patient_country pc ON pc.id = linked.patient_id
                        GROUP BY pc.country
                        ORDER BY patient_count DESC, pc.country
                        LIMIT 5
                    ) item
                ) AS patient_country_mix,
                (
                    SELECT MAX(item.activity_at)
                    FROM (
                        SELECT
                            COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) AS activity_at
                        FROM order_leistungen ol
                        WHERE ol.provider_id = p.id
                          AND ol.status IN ('delivered', 'approved', 'invoiced')
                        UNION ALL
                        SELECT
                            (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin' AS activity_at
                        FROM appointments a
                        WHERE a.provider_id = p.id
                          AND a.status <> 'cancelled'
                    ) item
                ) AS last_activity_at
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
                  AND n.provider_kind = p.provider_type
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
             AND (
                ($1::uuid IS NULL AND NULLIF(TRIM($2::text), '') IS NULL)
                OR EXISTS (
                    WITH RECURSIVE selected_taxonomy AS (
                        SELECT n.id
                        FROM provider_taxonomy_nodes n
                        WHERE ($1::uuid IS NOT NULL AND n.id = $1)
                           OR (
                                NULLIF(TRIM($2::text), '') IS NOT NULL
                                AND n.code = NULLIF(TRIM($2::text), '')
                           )
                        UNION ALL
                        SELECT child.id
                        FROM provider_taxonomy_nodes child
                        JOIN selected_taxonomy parent
                          ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM provider_taxonomy_assignments pta_filter
                    JOIN selected_taxonomy st
                      ON st.id = pta_filter.taxonomy_node_id
                    WHERE pta_filter.provider_id = p.id
                )
             )
           ORDER BY gross_service_volume DESC, appointments_90d DESC, p.name
           LIMIT 30"#,
    )
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or_default(),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or_default(),
                "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or_default(),
                "delivered_items": row.try_get::<i64, _>("delivered_items").unwrap_or_default(),
                "doctor_count": row.try_get::<i64, _>("doctor_count").unwrap_or_default(),
                "gross_service_volume": can_see_financial.then(|| decimal_to_string(
                    row.try_get::<Decimal, _>("gross_service_volume").unwrap_or(Decimal::ZERO)
                )),
                "doctor_specialties": row.try_get::<Value, _>("doctor_specialties").unwrap_or_else(|_| json!([])),
                "service_focus": row.try_get::<Value, _>("service_focus").unwrap_or_else(|_| json!([])),
                "patient_country_mix": row.try_get::<Value, _>("patient_country_mix").unwrap_or_else(|_| json!([])),
                "last_activity_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("last_activity_at").ok().map(|value| value.to_rfc3339()),
            })
        })
        .collect())
}

async fn load_report_provider_costs(
    state: &AppState,
    provider_filter: Option<uuid::Uuid>,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"WITH scoped AS (
                SELECT
                    p.id AS provider_id,
                    p.name AS provider_name,
                    p.address_city,
                    p.address_country,
                    primary_taxonomy.id AS taxonomy_node_id,
                    primary_taxonomy.code AS taxonomy_node_code,
                    primary_taxonomy.name_de AS taxonomy_node_name_de,
                    primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                    COALESCE(NULLIF(TRIM(ol.description), ''), 'order_service.unnamed') AS service_label,
                    (order_line_net(1, ol.unit_price, ol.discount_percent) * (1 + (
                        CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                    )))::numeric AS unit_gross,
                    COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) AS effective_at
                FROM order_leistungen ol
                JOIN providers p ON p.id = ol.provider_id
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
                      AND n.provider_kind = p.provider_type
                      AND n.is_active = TRUE
                    ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                    LIMIT 1
                ) primary_taxonomy ON TRUE
                WHERE ol.status IN ('delivered', 'approved', 'invoiced')
                  AND p.provider_type = 'medical'
                  AND ($1::uuid IS NULL OR p.id = $1)
                  AND (
                    ($2::uuid IS NULL AND NULLIF(TRIM($3::text), '') IS NULL)
                    OR EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE ($2::uuid IS NOT NULL AND n.id = $2)
                               OR (
                                    NULLIF(TRIM($3::text), '') IS NOT NULL
                                    AND n.code = NULLIF(TRIM($3::text), '')
                               )
                            UNION ALL
                            SELECT child.id
                            FROM provider_taxonomy_nodes child
                            JOIN selected_taxonomy parent
                              ON child.parent_id = parent.id
                        )
                        SELECT 1
                        FROM provider_taxonomy_assignments pta_filter
                        JOIN selected_taxonomy st
                          ON st.id = pta_filter.taxonomy_node_id
                        WHERE pta_filter.provider_id = p.id
                    )
                  )
            ),
            summary AS (
                SELECT
                    provider_id,
                    provider_name,
                    address_city,
                    address_country,
                    taxonomy_node_id,
                    taxonomy_node_code,
                    taxonomy_node_name_de,
                    taxonomy_node_name_ru,
                    service_label,
                    COUNT(*)::bigint AS sample_count,
                    MIN(effective_at) AS first_recorded_at,
                    MAX(effective_at) AS last_recorded_at,
                    ROUND(MIN(unit_gross)::numeric, 2) AS min_unit_gross,
                    ROUND(MAX(unit_gross)::numeric, 2) AS max_unit_gross,
                    ROUND(AVG(unit_gross)::numeric, 2) AS avg_unit_gross
                FROM scoped
                GROUP BY
                    provider_id,
                    provider_name,
                    address_city,
                    address_country,
                    taxonomy_node_id,
                    taxonomy_node_code,
                    taxonomy_node_name_de,
                    taxonomy_node_name_ru,
                    service_label
            ),
            latest AS (
                SELECT DISTINCT ON (provider_id, service_label)
                    provider_id,
                    service_label,
                    ROUND(unit_gross::numeric, 2) AS latest_unit_gross
                FROM scoped
                ORDER BY provider_id, service_label, effective_at DESC, unit_gross DESC
            ),
            earliest AS (
                SELECT DISTINCT ON (provider_id, service_label)
                    provider_id,
                    service_label,
                    ROUND(unit_gross::numeric, 2) AS earliest_unit_gross
                FROM scoped
                ORDER BY provider_id, service_label, effective_at ASC, unit_gross ASC
            ),
            monthly AS (
                SELECT
                    provider_id,
                    service_label,
                    date_trunc('month', effective_at) AS month_bucket,
                    ROUND(AVG(unit_gross)::numeric, 2) AS avg_unit_gross,
                    COUNT(*)::bigint AS sample_count
                FROM scoped
                GROUP BY provider_id, service_label, date_trunc('month', effective_at)
            ),
            monthly_ranked AS (
                SELECT
                    provider_id,
                    service_label,
                    month_bucket,
                    avg_unit_gross,
                    sample_count,
                    ROW_NUMBER() OVER (
                        PARTITION BY provider_id, service_label
                        ORDER BY month_bucket DESC
                    ) AS month_rank
                FROM monthly
            ),
            trends AS (
                SELECT
                    provider_id,
                    service_label,
                    COALESCE(
                        jsonb_agg(
                            jsonb_build_object(
                                'month',
                                to_char(month_bucket, 'YYYY-MM'),
                                'avg_unit_gross',
                                avg_unit_gross,
                                'sample_count',
                                sample_count
                            )
                            ORDER BY month_bucket DESC
                        ) FILTER (WHERE month_rank <= 6),
                        '[]'::jsonb
                    ) AS trend_points
                FROM monthly_ranked
                GROUP BY provider_id, service_label
            )
            SELECT
                s.provider_id,
                s.provider_name,
                s.address_city,
                s.address_country,
                s.taxonomy_node_id,
                s.taxonomy_node_code,
                s.taxonomy_node_name_de,
                s.taxonomy_node_name_ru,
                s.service_label,
                s.sample_count,
                s.first_recorded_at,
                s.last_recorded_at,
                s.min_unit_gross,
                s.max_unit_gross,
                s.avg_unit_gross,
                l.latest_unit_gross,
                e.earliest_unit_gross,
                COALESCE(t.trend_points, '[]'::jsonb) AS trend_points
            FROM summary s
            JOIN latest l
              ON l.provider_id = s.provider_id
             AND l.service_label = s.service_label
            JOIN earliest e
              ON e.provider_id = s.provider_id
             AND e.service_label = s.service_label
            LEFT JOIN trends t
              ON t.provider_id = s.provider_id
             AND t.service_label = s.service_label
            ORDER BY s.last_recorded_at DESC, s.provider_name, s.service_label
            LIMIT 60"#,
    )
    .bind(provider_filter)
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let earliest_unit_gross = row
                .try_get::<Decimal, _>("earliest_unit_gross")
                .unwrap_or(Decimal::ZERO);
            let latest_unit_gross = row
                .try_get::<Decimal, _>("latest_unit_gross")
                .unwrap_or(Decimal::ZERO);
            let change_pct = if earliest_unit_gross > Decimal::ZERO {
                ((latest_unit_gross - earliest_unit_gross) / earliest_unit_gross * Decimal::from(100))
                    .round_commercial(2)
                    .to_f64()
            } else {
                None
            };

            json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("provider_id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "service_label": row.try_get::<String, _>("service_label").unwrap_or_default(),
                "sample_count": row.try_get::<i64, _>("sample_count").unwrap_or_default(),
                "first_recorded_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("first_recorded_at").ok().map(|value| value.to_rfc3339()),
                "last_recorded_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("last_recorded_at").ok().map(|value| value.to_rfc3339()),
                "earliest_unit_gross": decimal_to_string(earliest_unit_gross),
                "latest_unit_gross": decimal_to_string(latest_unit_gross),
                "avg_unit_gross": decimal_to_string(
                    row.try_get::<Decimal, _>("avg_unit_gross").unwrap_or(Decimal::ZERO)
                ),
                "min_unit_gross": decimal_to_string(
                    row.try_get::<Decimal, _>("min_unit_gross").unwrap_or(Decimal::ZERO)
                ),
                "max_unit_gross": decimal_to_string(
                    row.try_get::<Decimal, _>("max_unit_gross").unwrap_or(Decimal::ZERO)
                ),
                "change_pct": change_pct,
                "trend_points": row.try_get::<Value, _>("trend_points").unwrap_or_else(|_| json!([])),
            })
        })
        .collect())
}

async fn load_report_doctors(
    state: &AppState,
    can_see_financial: bool,
    provider_filter: Option<uuid::Uuid>,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                pd.id,
                l.provider_id,
                pd.name,
                pd.title,
                pd.fachbereich,
                COALESCE((
                    SELECT jsonb_agg(
                        jsonb_build_object(
                            'id', ms.id,
                            'code', ms.code,
                            'name_en', ms.name_en,
                            'name_de', ms.name_de,
                            'name_ru', ms.name_ru,
                            'is_active', ms.is_active,
                            'sort_order', ms.sort_order,
                            'is_primary', ds.is_primary
                        )
                        ORDER BY ds.is_primary DESC, ms.sort_order, ms.name_de, ms.name_en
                    )
                    FROM provider_doctor_specializations ds
                    JOIN medical_specializations ms ON ms.id = ds.specialization_id
                    WHERE ds.doctor_id = pd.id
                      AND ms.deleted_at IS NULL
                ), '[]'::jsonb) AS specializations,
                p.name AS provider_name,
                p.address_city,
                p.address_country,
                primary_taxonomy.id AS taxonomy_node_id,
                primary_taxonomy.code AS taxonomy_node_code,
                primary_taxonomy.name_de AS taxonomy_node_name_de,
                primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                (
                    SELECT COUNT(DISTINCT a.patient_id)::bigint
                    FROM appointments a
                    WHERE a.doctor_id = pd.id
                      AND a.provider_id = l.provider_id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS active_patients_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.doctor_id = pd.id
                      AND a.provider_id = l.provider_id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS appointments_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen ol
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_items,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS active_orders,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS feedback_count,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_treatment_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.doctor_score, f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_doctor_score,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    JOIN order_followup_flows off ON off.order_id = ol.order_id
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS followup_orders_total,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    JOIN order_followup_flows off ON off.order_id = ol.order_id
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                      AND off.doctor_followup_status IN ('completed', 'not_required')
                      AND off.followup_1w_status IN ('completed', 'not_required')
                      AND off.followup_1m_status IN ('completed', 'not_required')
                      AND off.followup_6m_status IN ('completed', 'not_required')
                      AND off.package_end_status IN ('completed', 'not_required')
                      AND off.results_handoff_status = 'completed'
                ) AS followup_completed_orders,
                (
                    SELECT ROUND(
                        AVG(
                            EXTRACT(
                                EPOCH FROM (COALESCE(ac.responded_at, ac.closed_at) - ac.created_at)
                            ) / 3600.0
                        )::numeric,
                        2
                    )
                    FROM appointment_communications ac
                    WHERE ac.doctor_id = pd.id
                      AND COALESCE(ac.provider_id, pd.provider_id) = l.provider_id
                      AND ac.target_type = 'doctor'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('answered', 'closed')
                      AND COALESCE(ac.responded_at, ac.closed_at) IS NOT NULL
                ) AS avg_response_hours,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointment_communications ac
                    WHERE ac.doctor_id = pd.id
                      AND COALESCE(ac.provider_id, pd.provider_id) = l.provider_id
                      AND ac.target_type = 'doctor'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('answered', 'closed')
                      AND COALESCE(ac.responded_at, ac.closed_at) IS NOT NULL
                ) AS response_sample_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointment_communications ac
                    WHERE ac.doctor_id = pd.id
                      AND COALESCE(ac.provider_id, pd.provider_id) = l.provider_id
                      AND ac.target_type = 'doctor'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('planned', 'sent')
                ) AS open_communication_count,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.organization_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_organization_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.service_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_service_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.infrastructure_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_infrastructure_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.price_value_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_price_value_score,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                      AND f.treatment_success = 'yes'
                ) AS treatment_success_yes_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                      AND f.treatment_success = 'partial'
                ) AS treatment_success_partial_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                      AND f.treatment_success IS NOT NULL
                ) AS treatment_success_sample_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                      AND f.complication_reported = true
                ) AS complication_count,
                (
                    SELECT ROUND(AVG(item.turnaround_hours)::numeric, 2)
                    FROM (
                        SELECT EXTRACT(
                                   EPOCH FROM (
                                       MIN(d.created_at) - (
                                           (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                           AT TIME ZONE 'Europe/Berlin'
                                       )
                                   )
                               ) / 3600.0 AS turnaround_hours
                        FROM documents d
                        JOIN appointments a ON a.id = d.appointment_id
                        WHERE a.doctor_id = pd.id
                          AND a.provider_id = l.provider_id
                          AND d.art = 'arztbrief'
                          AND d.status IN ('active', 'archived')
                          AND d.created_at >= (
                                (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin'
                          )
                        GROUP BY a.id, a.date, a.end_date, a.time_start, a.time_end
                    ) item
                ) AS avg_findings_turnaround_hours,
                (
                    SELECT COUNT(*)::bigint
                    FROM (
                        SELECT a.id
                        FROM documents d
                        JOIN appointments a ON a.id = d.appointment_id
                        WHERE a.doctor_id = pd.id
                          AND a.provider_id = l.provider_id
                          AND d.art = 'arztbrief'
                          AND d.status IN ('active', 'archived')
                          AND d.created_at >= (
                                (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin'
                          )
                        GROUP BY a.id
                    ) item
                ) AS findings_sample_count,
                (
                    SELECT COALESCE(
                        SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                            CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                        ))),
                        0
                    )
                    FROM order_leistungen ol
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS gross_service_volume
           FROM provider_doctor_links l
           JOIN provider_doctors pd ON pd.id = l.doctor_id
           JOIN providers p ON p.id = l.provider_id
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
                  AND n.provider_kind = p.provider_type
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
             AND ($1::uuid IS NULL OR l.provider_id = $1)
             AND (
                ($2::uuid IS NULL AND NULLIF(TRIM($3::text), '') IS NULL)
                OR EXISTS (
                    WITH RECURSIVE selected_taxonomy AS (
                        SELECT n.id
                        FROM provider_taxonomy_nodes n
                        WHERE ($2::uuid IS NOT NULL AND n.id = $2)
                           OR (
                                NULLIF(TRIM($3::text), '') IS NOT NULL
                                AND n.code = NULLIF(TRIM($3::text), '')
                           )
                        UNION ALL
                        SELECT child.id
                        FROM provider_taxonomy_nodes child
                        JOIN selected_taxonomy parent
                          ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM provider_taxonomy_assignments pta_filter
                    JOIN selected_taxonomy st
                      ON st.id = pta_filter.taxonomy_node_id
                    WHERE pta_filter.provider_id = p.id
                )
             )
           ORDER BY appointments_90d DESC, delivered_items DESC, pd.name
           LIMIT 50"#,
    )
    .bind(provider_filter)
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_service_volume = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_service_volume")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };
            let followup_orders_total = row
                .try_get::<i64, _>("followup_orders_total")
                .unwrap_or_default();
            let followup_completed_orders = row
                .try_get::<i64, _>("followup_completed_orders")
                .unwrap_or_default();
            let treatment_success_yes_count = row
                .try_get::<i64, _>("treatment_success_yes_count")
                .unwrap_or_default();
            let treatment_success_partial_count = row
                .try_get::<i64, _>("treatment_success_partial_count")
                .unwrap_or_default();
            let treatment_success_sample_count = row
                .try_get::<i64, _>("treatment_success_sample_count")
                .unwrap_or_default();
            let complication_count = row
                .try_get::<i64, _>("complication_count")
                .unwrap_or_default();
            let feedback_count = row.try_get::<i64, _>("feedback_count").unwrap_or(0);

            json!({
                "doctor_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "provider_id": row.try_get::<uuid::Uuid, _>("provider_id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "title": row.try_get::<Option<String>, _>("title").unwrap_or_default(),
                "fachbereich": row.try_get::<Option<String>, _>("fachbereich").unwrap_or_default(),
                "specializations": row.try_get::<Value, _>("specializations").unwrap_or_else(|_| json!([])),
                "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or(0),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or(0),
                "delivered_items": row.try_get::<i64, _>("delivered_items").unwrap_or(0),
                "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or(0),
                "feedback_count": feedback_count,
                "avg_treatment_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_treatment_score").unwrap_or_default()
                ),
                "avg_doctor_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_doctor_score").unwrap_or_default()
                ),
                "avg_organization_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_organization_score").unwrap_or_default()
                ),
                "avg_service_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_service_score").unwrap_or_default()
                ),
                "avg_infrastructure_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_infrastructure_score").unwrap_or_default()
                ),
                "avg_price_value_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_price_value_score").unwrap_or_default()
                ),
                "avg_response_hours": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_response_hours").unwrap_or_default()
                ),
                "avg_findings_turnaround_hours": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_findings_turnaround_hours").unwrap_or_default()
                ),
                "response_sample_count": row.try_get::<i64, _>("response_sample_count").unwrap_or(0),
                "open_communication_count": row.try_get::<i64, _>("open_communication_count").unwrap_or(0),
                "findings_sample_count": row.try_get::<i64, _>("findings_sample_count").unwrap_or(0),
                "treatment_success_yes_rate": percentage(
                    treatment_success_yes_count,
                    treatment_success_sample_count,
                ),
                "treatment_success_partial_rate": percentage(
                    treatment_success_partial_count,
                    treatment_success_sample_count,
                ),
                "complication_rate": percentage(complication_count, feedback_count),
                "followup_orders_total": followup_orders_total,
                "followup_completed_orders": followup_completed_orders,
                "followup_completion_rate": percentage(
                    followup_completed_orders,
                    followup_orders_total,
                ),
                "gross_service_volume": gross_service_volume,
            })
        })
        .collect())
}

async fn load_report_non_medical_providers(
    state: &AppState,
    can_see_financial: bool,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                p.id,
                p.name,
                p.address_city,
                p.address_country,
                p.internal_rating,
                p.internal_rating_note,
                COALESCE(p.taxonomy_attributes, '{}'::jsonb) AS taxonomy_attributes,
                primary_taxonomy.id AS taxonomy_node_id,
                primary_taxonomy.code AS taxonomy_node_code,
                primary_taxonomy.name_de AS taxonomy_node_name_de,
                primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                COALESCE(taxonomy_path.path, '[]'::json) AS taxonomy_path,
                taxonomy_path.path_label AS taxonomy_path_label,
                (
                    SELECT COUNT(*)::bigint
                    FROM service_catalog s
                    WHERE s.provider_id = p.id
                ) AS service_count,
                (
                    SELECT COUNT(DISTINCT patient_id)::bigint
                    FROM (
                        SELECT a.patient_id
                        FROM appointments a
                        WHERE a.provider_id = p.id
                          AND a.status <> 'cancelled'
                          AND a.date >= CURRENT_DATE - 90
                        UNION
                        SELECT cs.patient_id
                        FROM concierge_services cs
                        WHERE cs.provider_id = p.id
                          AND cs.created_at >= now() - INTERVAL '90 days'
                        UNION
                        SELECT o.patient_id
                        FROM order_leistungen ol
                        JOIN orders o ON o.id = ol.order_id
                        WHERE ol.provider_id = p.id
                          AND ol.status IN ('delivered', 'approved', 'invoiced')
                          AND ol.created_at >= now() - INTERVAL '90 days'
                    ) linked_patients
                ) AS active_patients_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.appointment_type = 'non_medical'
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS appointments_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                      AND cs.created_at >= now() - INTERVAL '90 days'
                ) AS concierge_requests_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                      AND cs.status IN ('planned', 'booked', 'confirmed', 'in_service')
                ) AS open_concierge_requests,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                      AND cs.status = 'completed'
                      AND COALESCE(cs.completed_at, cs.updated_at, cs.created_at) >= now() - INTERVAL '90 days'
                ) AS completed_concierge_requests_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_items,
                (
                    SELECT COUNT(DISTINCT COALESCE(NULLIF(TRIM(cs.vendor_name), ''), cs.title))::bigint
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                ) AS vendor_count,
                (
                    SELECT COALESCE(json_agg(item.label ORDER BY item.label), '[]'::json)
                    FROM (
                        SELECT DISTINCT label
                        FROM (
                            SELECT s.service_name AS label
                            FROM service_catalog s
                            WHERE s.provider_id = p.id
                            UNION
                            SELECT 'concierge_service_kind.' || cs.service_kind AS label
                            FROM concierge_services cs
                            WHERE cs.provider_id = p.id
                        ) labels
                        WHERE label IS NOT NULL AND TRIM(label) <> ''
                        ORDER BY label
                        LIMIT 5
                    ) item
                ) AS service_focus,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.concierge_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_concierge_score,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS feedback_count,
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
                ) AS gross_service_volume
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
                  AND n.provider_kind = 'non_medical'
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           LEFT JOIN LATERAL (
                WITH RECURSIVE ancestors AS (
                    SELECT
                        n.id,
                        n.parent_id,
                        n.code,
                        n.name_de,
                        n.name_ru,
                        0 AS depth
                    FROM provider_taxonomy_nodes n
                    WHERE n.id = primary_taxonomy.id
                    UNION ALL
                    SELECT
                        parent.id,
                        parent.parent_id,
                        parent.code,
                        parent.name_de,
                        parent.name_ru,
                        child.depth + 1
                    FROM provider_taxonomy_nodes parent
                    JOIN ancestors child
                      ON child.parent_id = parent.id
                )
                SELECT
                    COALESCE(
                        json_agg(
                            json_build_object(
                                'id', id,
                                'code', code,
                                'name_de', name_de,
                                'name_ru', name_ru
                            )
                            ORDER BY depth DESC
                        ),
                        '[]'::json
                    ) AS path,
                    string_agg(name_de, ' / ' ORDER BY depth DESC) AS path_label
                FROM ancestors
           ) taxonomy_path ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'non_medical'
             AND (
                ($1::uuid IS NULL AND NULLIF(TRIM($2::text), '') IS NULL)
                OR EXISTS (
                    WITH RECURSIVE selected_taxonomy AS (
                        SELECT n.id
                        FROM provider_taxonomy_nodes n
                        WHERE ($1::uuid IS NOT NULL AND n.id = $1)
                           OR (
                                NULLIF(TRIM($2::text), '') IS NOT NULL
                                AND n.code = NULLIF(TRIM($2::text), '')
                           )
                        UNION ALL
                        SELECT child.id
                        FROM provider_taxonomy_nodes child
                        JOIN selected_taxonomy parent
                          ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM provider_taxonomy_assignments pta_filter
                    JOIN selected_taxonomy st
                      ON st.id = pta_filter.taxonomy_node_id
                    WHERE pta_filter.provider_id = p.id
                )
             )
           ORDER BY concierge_requests_90d DESC, appointments_90d DESC, p.name
           LIMIT 25"#,
    )
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_service_volume = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_service_volume")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };

            json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "taxonomy_path": row.try_get::<Value, _>("taxonomy_path").unwrap_or_else(|_| json!([])),
                "taxonomy_path_label": row.try_get::<Option<String>, _>("taxonomy_path_label").unwrap_or_default(),
                "taxonomy_attributes": row.try_get::<Value, _>("taxonomy_attributes").unwrap_or_else(|_| json!({})),
                "internal_rating": row.try_get::<Option<f64>, _>("internal_rating").unwrap_or_default(),
                "internal_rating_note": row.try_get::<Option<String>, _>("internal_rating_note").unwrap_or_default(),
                "service_count": row.try_get::<i64, _>("service_count").unwrap_or(0),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or(0),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or(0),
                "concierge_requests_90d": row.try_get::<i64, _>("concierge_requests_90d").unwrap_or(0),
                "open_concierge_requests": row.try_get::<i64, _>("open_concierge_requests").unwrap_or(0),
                "completed_concierge_requests_90d": row.try_get::<i64, _>("completed_concierge_requests_90d").unwrap_or(0),
                "delivered_items": row.try_get::<i64, _>("delivered_items").unwrap_or(0),
                "vendor_count": row.try_get::<i64, _>("vendor_count").unwrap_or(0),
                "service_focus": row.try_get::<Value, _>("service_focus").unwrap_or_else(|_| json!([])),
                "avg_concierge_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_concierge_score").unwrap_or_default()
                ),
                "feedback_count": row.try_get::<i64, _>("feedback_count").unwrap_or(0),
                "gross_service_volume": gross_service_volume,
            })
        })
        .collect())
}

async fn load_forecast_quote_pipeline(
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

async fn load_forecast_collections(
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

async fn load_forecast_followup(state: &AppState) -> Result<Value, sqlx::Error> {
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

async fn load_forecast_clinic_capacity(state: &AppState) -> Result<Value, sqlx::Error> {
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

/// A spreadsheet runs a cell that starts with `=`, `+`, `-`, `@`, tab or CR as
/// a formula: such text gets a leading apostrophe (as in the personnel
/// export). A plain signed number ("-12.50") stays numeric.
fn neutralise_csv_formula(value: &str) -> String {
    let plain_number = value.strip_prefix(['+', '-']).is_some_and(|rest| {
        rest.starts_with(|ch: char| ch.is_ascii_digit())
            && rest
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',')
    });
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) && !plain_number {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

fn csv_escape(value: &str) -> String {
    let value = neutralise_csv_formula(value);
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

fn csv_row(values: &[String]) -> String {
    values
        .iter()
        .map(|value| csv_escape(value))
        .collect::<Vec<_>>()
        .join(",")
}

fn export_clinics_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "clinic".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_name".to_string(),
        "doctor_count".to_string(),
        "patients_90d".to_string(),
        "appointments_90d".to_string(),
        "delivered_items".to_string(),
        "feedback".to_string(),
        "treatment_score".to_string(),
        "doctor_score".to_string(),
        "organization_score".to_string(),
        "service_score".to_string(),
        "infrastructure_score".to_string(),
        "price_value_score".to_string(),
        "treatment_success_yes_rate".to_string(),
        "treatment_success_partial_rate".to_string(),
        "complication_rate".to_string(),
        "avg_response_hours".to_string(),
        "avg_findings_turnaround_hours".to_string(),
        "findings_sample_count".to_string(),
        "response_sample_count".to_string(),
        "open_communication_count".to_string(),
        "followup_completed_orders".to_string(),
        "followup_orders_total".to_string(),
        "followup_completion_rate".to_string(),
        "gross_service_volume".to_string(),
    ])];

    for row in rows {
        lines.push(csv_row(&[
            row["name"].as_str().unwrap_or_default().to_string(),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_name_de"]
                .as_str()
                .or_else(|| row["taxonomy_node_name_ru"].as_str())
                .unwrap_or_default()
                .to_string(),
            row["doctor_count"].as_i64().unwrap_or_default().to_string(),
            row["active_patients_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["appointments_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["delivered_items"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["avg_feedback_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_treatment_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_doctor_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_organization_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_service_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_infrastructure_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_price_value_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["treatment_success_yes_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["treatment_success_partial_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["complication_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_response_hours"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_findings_turnaround_hours"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["findings_sample_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["response_sample_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["open_communication_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_completed_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_orders_total"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_completion_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["gross_service_volume"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

fn export_countries_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "country".to_string(),
        "active_patients".to_string(),
        "active_orders".to_string(),
        "gross_invoiced".to_string(),
    ])];

    for row in rows {
        lines.push(csv_row(&[
            row["country"].as_str().unwrap_or_default().to_string(),
            row["patient_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["active_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["gross_invoiced"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

fn export_service_types_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "service_type".to_string(),
        "items".to_string(),
        "patients".to_string(),
        "orders".to_string(),
        "gross_total".to_string(),
    ])];

    for row in rows {
        lines.push(csv_row(&[
            row["service_type"].as_str().unwrap_or_default().to_string(),
            row["item_count"].as_i64().unwrap_or_default().to_string(),
            row["patient_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["order_count"].as_i64().unwrap_or_default().to_string(),
            row["gross_total"].as_str().unwrap_or_default().to_string(),
        ]));
    }

    lines.join("\n")
}

fn export_medical_providers_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "provider".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_name".to_string(),
        "active_patients_90d".to_string(),
        "appointments_90d".to_string(),
        "active_orders".to_string(),
        "delivered_items".to_string(),
        "doctor_count".to_string(),
        "gross_service_volume".to_string(),
        "doctor_specialties".to_string(),
        "service_focus".to_string(),
        "patient_country_mix".to_string(),
        "last_activity_at".to_string(),
    ])];

    for row in rows {
        let doctor_specialties = row["doctor_specialties"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();
        let service_focus = row["service_focus"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();
        let patient_country_mix = row["patient_country_mix"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();

        lines.push(csv_row(&[
            row["name"].as_str().unwrap_or_default().to_string(),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_name_de"]
                .as_str()
                .or_else(|| row["taxonomy_node_name_ru"].as_str())
                .unwrap_or_default()
                .to_string(),
            row["active_patients_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["appointments_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["active_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["delivered_items"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["doctor_count"].as_i64().unwrap_or_default().to_string(),
            row["gross_service_volume"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            doctor_specialties,
            service_focus,
            patient_country_mix,
            row["last_activity_at"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

fn export_provider_costs_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "provider".to_string(),
        "service".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_name".to_string(),
        "sample_count".to_string(),
        "first_recorded_at".to_string(),
        "last_recorded_at".to_string(),
        "earliest_unit_gross".to_string(),
        "latest_unit_gross".to_string(),
        "avg_unit_gross".to_string(),
        "min_unit_gross".to_string(),
        "max_unit_gross".to_string(),
        "change_pct".to_string(),
        "trend_points".to_string(),
    ])];

    for row in rows {
        let trend_points = row["trend_points"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        format!(
                            "{}:{}",
                            item["month"].as_str().unwrap_or_default(),
                            item["avg_unit_gross"]
                                .as_str()
                                .map(str::to_string)
                                .unwrap_or_else(|| item["avg_unit_gross"].to_string())
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();

        lines.push(csv_row(&[
            row["provider_name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["service_label"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_name_de"]
                .as_str()
                .or_else(|| row["taxonomy_node_name_ru"].as_str())
                .unwrap_or_default()
                .to_string(),
            row["sample_count"].as_i64().unwrap_or_default().to_string(),
            row["first_recorded_at"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["last_recorded_at"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["earliest_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["latest_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["avg_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["min_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["max_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["change_pct"]
                .as_f64()
                .map(|value| format!("{value:.2}"))
                .unwrap_or_default(),
            trend_points,
        ]));
    }

    lines.join("\n")
}

fn report_specializations_label(row: &Value) -> String {
    let mut labels: Vec<String> = Vec::new();
    if let Some(items) = row["specializations"].as_array() {
        for item in items {
            let label = item["name_de"]
                .as_str()
                .or_else(|| item["name_ru"].as_str())
                .or_else(|| item["name_en"].as_str())
                .or_else(|| item["code"].as_str())
                .unwrap_or_default()
                .trim();
            if label.is_empty() || labels.iter().any(|existing| existing.as_str() == label) {
                continue;
            }
            labels.push(label.to_string());
        }
    }
    if labels.is_empty() {
        row["fachbereich"].as_str().unwrap_or_default().to_string()
    } else {
        labels.join(", ")
    }
}

fn export_doctors_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "clinic".to_string(),
        "doctor".to_string(),
        "title".to_string(),
        "specialty".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_name".to_string(),
        "patients_90d".to_string(),
        "appointments_90d".to_string(),
        "active_orders".to_string(),
        "delivered_items".to_string(),
        "feedback_count".to_string(),
        "treatment_score".to_string(),
        "doctor_score".to_string(),
        "organization_score".to_string(),
        "service_score".to_string(),
        "infrastructure_score".to_string(),
        "price_value_score".to_string(),
        "treatment_success_yes_rate".to_string(),
        "treatment_success_partial_rate".to_string(),
        "complication_rate".to_string(),
        "avg_response_hours".to_string(),
        "avg_findings_turnaround_hours".to_string(),
        "findings_sample_count".to_string(),
        "response_sample_count".to_string(),
        "open_communication_count".to_string(),
        "followup_completed_orders".to_string(),
        "followup_orders_total".to_string(),
        "followup_completion_rate".to_string(),
        "gross_service_volume".to_string(),
    ])];

    for row in rows {
        lines.push(csv_row(&[
            row["provider_name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["name"].as_str().unwrap_or_default().to_string(),
            row["title"].as_str().unwrap_or_default().to_string(),
            report_specializations_label(&row),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_name_de"]
                .as_str()
                .or_else(|| row["taxonomy_node_name_ru"].as_str())
                .unwrap_or_default()
                .to_string(),
            row["active_patients_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["appointments_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["active_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["delivered_items"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["feedback_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["avg_treatment_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_doctor_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_organization_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_service_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_infrastructure_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_price_value_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["treatment_success_yes_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["treatment_success_partial_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["complication_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_response_hours"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_findings_turnaround_hours"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["findings_sample_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["response_sample_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["open_communication_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_completed_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_orders_total"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_completion_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["gross_service_volume"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

fn export_non_medical_providers_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "provider".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_path".to_string(),
        "internal_rating".to_string(),
        "taxonomy_attributes".to_string(),
        "service_count".to_string(),
        "service_focus".to_string(),
        "patients_90d".to_string(),
        "appointments_90d".to_string(),
        "concierge_requests_90d".to_string(),
        "open_concierge_requests".to_string(),
        "completed_concierge_requests_90d".to_string(),
        "delivered_items".to_string(),
        "vendor_count".to_string(),
        "feedback_count".to_string(),
        "concierge_score".to_string(),
        "gross_service_volume".to_string(),
    ])];

    for row in rows {
        let service_focus = row["service_focus"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();
        let taxonomy_attributes = row["taxonomy_attributes"]
            .as_object()
            .filter(|attributes| !attributes.is_empty())
            .map(|_| row["taxonomy_attributes"].to_string())
            .unwrap_or_default();

        lines.push(csv_row(&[
            row["name"].as_str().unwrap_or_default().to_string(),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_path_label"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["internal_rating"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            taxonomy_attributes,
            row["service_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            service_focus,
            row["active_patients_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["appointments_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["concierge_requests_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["open_concierge_requests"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["completed_concierge_requests_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["delivered_items"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["vendor_count"].as_i64().unwrap_or_default().to_string(),
            row["feedback_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["avg_concierge_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["gross_service_volume"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

fn risk_severity_rank(value: &str) -> i32 {
    match value {
        "urgent" => 3,
        "high" => 2,
        "medium" => 1,
        _ => 0,
    }
}

async fn load_patient_manager_risks(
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

async fn load_billing_risks(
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

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

/* ───────────────────────── Dashboard (deep analytics) ─────────────────────────
   Three consolidated endpoints, each with `?period=7d|30d|90d|12m|all`.
   Period is applied to the "created_at"-ish column per table.
*/

fn dashboard_period_clause(period: &Option<String>, col: &str) -> String {
    match period.as_deref().unwrap_or("30d") {
        "7d" => format!(" AND {col} >= NOW() - INTERVAL '7 days'"),
        "30d" => format!(" AND {col} >= NOW() - INTERVAL '30 days'"),
        "90d" => format!(" AND {col} >= NOW() - INTERVAL '90 days'"),
        "12m" => format!(" AND {col} >= NOW() - INTERVAL '12 months'"),
        _ => String::new(), // "all" or unknown → no time filter
    }
}

/// The period clause plus the caller's explicit patient deny rules over
/// `patient_col`, so every dashboard count leaves a denied patient out.
async fn dashboard_clause(
    state: &AppState,
    auth: &AuthUser,
    period: &Option<String>,
    date_col: &str,
    patient_col: &str,
) -> Result<String, axum::response::Response> {
    let not_denied =
        crate::routes::patients::patient_not_denied_sql(state, auth, patient_col).await?;
    Ok(format!(
        "{} AND {not_denied}",
        dashboard_period_clause(period, date_col)
    ))
}

fn dashboard_roles() -> [Role; 6] {
    [
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Billing,
        Role::Sales,
    ]
}

/// Who reads `cases.hauptanfragegrund` on the dashboard: the roles that read
/// the clinical record. Mirrors `can_read_clinical_record` in
/// `routes/patients.rs`: `patients.medical.view`, and never the interpreter
/// or its team lead.
fn can_read_case_reasons(auth: &AuthUser) -> bool {
    role_reads_case_reasons(auth.role)
}

fn role_reads_case_reasons(role: Role) -> bool {
    role.can(Capability::PatientsMedicalView)
        && !matches!(role, Role::Interpreter | Role::TeamleadInterpreter)
}

async fn dashboard_demographics(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(q): Query<PeriodQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&dashboard_roles()) {
        return e;
    }

    let clause = match dashboard_clause(&state, &auth, &q.period, "created_at", "patients.id").await
    {
        Ok(clause) => clause,
        Err(response) => return response,
    };

    let by_country = load_patients_by_country(&state, &clause)
        .await
        .unwrap_or_default();
    let by_age_group = load_patients_by_age(&state, &clause)
        .await
        .unwrap_or_default();
    let by_gender = load_patients_by_gender(&state, &clause)
        .await
        .unwrap_or_else(|_| json!({}));
    let by_insurance = load_patients_by_insurance(&state, &clause)
        .await
        .unwrap_or_else(|_| json!({}));
    let top_languages = load_top_languages(&state, &clause)
        .await
        .unwrap_or_default();
    let total = load_patients_count(&state, &clause).await.unwrap_or(0);

    Json(json!({
        "period": q.period.as_deref().unwrap_or("30d"),
        "total": total,
        "by_country": by_country,
        "by_age_group": by_age_group,
        "by_gender": by_gender,
        "by_insurance": by_insurance,
        "top_languages": top_languages,
    }))
    .into_response()
}

async fn dashboard_clinical(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(q): Query<PeriodQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&dashboard_roles()) {
        return e;
    }

    let clause =
        match dashboard_clause(&state, &auth, &q.period, "created_at", "cases.patient_id").await {
            Ok(clause) => clause,
            Err(response) => return response,
        };

    // The main request reason is free text from the case anamnesis, part of
    // the clinical record: the other dashboard roles get no reasons.
    let top_case_reasons = if can_read_case_reasons(&auth) {
        let assigned_to =
            crate::access::requires_patient_assignment(auth.role).then_some(auth.user_id);
        load_top_case_reasons(&state, &clause, assigned_to)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let cases_by_status = load_cases_by_status(&state, &clause)
        .await
        .unwrap_or_else(|_| json!({}));
    let mut service_mix = load_ceo_service_mix(&state).await.unwrap_or_default();
    // Company turnover is a finance figure: a role without the finance right
    // (Sales, interpreter team lead) gets the counts and no amount (RBAC
    // matrix: "роль без фінансового доступу не отримує жодної суми").
    if !auth.role.can_see_financial_data() {
        blank_money_field(&mut service_mix, "gross_total");
    }
    let avg_case_duration_days = load_avg_case_duration(&state, &clause).await.unwrap_or(0.0);

    Json(json!({
        "period": q.period.as_deref().unwrap_or("30d"),
        "top_case_reasons": top_case_reasons,
        "cases_by_status": cases_by_status,
        "service_mix": service_mix,
        "avg_case_duration_days": avg_case_duration_days,
    }))
    .into_response()
}

async fn dashboard_operations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(q): Query<PeriodQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&dashboard_roles()) {
        return e;
    }

    // Appointments use `date` (DATE); orders use `created_at`.
    let clauses = async {
        Ok::<_, axum::response::Response>((
            dashboard_clause(&state, &auth, &q.period, "date", "appointments.patient_id").await?,
            dashboard_clause(&state, &auth, &q.period, "created_at", "orders.patient_id").await?,
            dashboard_clause(&state, &auth, &q.period, "a.date", "a.patient_id").await?,
        ))
    }
    .await;
    let (apt_clause, order_clause, provider_clause) = match clauses {
        Ok(clauses) => clauses,
        Err(response) => return response,
    };

    let appointments_by_status = load_appointments_by_status(&state, &apt_clause)
        .await
        .unwrap_or_else(|_| json!({}));
    let appointments_heatmap = load_appointments_heatmap(&state, &apt_clause)
        .await
        .unwrap_or_default();
    let mut orders_by_phase_valued = load_orders_by_phase_valued(&state, &order_clause)
        .await
        .unwrap_or_default();
    // Same rule as the service mix: order value only with the finance right.
    if !auth.role.can_see_financial_data() {
        blank_money_field(&mut orders_by_phase_valued, "value_eur");
    }
    let top_providers = load_top_providers(&state, &provider_clause)
        .await
        .unwrap_or_default();

    Json(json!({
        "period": q.period.as_deref().unwrap_or("30d"),
        "appointments_by_status": appointments_by_status,
        "appointments_heatmap": appointments_heatmap,
        "orders_by_phase_valued": orders_by_phase_valued,
        "top_providers": top_providers,
    }))
    .into_response()
}

/// Replaces one money field of every row by `null`; the row and its counts stay.
fn blank_money_field(rows: &mut [Value], field: &str) {
    for row in rows.iter_mut() {
        if let Some(object) = row.as_object_mut() {
            object.insert(field.to_string(), Value::Null);
        }
    }
}

/* ── Demographics loaders ── */

async fn load_patients_by_country(
    state: &AppState,
    clause: &str,
) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        r#"SELECT
                COALESCE(
                    NULLIF(TRIM(residence_country), ''),
                    NULLIF(TRIM(nationality), ''),
                    'Unknown'
                ) AS country,
                COUNT(*)::bigint AS c
           FROM patients
           WHERE is_active = true {clause}
           GROUP BY 1
           ORDER BY 2 DESC, 1
           LIMIT 10"#,
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "country": r.try_get::<String, _>("country").unwrap_or_else(|_| "Unknown".to_string()),
                "count": r.try_get::<i64, _>("c").unwrap_or(0),
            })
        })
        .collect())
}

async fn load_patients_by_age(state: &AppState, clause: &str) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        r#"WITH bucketed AS (
                SELECT
                    CASE
                        WHEN EXTRACT(YEAR FROM AGE(birth_date))::int < 18 THEN '<18'
                        WHEN EXTRACT(YEAR FROM AGE(birth_date))::int < 35 THEN '18-34'
                        WHEN EXTRACT(YEAR FROM AGE(birth_date))::int < 50 THEN '35-49'
                        WHEN EXTRACT(YEAR FROM AGE(birth_date))::int < 65 THEN '50-64'
                        ELSE '65+'
                    END AS grp
                FROM patients
                WHERE is_active = true {clause}
            )
            SELECT grp, COUNT(*)::bigint AS c
            FROM bucketed
            GROUP BY grp
            ORDER BY
                CASE grp
                    WHEN '<18' THEN 0
                    WHEN '18-34' THEN 1
                    WHEN '35-49' THEN 2
                    WHEN '50-64' THEN 3
                    ELSE 4
                END"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "group": r.try_get::<String, _>("grp").unwrap_or_default(),
                "count": r.try_get::<i64, _>("c").unwrap_or(0),
            })
        })
        .collect())
}

async fn load_patients_by_gender(state: &AppState, clause: &str) -> Result<Value, sqlx::Error> {
    let sql = format!(
        r#"SELECT gender, COUNT(*)::bigint AS c
           FROM patients
           WHERE is_active = true {clause}
           GROUP BY 1"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    let mut result = json!({ "male": 0, "female": 0, "diverse": 0 });
    for r in rows {
        let g: String = r.try_get::<String, _>("gender").unwrap_or_default();
        let c: i64 = r.try_get::<i64, _>("c").unwrap_or(0);
        if !g.is_empty() {
            result[g] = json!(c);
        }
    }
    Ok(result)
}

async fn load_patients_by_insurance(state: &AppState, clause: &str) -> Result<Value, sqlx::Error> {
    let sql = format!(
        r#"SELECT COALESCE(insurance_type, 'unknown') AS t, COUNT(*)::bigint AS c
           FROM patients
           WHERE is_active = true {clause}
           GROUP BY 1"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    let mut result =
        json!({ "private": 0, "public": 0, "self_pay": 0, "foreign": 0, "unknown": 0 });
    for r in rows {
        let t: String = r
            .try_get::<String, _>("t")
            .unwrap_or_else(|_| "unknown".to_string());
        let c: i64 = r.try_get::<i64, _>("c").unwrap_or(0);
        result[t] = json!(c);
    }
    Ok(result)
}

async fn load_top_languages(state: &AppState, clause: &str) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        r#"SELECT lang, COUNT(*)::bigint AS c FROM (
                SELECT UNNEST(languages) AS lang
                FROM patients
                WHERE is_active = true {clause}
            ) x
            WHERE TRIM(COALESCE(lang, '')) <> ''
            GROUP BY 1
            ORDER BY 2 DESC, 1
            LIMIT 8"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "language": r.try_get::<String, _>("lang").unwrap_or_default(),
                "count": r.try_get::<i64, _>("c").unwrap_or(0),
            })
        })
        .collect())
}

async fn load_patients_count(state: &AppState, clause: &str) -> Result<i64, sqlx::Error> {
    let sql =
        format!(r#"SELECT COUNT(*)::bigint AS c FROM patients WHERE is_active = true {clause}"#);
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_one(&state.db)
        .await?;
    Ok(row.try_get::<i64, _>("c").unwrap_or(0))
}

/* ── Clinical loaders ── */

/// `assigned_to`: a role inside the assignment model (patient manager) reads
/// the free-text reasons of its own patients' cases only (QA final-C sibling
/// audit 2026-11-13).
async fn load_top_case_reasons(
    state: &AppState,
    clause: &str,
    assigned_to: Option<uuid::Uuid>,
) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        r#"SELECT NULLIF(TRIM(hauptanfragegrund), '') AS reason, COUNT(*)::bigint AS c
           FROM cases
           WHERE hauptanfragegrund IS NOT NULL
             AND TRIM(hauptanfragegrund) <> '' {clause}
             AND ($1::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM patient_assignments scoped_assignment
                 WHERE scoped_assignment.patient_id = cases.patient_id
                   AND scoped_assignment.user_id = $1
                   AND scoped_assignment.revoked_at IS NULL
             ))
           GROUP BY 1
           ORDER BY 2 DESC
           LIMIT 10"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(assigned_to)
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let reason = r.try_get::<Option<String>, _>("reason").ok().flatten()?;
            let c = r.try_get::<i64, _>("c").unwrap_or(0);
            Some(json!({ "reason": reason, "count": c }))
        })
        .collect())
}

async fn load_cases_by_status(state: &AppState, clause: &str) -> Result<Value, sqlx::Error> {
    let sql = format!(
        r#"SELECT status, COUNT(*)::bigint AS c
           FROM cases
           WHERE 1=1 {clause}
           GROUP BY 1"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    let mut result = json!({ "open": 0, "in_progress": 0, "closed": 0 });
    for r in rows {
        let s: String = r.try_get::<String, _>("status").unwrap_or_default();
        let c: i64 = r.try_get::<i64, _>("c").unwrap_or(0);
        if !s.is_empty() {
            result[s] = json!(c);
        }
    }
    Ok(result)
}

async fn load_avg_case_duration(state: &AppState, clause: &str) -> Result<f64, sqlx::Error> {
    let sql = format!(
        r#"SELECT COALESCE(
                AVG(EXTRACT(EPOCH FROM (updated_at - created_at)) / 86400.0),
                0.0
           )::float8 AS d
           FROM cases
           WHERE status = 'closed' {clause}"#
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_one(&state.db)
        .await?;
    Ok(row.try_get::<f64, _>("d").unwrap_or(0.0))
}

/* ── Operations loaders ── */

async fn load_appointments_by_status(state: &AppState, clause: &str) -> Result<Value, sqlx::Error> {
    let sql = format!(
        r#"SELECT status, COUNT(*)::bigint AS c
           FROM appointments
           WHERE 1=1 {clause}
           GROUP BY 1"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    let mut result = json!({
        "planned": 0,
        "confirmed": 0,
        "in_progress": 0,
        "completed": 0,
        "cancelled": 0,
    });
    for r in rows {
        let s: String = r.try_get::<String, _>("status").unwrap_or_default();
        let c: i64 = r.try_get::<i64, _>("c").unwrap_or(0);
        if !s.is_empty() {
            result[s] = json!(c);
        }
    }
    Ok(result)
}

async fn load_appointments_heatmap(
    state: &AppState,
    clause: &str,
) -> Result<Vec<Value>, sqlx::Error> {
    // Buckets: dow (0=Sun..6=Sat), hour (0..23) based on time_start
    let sql = format!(
        r#"SELECT
                EXTRACT(DOW FROM date)::int AS dow,
                COALESCE(EXTRACT(HOUR FROM time_start)::int, 9) AS hour,
                COUNT(*)::bigint AS c
           FROM appointments
           WHERE status <> 'cancelled' {clause}
           GROUP BY 1, 2
           ORDER BY 1, 2"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "dow": r.try_get::<i32, _>("dow").unwrap_or(0),
                "hour": r.try_get::<i32, _>("hour").unwrap_or(0),
                "count": r.try_get::<i64, _>("c").unwrap_or(0),
            })
        })
        .collect())
}

async fn load_orders_by_phase_valued(
    state: &AppState,
    clause: &str,
) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        r#"SELECT
                phase,
                COUNT(*)::bigint AS c,
                COALESCE(
                    SUM(
                        CASE
                            WHEN UPPER(COALESCE(currency, 'EUR')) = 'EUR'
                                THEN COALESCE(total_actual, total_estimated, 0)
                            ELSE 0
                        END
                    ),
                    0
                ) AS value_sum
           FROM orders
           WHERE status <> 'cancelled' AND intake_state <> 'draft' {clause}
           GROUP BY 1
           ORDER BY
                CASE phase
                    WHEN 'discovery' THEN 0
                    WHEN 'intake' THEN 1
                    WHEN 'execution' THEN 2
                    WHEN 'closure' THEN 3
                    WHEN 'followup' THEN 4
                    ELSE 5
                END"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "phase": r.try_get::<String, _>("phase").unwrap_or_default(),
                "count": r.try_get::<i64, _>("c").unwrap_or(0),
                "value_eur": decimal_to_string(
                    r.try_get::<Decimal, _>("value_sum").unwrap_or(Decimal::ZERO)
                ),
            })
        })
        .collect())
}

async fn load_top_providers(state: &AppState, clause: &str) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        r#"SELECT
                p.id::text AS id,
                p.name AS name,
                p.provider_type,
                primary_taxonomy.id AS taxonomy_node_id,
                primary_taxonomy.code AS taxonomy_node_code,
                primary_taxonomy.name_de AS taxonomy_node_name_de,
                primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                COUNT(DISTINCT a.patient_id)::bigint AS patient_count,
                COUNT(a.id)::bigint AS appointment_count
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
           JOIN appointments a ON a.provider_id = p.id
           WHERE a.status <> 'cancelled' {clause}
           GROUP BY
                p.id,
                p.name,
                p.provider_type,
                primary_taxonomy.id,
                primary_taxonomy.code,
                primary_taxonomy.name_de,
                primary_taxonomy.name_ru
           ORDER BY appointment_count DESC, patient_count DESC
           LIMIT 10"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.try_get::<String, _>("id").unwrap_or_default(),
                "name": r.try_get::<String, _>("name").unwrap_or_default(),
                "provider_type": r.try_get::<String, _>("provider_type").unwrap_or_default(),
                "taxonomy_node_id": r.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": r.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": r.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": r.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "patient_count": r.try_get::<i64, _>("patient_count").unwrap_or(0),
                "appointment_count": r.try_get::<i64, _>("appointment_count").unwrap_or(0),
            })
        })
        .collect())
}

#[cfg(test)]
mod lead_country_tests {
    use super::*;

    #[test]
    fn codes_and_names_of_one_country_are_one_bar() {
        let tally = LeadCountryTally::from_rows([
            (Some("Germany".to_string()), 13),
            (Some("DE".to_string()), 5),
            (Some("deutschland".to_string()), 1),
            (None, 2),
            (Some("  ".to_string()), 1),
            (Some("China".to_string()), 2),
            (Some("Polen".to_string()), 2),
            (Some("Frankreich".to_string()), 1),
            (Some("FR".to_string()), 1),
            (Some("Atlantis".to_string()), 1),
            (Some("atlantis".to_string()), 1),
        ]);
        // "Not specified" sorts by its count like every other bar; ties go
        // codes first, then free text.
        assert_eq!(
            tally.top(10),
            vec![
                json!({ "country": "DE", "label": null, "lead_count": 19 }),
                json!({ "country": null, "label": null, "lead_count": 3 }),
                json!({ "country": "CN", "label": null, "lead_count": 2 }),
                json!({ "country": "FR", "label": null, "lead_count": 2 }),
                json!({ "country": "PL", "label": null, "lead_count": 2 }),
                json!({ "country": null, "label": "Atlantis", "lead_count": 2 }),
            ]
        );
        assert_eq!(tally.known_country_count(), 5);
        assert_eq!(tally.top(1).len(), 1);
    }

    #[test]
    fn lead_country_keys_follow_iso_codes() {
        assert_eq!(
            LeadCountryKey::of(Some("ua")),
            LeadCountryKey::Code("UA".to_string())
        );
        assert_eq!(
            LeadCountryKey::of(Some("Украина")),
            LeadCountryKey::Code("UA".to_string())
        );
        assert_eq!(
            LeadCountryKey::of(Some("XX")),
            LeadCountryKey::Text("xx".to_string())
        );
        assert_eq!(LeadCountryKey::of(Some("")), LeadCountryKey::Unspecified);
        assert_eq!(LeadCountryKey::of(None), LeadCountryKey::Unspecified);
    }
}

#[cfg(test)]
mod hours_approval_rate_tests {
    use super::*;

    #[test]
    fn a_pending_report_keeps_the_approval_rate_below_one_hundred_percent() {
        assert_eq!(
            hours_approval_rate_pct(Decimal::from(2), Decimal::ZERO),
            Some(100.0)
        );
        assert_eq!(
            hours_approval_rate_pct(Decimal::from(2), Decimal::from(2)),
            Some(50.0)
        );
        assert_eq!(
            hours_approval_rate_pct(Decimal::ZERO, Decimal::new(15, 1)),
            Some(0.0)
        );
        assert_eq!(hours_approval_rate_pct(Decimal::ZERO, Decimal::ZERO), None);
    }
}

#[cfg(test)]
mod csv_escape_tests {
    use super::{csv_escape, csv_row};

    #[test]
    fn text_that_starts_a_formula_is_neutralised() {
        assert_eq!(csv_escape("=1+1"), "'=1+1");
        assert_eq!(csv_escape("=SUM(A1,A2)"), "\"'=SUM(A1,A2)\"");
        assert_eq!(csv_escape("+49 170 1"), "'+49 170 1");
        assert_eq!(
            csv_escape("-2+3+cmd|' /C calc'!A0"),
            "'-2+3+cmd|' /C calc'!A0"
        );
        assert_eq!(csv_escape("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(csv_escape("\t=1"), "'\t=1");
        assert_eq!(csv_escape("\r=1"), "\"'\r=1\"");
    }

    #[test]
    fn numbers_and_plain_text_are_unchanged() {
        assert_eq!(
            csv_row(&[
                "Klinik A".to_string(),
                "-12.50".to_string(),
                "-3".to_string(),
                "4.5".to_string(),
                "=cmd".to_string(),
            ]),
            "Klinik A,-12.50,-3,4.5,'=cmd"
        );
        assert_eq!(csv_escape("Muster, Anna"), "\"Muster, Anna\"");
    }
}

#[cfg(test)]
mod case_reason_access_tests {
    use super::role_reads_case_reasons;
    use gmed_domain::role::Role;

    #[test]
    fn only_clinical_record_readers_get_the_case_reasons() {
        for role in [Role::Ceo, Role::CeoAssistant, Role::PatientManager] {
            assert!(role_reads_case_reasons(role), "{role:?}");
        }
        for role in [
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::Billing,
            Role::Sales,
            Role::Concierge,
            Role::ItAdmin,
        ] {
            assert!(!role_reads_case_reasons(role), "{role:?}");
        }
    }
}
