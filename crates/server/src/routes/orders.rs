use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use std::str::FromStr;
use uuid::Uuid;

use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding};
use crate::routes::invoices::{payer, service_reversal};
use crate::services::contracting_party;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use sqlx::Row;

pub(crate) mod basket;
mod budget;
pub(crate) mod client_terms;
mod incoming_invoices;
pub(crate) mod line_tax;
mod line_terms;
mod pipeline;
mod unassigned_invoices;
mod visit_drafts;
mod visit_invoices;

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(incoming_invoices::router())
        .merge(unassigned_invoices::router())
        .merge(budget::router())
        .merge(pipeline::router())
        .merge(visit_invoices::router())
        .merge(visit_drafts::router())
        .route("/me/followup-milestones", get(list_my_followup_milestones))
        .route("/orders", get(list_orders).post(create_order))
        .route("/orders/debt-management", get(list_debt_management_queue))
        .route("/orders/{order_id}", get(get_order))
        .route("/orders/{order_id}/economics", get(get_order_economics))
        .route("/orders/{order_id}/status", post(update_status))
        .route(
            "/orders/{order_id}/cancellation-preview",
            get(preview_order_cancellation),
        )
        .route(
            "/orders/{order_id}/debt-management",
            post(update_debt_management),
        )
        .route("/orders/{order_id}/phase", post(update_phase))
        .route(
            "/orders/{order_id}/execution-flow",
            post(update_execution_flow),
        )
        .route(
            "/orders/{order_id}/followup-flow",
            post(update_followup_flow),
        )
        .route(
            "/orders/{order_id}/planning-preparation",
            post(update_planning_preparation),
        )
        .route(
            "/orders/{order_id}/process-gates",
            post(update_process_gates),
        )
        .route(
            "/orders/{order_id}/leistungen",
            get(list_leistungen).post(add_leistung),
        )
        .route(
            "/orders/{order_id}/basket",
            get(basket::list_basket).post(basket::create_basket_item),
        )
        .route(
            "/orders/{order_id}/basket/{leistung_id}",
            axum::routing::patch(basket::update_basket_item).delete(basket::delete_basket_item),
        )
        .route(
            "/orders/{order_id}/basket/{leistung_id}/split",
            post(basket::split_basket_item),
        )
        .route(
            "/orders/{order_id}/leistungen/sync-lead-wizard",
            post(sync_lead_wizard_leistungen),
        )
        .route(
            "/orders/{order_id}/external-invoices",
            get(list_external_invoices).post(create_external_invoice),
        )
        .route(
            "/external-invoices/company",
            post(create_company_external_invoice),
        )
        .route(
            "/patients/{patient_id}/external-invoices",
            post(create_patient_external_invoice),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/update",
            post(update_external_invoice),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/allocations",
            get(get_external_invoice_allocations).post(create_external_invoice_allocation),
        )
        .route(
            "/orders/{order_id}/external-invoices/{external_invoice_id}/allocations/{allocation_id}/reverse",
            post(reverse_external_invoice_allocation),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/approve",
            post(approve_leistung),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/deliver",
            post(deliver_leistung),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/service-date",
            post(set_leistung_service_date),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/planned-cost",
            post(update_leistung_planned_cost),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/cancel",
            post(cancel_leistung),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/terms",
            post(line_terms::update_leistung_terms),
        )
        .route(
            "/orders/{order_id}/leistungen/{leistung_id}/cancellation-preview",
            get(leistung_cancellation_preview),
        )
        .route(
            "/orders/{order_id}/amendments",
            get(list_order_amendments).post(create_order_amendment),
        )
        .route(
            "/orders/{order_id}/amendments/{amendment_id}/decision",
            post(decide_order_amendment),
        )
        .route(
            "/orders/{order_id}/amendments/{amendment_id}/billing-line",
            post(bill_order_amendment),
        )
        .route(
            "/orders/{order_id}/group",
            get(get_order_group).post(group_order),
        )
        .route("/orders/{order_id}/ungroup", post(ungroup_order))
        .route("/orders/{order_id}/merge", post(merge_orders))
        .route("/orders/{order_id}/payer", post(set_order_payer))
        .route(
            "/orders/{order_id}/contracting-party",
            get(get_order_contracting_party).post(set_order_contracting_party),
        )
        .route(
            "/orders/{order_id}/commercial-basis",
            post(update_order_commercial_basis),
        )
}

#[derive(Deserialize)]
struct CreateOrderRequest {
    patient_id: Option<Uuid>,
    contract_id: Option<Uuid>,
    needs_description: Option<String>,
    source_lead_id: Option<Uuid>,
    case_id: Option<Uuid>,
    date_from: Option<String>,
    date_to: Option<String>,
    prepayment_required: Option<bool>,
    prepayment_amount: Option<String>,
    prepayment_due_at: Option<String>,
}

/// A required prepayment set when the order is created.
#[derive(Debug, PartialEq)]
struct CreateOrderPrepayment {
    amount: rust_decimal::Decimal,
    due_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// Reads the prepayment of a new order like the order wizard: a required
/// prepayment needs a positive amount (rounded to cents); the due date is
/// optional. A new order has no services yet, so the quote created later must
/// cover the amount (`create_quote` refuses a smaller total).
fn parse_create_order_prepayment(
    required: Option<bool>,
    amount: Option<&str>,
    due_at: Option<&str>,
) -> Result<Option<CreateOrderPrepayment>, axum::response::Response> {
    if required != Some(true) {
        return Ok(None);
    }
    let maximum = rust_decimal::Decimal::new(999_999_999_999, 2);
    let amount = match amount.map(str::trim).filter(|value| !value.is_empty()) {
        None => {
            return Err(coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "prepayment_amount_required",
                "Enter the prepayment amount",
            ));
        }
        Some(raw) => match raw.parse::<rust_decimal::Decimal>() {
            Ok(value) if value.round_cents() > rust_decimal::Decimal::ZERO && value <= maximum => {
                value.round_cents()
            }
            _ => {
                return Err(coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "prepayment_amount_invalid",
                    "prepayment_amount must be a positive decimal",
                ));
            }
        },
    };
    let due_at = match due_at.map(str::trim).filter(|value| !value.is_empty()) {
        None => None,
        Some(value) => match chrono::DateTime::parse_from_rfc3339(value) {
            Ok(date) => Some(date.with_timezone(&chrono::Utc)),
            Err(_) => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "prepayment_due_at must be an ISO date and time with timezone",
                ));
            }
        },
    };
    Ok(Some(CreateOrderPrepayment { amount, due_at }))
}

#[derive(sqlx::FromRow)]
struct CreatedOrderRow {
    id: Uuid,
    order_number: String,
    created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize)]
struct UpdateOrderCommercialBasisRequest {
    contract_id: Option<Uuid>,
    total_estimated: Option<String>,
    signed_patient: Option<bool>,
    signed_agency: Option<bool>,
    prepayment_required: Option<bool>,
    prepayment_amount: Option<String>,
    prepayment_due_at: Option<String>,
    needs_description: Option<String>,
    date_from: Option<String>,
    date_to: Option<String>,
    /// Confirms that moving the programme period or changing the prepayment
    /// of an order the client signed resets the order signatures (QA C3-01,
    /// `client_terms.rs`).
    #[serde(default)]
    confirm_signature_reset: bool,
}

#[derive(Deserialize)]
struct PhaseRequest {
    phase: String,
    note: Option<String>,
}

#[derive(Deserialize)]
struct StatusRequest {
    status: String,
    note: Option<String>,
    /// Required when cancelling: why the order is cancelled.
    reason: Option<String>,
}

#[derive(Deserialize)]
struct UpdateOrderProcessGatesRequest {
    package_coverage_status: Option<String>,
    package_coverage_note: Option<String>,
}

fn deserialize_explicit_nullable_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

fn deserialize_explicit_nullable_uuid<'de, D>(
    deserializer: D,
) -> Result<Option<Option<Uuid>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<Uuid>::deserialize(deserializer)?))
}

#[derive(Deserialize)]
struct UpdateOrderDebtManagementRequest {
    status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    note: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_uuid")]
    owner_user_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    next_review_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    last_contact_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    resolution_note: Option<Option<String>>,
}

#[derive(Deserialize)]
struct UpdateOrderPlanningPreparationRequest {
    treatment_plan_status: Option<String>,
    treatment_plan_note: Option<String>,
    medical_required: Option<bool>,
    non_medical_required: Option<bool>,
    interpreter_required: Option<bool>,
    preparation_documents_status: Option<String>,
    interpreter_briefing_status: Option<String>,
}

#[derive(Deserialize)]
struct UpdateOrderExecutionFlowRequest {
    arrival_status: Option<String>,
    medical_execution_status: Option<String>,
    non_medical_execution_status: Option<String>,
    interpreter_service_status: Option<String>,
    issue_status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    deviation_note: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    execution_summary: Option<Option<String>>,
}

#[derive(Deserialize)]
struct UpdateOrderFollowupFlowRequest {
    doctor_followup_status: Option<String>,
    followup_1w_status: Option<String>,
    followup_1m_status: Option<String>,
    followup_6m_status: Option<String>,
    /// Planned date (YYYY-MM-DD, "" or null clears) of a milestone marked scheduled.
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    followup_1w_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    followup_1m_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    followup_6m_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    package_end_date: Option<Option<String>>,
    package_end_status: Option<String>,
    results_handoff_status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    followup_summary: Option<Option<String>>,
    /// Milestones (`doctor`, `post_1w`, `post_1m`, `post_6m`, `package_end`)
    /// marked not required with this update whose open visits are cancelled
    /// together with it.
    #[serde(default)]
    cancel_open_visits_for: Vec<String>,
}

/// An optional date field of a partial update: `None` keeps the stored value,
/// `Some(None)` clears it ("" or null in the request), `Some(Some(date))` sets it.
fn parse_optional_date_update(
    value: Option<Option<&str>>,
    field: &str,
) -> Result<Option<Option<chrono::NaiveDate>>, axum::response::Response> {
    match value {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(raw)) if raw.trim().is_empty() => Ok(Some(None)),
        Some(Some(raw)) => chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
            .map(|date| Some(Some(date)))
            .map_err(|_| {
                err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("Invalid {field} (YYYY-MM-DD)"),
                )
            }),
    }
}

#[derive(Deserialize)]
struct AddLeistungRequest {
    patient_id: Option<Uuid>,
    agency_service_id: Option<Uuid>,
    agency_service_price_version_id: Option<Uuid>,
    description: String,
    quantity: f64,
    unit_price: f64,
    vat_rate: Option<f64>,
    /// Discount in percent, 0–100 with two decimals (owner 2026-11-18); none
    /// when left out. A pass-through cost has none.
    #[serde(default)]
    discount_percent: Option<serde_json::Value>,
    is_cost_passthrough: Option<bool>,
    /// The position's tax profile staff chose (owner 2026-11-19, `line_tax`);
    /// its rate replaces `vat_rate`.
    #[serde(default)]
    tax_profile_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    external_document_id: Option<Uuid>,
    notes: Option<String>,
    client_reference: Option<String>,
    planned_partner_cost_net: Option<f64>,
    planned_partner_cost_vat: Option<f64>,
    planned_partner_cost_gross: Option<f64>,
    /// The medical appointment of the order this line is planned for
    /// («Добавить в смету», QA3 C S2-4): completing it delivers this line
    /// instead of adding a second one.
    #[serde(default)]
    source_medical_appointment_id: Option<Uuid>,
    /// Confirms that a change of the services of an order the client signed
    /// resets the order signatures (QA C3-01, `client_terms.rs`).
    #[serde(default)]
    confirm_signature_reset: bool,
    /// Keeps the client's and GMED's existing signatures when an operational
    /// service is added in progress without re-signing the whole order.
    #[serde(default)]
    keep_signature: bool,
}

#[derive(Deserialize)]
struct UpdateLeistungPlannedCostRequest {
    request_id: Uuid,
    amount_net: String,
    amount_vat: String,
    amount_gross: String,
    reason: String,
}

#[derive(Deserialize)]
struct CancelLeistungRequest {
    reason: Option<String>,
    /// Confirms that a line on a released invoice is cancelled with a credit
    /// note (finance roles).
    issue_credit_note: Option<bool>,
    /// See `AddLeistungRequest::confirm_signature_reset`.
    #[serde(default)]
    confirm_signature_reset: bool,
}

#[derive(Deserialize)]
struct SyncLeadWizardLeistungenRequest {
    lead_id: Uuid,
    client_references: Vec<String>,
    /// See `AddLeistungRequest::confirm_signature_reset`.
    #[serde(default)]
    confirm_signature_reset: bool,
}

#[derive(Deserialize)]
struct CreateExternalInvoiceRequest {
    patient_id: Option<Uuid>,
    source_document_id: Option<Uuid>,
    supplier_name: Option<String>,
    provider_id: Option<Uuid>,
    order_leistung_id: Option<Uuid>,
    external_invoice_number: String,
    invoice_date: Option<String>,
    due_date: Option<String>,
    amount_net: Option<f64>,
    amount_vat: Option<f64>,
    amount_gross: f64,
    currency: Option<String>,
    status: Option<String>,
    paid_by: Option<String>,
    service_delivered: Option<bool>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct UpdateExternalInvoiceRequest {
    provider_id: Option<Uuid>,
    order_leistung_id: Option<Uuid>,
    clear_order_leistung: Option<bool>,
    invoice_date: Option<String>,
    due_date: Option<String>,
    amount_net: Option<f64>,
    amount_vat: Option<f64>,
    amount_gross: Option<f64>,
    currency: Option<String>,
    status: Option<String>,
    paid_by: Option<String>,
    service_delivered: Option<bool>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct CreateExternalInvoiceAllocationRequest {
    request_id: Uuid,
    patient_invoice_id: Uuid,
    amount_gross: String,
}

#[derive(Deserialize)]
struct ReverseExternalInvoiceAllocationRequest {
    note: String,
}

#[derive(Deserialize)]
struct ListOrdersQuery {
    search: Option<String>,
    phase: Option<String>,
    status: Option<String>,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    provider_taxonomy_node_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    /// Only orders of patients assigned to the caller: the PM home's «active
    /// orders of your patients» counter opens this list (QA 2026-11-12, B S3-4).
    assigned_to_me: Option<bool>,
}

#[derive(Deserialize)]
struct ListDebtManagementQuery {
    status: Option<String>,
    owner_user_id: Option<Uuid>,
    open_only: Option<bool>,
    provider_taxonomy_node_id: Option<Uuid>,
}

const EXTERNAL_INVOICE_CHECK_INTERVAL_SECS: u64 = 60 * 60 * 6;

#[derive(Default, Clone, Copy, Debug)]
pub struct ExternalInvoiceDeadlineRunSummary {
    pub overdue_marked: u64,
    pub notifications_created: u64,
}

/// Order numbers carry the German date (Europe/Berlin, `crate::app_time`),
/// not the UTC one (owner 2026-10-23).
pub(crate) fn gen_order_number(seq: i64) -> String {
    order_number_on(crate::app_time::today(), seq)
}

fn order_number_on(date: chrono::NaiveDate, seq: i64) -> String {
    format!("A-{}-{:04}", date.format("%Y%m%d"), seq)
}

fn is_valid_external_invoice_status(value: &str) -> bool {
    matches!(
        value,
        "expected" | "received" | "approved" | "paid" | "overdue" | "cancelled"
    )
}

fn is_valid_external_invoice_paid_by(value: &str) -> bool {
    matches!(value, "patient" | "agency" | "unpaid")
}

fn external_invoice_payment_state_is_consistent(status: &str, paid_by: &str) -> bool {
    (status == "paid") == (paid_by != "unpaid")
}

#[allow(clippy::result_large_err)]
fn money_decimal_from_f64(
    value: f64,
    subject: &str,
) -> Result<rust_decimal::Decimal, axum::response::Response> {
    if !value.is_finite() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} must be a finite amount"),
        ));
    }
    rust_decimal::Decimal::try_from(value).map_err(|_| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} is outside the supported amount range"),
        )
    })
}

#[allow(clippy::result_large_err)]
fn validate_money_components(
    amount_net: rust_decimal::Decimal,
    amount_vat: rust_decimal::Decimal,
    amount_gross: rust_decimal::Decimal,
    subject: &str,
) -> Result<
    (
        rust_decimal::Decimal,
        rust_decimal::Decimal,
        rust_decimal::Decimal,
    ),
    axum::response::Response,
> {
    let amount_net = amount_net.round_cents();
    let amount_vat = amount_vat.round_cents();
    let amount_gross = amount_gross.round_cents();
    let maximum = rust_decimal::Decimal::new(999_999_999_999, 2);
    if amount_net < rust_decimal::Decimal::ZERO
        || amount_vat < rust_decimal::Decimal::ZERO
        || amount_gross < rust_decimal::Decimal::ZERO
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} amounts cannot be negative"),
        ));
    }
    if amount_net > maximum || amount_vat > maximum || amount_gross > maximum {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} is outside the supported amount range"),
        ));
    }
    if amount_net + amount_vat != amount_gross {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{subject} gross amount must equal net amount plus VAT"),
        ));
    }
    Ok((amount_net, amount_vat, amount_gross))
}

/// Approving a supplier invoice for payment, recording it as paid and
/// flagging it overdue are finance decisions: the dedicated approve and
/// patient-payment routes allow the CEO and Billing only, and the order route
/// must not open them to the patient manager, who records receipt and cancels.
fn can_decide_external_invoice_payment(role: Role, status: &str) -> bool {
    !matches!(status, "approved" | "paid" | "overdue")
        || role.has_full_access()
        || matches!(role, Role::Billing)
}

fn external_invoice_payment_decision_forbidden() -> axum::response::Response {
    err(
        StatusCode::FORBIDDEN,
        "Only billing or the CEO can approve a supplier invoice or record its payment",
    )
}

/// Active allocations of a supplier invoice to patient invoices (not reversed,
/// patient invoice not cancelled). While any exist the supplier invoice cannot
/// be cancelled: the patient invoice still bills that cost (the database
/// trigger `protect_external_invoice_allocated_receivable` repeats the rule).
pub(crate) async fn external_invoice_active_allocation_count(
    executor: impl sqlx::PgExecutor<'_>,
    external_invoice_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COUNT(*)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
           WHERE allocation.external_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND patient_invoice.status <> 'cancelled'"#,
    )
    .bind(external_invoice_id)
    .fetch_one(executor)
    .await
}

pub(crate) const EXTERNAL_INVOICE_ALLOCATIONS_BLOCK_CANCELLATION: &str =
    "Reverse the patient-invoice allocations of this supplier invoice before cancelling it";

fn external_invoice_allocations_block_cancellation() -> axum::response::Response {
    err(
        StatusCode::CONFLICT,
        EXTERNAL_INVOICE_ALLOCATIONS_BLOCK_CANCELLATION,
    )
}

fn is_valid_external_invoice_transition(current: &str, next: &str) -> bool {
    current == next
        || matches!(
            (current, next),
            ("expected", "received" | "cancelled")
                | ("received", "approved" | "cancelled")
                | ("approved", "paid" | "overdue" | "cancelled")
                | ("overdue", "paid" | "cancelled")
        )
}

#[allow(clippy::result_large_err)]
/// A supplier invoice is dated when it was issued, never ahead of today; a
/// future date would let its settlement land before the invoice itself in
/// period reports.
fn parse_optional_invoice_date(
    value: Option<&str>,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    let parsed = parse_optional_order_date(value)?;
    if parsed.is_some_and(|date| date > crate::app_time::today()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice date cannot be in the future",
        ));
    }
    Ok(parsed)
}

#[allow(clippy::result_large_err)]
/// A supplier invoice due before its own date is a typing error (QA
/// 2026-12-08, T5-36: invoice 08.12., due 01.12. was stored).
pub(super) fn ensure_due_not_before_invoice_date(
    invoice_date: Option<chrono::NaiveDate>,
    due_date: Option<chrono::NaiveDate>,
) -> Result<(), axum::response::Response> {
    if invoice_date
        .zip(due_date)
        .is_some_and(|(invoice, due)| due < invoice)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Due date cannot be before the invoice date",
        ));
    }
    Ok(())
}

fn parse_optional_order_date(
    value: Option<&str>,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| {
                err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid date (YYYY-MM-DD)",
                )
            }),
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
fn validate_order_date_range(
    date_from: Option<chrono::NaiveDate>,
    date_to: Option<chrono::NaiveDate>,
) -> Result<(), axum::response::Response> {
    if date_from.zip(date_to).is_some_and(|(from, to)| to < from) {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "order_period_invalid",
            "date_to cannot be earlier than date_from",
        ));
    }
    Ok(())
}

async fn list_orders(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListOrdersQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }

    if let Some(ref phase) = query.phase
        && !is_valid_order_phase(phase)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid phase");
    }
    if let Some(ref status) = query.status
        && !is_valid_order_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let read_scope = OrderReadScope::for_role(auth.role);
    // Filtering by provider, doctor or specialty would reveal which (medical)
    // services an order contains, which the order-part readers do not see.
    if read_scope.is_scoped()
        && (query.provider_id.is_some()
            || query.doctor_id.is_some()
            || query.provider_taxonomy_node_id.is_some()
            || query.lead_id.is_some())
    {
        return err(
            StatusCode::FORBIDDEN,
            "This role reads only its part of the order",
        );
    }

    // The access rule is part of the query: filtering after the LIMIT lost a
    // manager's older orders behind other people's newer ones (QA 2026-10-31).
    // The per-row check below stays the authority. A lead's own orders are few
    // and follow the preparation rule there.
    let own_lead_order = own_lead_order_sql("$12");
    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT o.id, o.order_number, o.patient_id, o.source_lead_id, o.phase, o.status,
                  COALESCE(order_service_total_gross(o.id), o.total_estimated) AS total_estimated,
                  o.signed_patient, o.signed_agency, o.client_signed_terms, o.client_terms_changed_at,
                  o.prepayment_required, o.prepayment_amount, o.prepayment_due_at, o.date_from, o.date_to, o.created_at,
                  (SELECT jsonb_build_object('status',payment_status,'required_amount',required_amount::text,'received_amount',received_amount::text,'remaining_amount',remaining_amount::text,'currency',currency,'due_at',prepayment_due_at)
                   FROM order_payment_tracking WHERE order_id=o.id) AS payment_tracking,
                  o.case_id, cs.case_id AS case_code,
                  COALESCE(p.first_name, l.first_name) AS subject_first_name,
                  COALESCE(p.last_name, l.last_name) AS subject_last_name,
                  p.patient_id AS p_pid
           FROM orders o
           LEFT JOIN patients p ON p.id = o.patient_id
           LEFT JOIN leads l ON l.id = o.source_lead_id
           LEFT JOIN cases cs ON cs.id = o.case_id
           WHERE ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       o.order_number,
                       -- The needs text and the service lines are not part of
                       -- the order-part readers' projection, so not searchable.
                       -- Readers without PatientsMedicalView also do not search clinical notes.
                       CASE WHEN $9::boolean OR $10::boolean THEN NULL ELSE o.needs_description END,
                       p.first_name, p.last_name, p.patient_id,
                       p.email, p.phone_primary, p.phone_secondary,
                       l.first_name, l.last_name, l.email, l.phone
                     )) LIKE de_normalize($1)
                  OR (NOT $10::boolean AND EXISTS (
                        SELECT 1
                        FROM order_leistungen ol
                        LEFT JOIN providers pr ON pr.id = ol.provider_id
                        LEFT JOIN provider_doctors d ON d.id = ol.doctor_id
                        WHERE ol.order_id = o.id
                          AND de_normalize(concat_ws(' ',
                                ol.description,
                                -- Notes copied from an interpreter report are
                                -- not searchable for readers who may not see them.
                                CASE WHEN $9::boolean AND ol.source_interpreter_report_id IS NOT NULL
                                     THEN NULL ELSE ol.notes END,
                                pr.name,
                                CASE WHEN $9::boolean THEN NULL ELSE d.name END
                              )) LIKE de_normalize($1)
                  ))
           )
             AND ($2::text IS NULL OR o.phase = $2)
             AND ($3::text IS NULL OR o.status = $3)
             AND ($4::uuid IS NULL OR o.patient_id = $4)
             AND ($5::uuid IS NULL OR o.source_lead_id = $5)
             AND (
                $6::uuid IS NULL
                OR EXISTS (
                    SELECT 1
                    FROM order_leistungen ol
                    WHERE ol.order_id = o.id
                      AND ol.provider_id = $6
                )
             )
             AND (
                $7::uuid IS NULL
                OR EXISTS (
                    SELECT 1
                    FROM order_leistungen ol
                    WHERE ol.order_id = o.id
                      AND ol.doctor_id = $7
                )
             )
             AND (
                $8::uuid IS NULL
                OR EXISTS (
                    WITH RECURSIVE selected_taxonomy AS (
                        SELECT n.id
                        FROM provider_taxonomy_nodes n
                        WHERE n.id = $8
                        UNION ALL
                        SELECT child.id
                        FROM provider_taxonomy_nodes child
                        JOIN selected_taxonomy parent
                          ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM order_leistungen ol
                    JOIN provider_taxonomy_assignments pta_filter
                      ON pta_filter.provider_id = ol.provider_id
                    JOIN selected_taxonomy st
                      ON st.id = pta_filter.taxonomy_node_id
                    WHERE ol.order_id = o.id
                )
             )
             AND (
                $5::uuid IS NOT NULL
                OR (
                    o.intake_state IS DISTINCT FROM 'draft'
                    AND (
                        $11::boolean
                        OR EXISTS (
                            SELECT 1
                            FROM patient_assignments assignment
                            WHERE assignment.patient_id = COALESCE(o.patient_id, l.converted_patient_id)
                              AND assignment.user_id = $12
                              AND assignment.revoked_at IS NULL
                        )
                        OR (COALESCE(o.patient_id, l.converted_patient_id) IS NULL
                            AND o.source_lead_id IS NOT NULL
                            -- A patient manager: only its own lead-stage orders.
                            AND (NOT $15::boolean OR {own_lead_order}))
                        OR ($13::boolean AND {INTERPRETER_TEAM_ORDER_SQL})
                    )
                )
             )
             -- The same rule as the PM's `active_orders` KPI (stats.rs).
             AND (
                $14::boolean IS NOT TRUE
                OR EXISTS (
                    SELECT 1
                    FROM patient_assignments mine
                    WHERE mine.patient_id = o.patient_id
                      AND mine.user_id = $12
                      AND mine.revoked_at IS NULL
                )
             )
           ORDER BY o.created_at DESC, o.id DESC
           LIMIT 200"#,
    )))
    .bind(search_pattern)
    .bind(query.phase)
    .bind(query.status)
    .bind(query.patient_id)
    .bind(query.lead_id)
    .bind(query.provider_id)
    .bind(query.doctor_id)
    .bind(query.provider_taxonomy_node_id)
    .bind(!auth.can(Capability::PatientsMedicalView))
    .bind(read_scope.is_scoped())
    .bind(reads_every_order(auth.role))
    .bind(auth.user_id)
    .bind(read_scope == OrderReadScope::InterpreterTeam)
    .bind(query.assigned_to_me.unwrap_or(false))
    .bind(reads_only_own_lead_orders(auth.role))
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut orders = Vec::with_capacity(rows.len());
            for r in rows {
                let order_id = r.try_get::<Uuid, _>("id").unwrap_or_default();
                let patient_id = r
                    .try_get::<Option<Uuid>, _>("patient_id")
                    .unwrap_or_default();
                let lead_id = r
                    .try_get::<Option<Uuid>, _>("source_lead_id")
                    .unwrap_or_default();

                let access = if read_scope.is_scoped() {
                    can_access_scoped_order(&state, &auth, order_id, patient_id).await
                } else if query.lead_id.is_some() {
                    can_access_order_preparation(&state, &auth, order_id, patient_id).await
                } else {
                    can_access_order(&state, &auth, order_id, patient_id).await
                };
                match access {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(resp) => return resp,
                }

                if read_scope.is_scoped() {
                    // Order-part readers: identity, period and state only.
                    orders.push(serde_json::json!({
                        "id": order_id,
                        "read_scope": read_scope.wire_name(),
                        "order_number": r.try_get::<String, _>("order_number").unwrap_or_default(),
                        "patient_id": patient_id,
                        "patient_name": format!(
                            "{} {}",
                            r.try_get::<String, _>("subject_first_name").unwrap_or_default(),
                            r.try_get::<String, _>("subject_last_name").unwrap_or_default()
                        ),
                        "patient_pid": r.try_get::<String, _>("p_pid").unwrap_or_default(),
                        "phase": r.try_get::<String, _>("phase").unwrap_or_default(),
                        "status": r.try_get::<String, _>("status").unwrap_or_default(),
                        "date_from": r.try_get::<Option<chrono::NaiveDate>, _>("date_from").unwrap_or_default().map(|value| value.to_string()),
                        "date_to": r.try_get::<Option<chrono::NaiveDate>, _>("date_to").unwrap_or_default().map(|value| value.to_string()),
                        "created_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    }));
                    continue;
                }

                orders.push(serde_json::json!({
                    "id": order_id,
                    "order_number": r.try_get::<String, _>("order_number").unwrap_or_default(),
                    "patient_id": patient_id,
                    "lead_id": lead_id,
                    "case_id": r.try_get::<Option<Uuid>, _>("case_id").unwrap_or_default(),
                    "case_code": r.try_get::<Option<String>, _>("case_code").unwrap_or_default(),
                    "patient_name": format!(
                        "{} {}",
                        r.try_get::<String, _>("subject_first_name").unwrap_or_default(),
                        r.try_get::<String, _>("subject_last_name").unwrap_or_default()
                    ),
                    "patient_pid": r.try_get::<String, _>("p_pid").unwrap_or_default(),
                    "phase": r.try_get::<String, _>("phase").unwrap_or_default(),
                    "status": r.try_get::<String, _>("status").unwrap_or_default(),
                    "total_estimated": r.try_get::<Option<rust_decimal::Decimal>, _>("total_estimated").unwrap_or_default(),
                    "signed_patient": r.try_get::<bool, _>("signed_patient").unwrap_or(false),
                    "signed_agency": r.try_get::<bool, _>("signed_agency").unwrap_or(false),
                    "client_signature": client_terms::signature_payload(
                        r.try_get::<bool, _>("signed_patient").unwrap_or(false),
                        r.try_get::<Option<serde_json::Value>, _>("client_signed_terms")
                            .unwrap_or_default()
                            .as_ref(),
                        r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("client_terms_changed_at")
                            .unwrap_or_default(),
                    ),
                    "prepayment_required": r.try_get::<bool, _>("prepayment_required").unwrap_or(false),
                    "prepayment_amount": r.try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount").unwrap_or_default(),
                    "prepayment_due_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepayment_due_at").unwrap_or_default(),
                    "payment_tracking": r.try_get::<Option<serde_json::Value>, _>("payment_tracking").unwrap_or_default(),
                    "date_from": r.try_get::<Option<chrono::NaiveDate>, _>("date_from").unwrap_or_default().map(|value| value.to_string()),
                    "date_to": r.try_get::<Option<chrono::NaiveDate>, _>("date_to").unwrap_or_default().map(|value| value.to_string()),
                    "created_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                }));
            }
            Json(orders).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list orders");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn list_debt_management_queue(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListDebtManagementQuery>,
) -> axum::response::Response {
    // Read-only for the CEO Assistant (QA D2-07); changes stay with PM,
    // Billing and the CEO (`update_debt_management`).
    if let Err(e) = auth.require_capability(Capability::InvoicesView) {
        return e;
    }

    let status_filter = query
        .status
        .as_ref()
        .map(|value| value.trim().to_lowercase());
    if let Some(ref value) = status_filter
        && !crate::routes::debt_management::is_valid_debt_management_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid debt-management status",
        );
    }

    let scope_user_id = if auth.role == Role::PatientManager {
        Some(auth.user_id)
    } else {
        None
    };
    let open_only = query.open_only.unwrap_or(true);
    // Explicit patient deny rules apply before the LIMIT (security review F-121).
    let not_denied = match crate::routes::patients::patient_not_denied_sql(
        &state,
        &auth,
        "o.patient_id",
    )
    .await
    {
        Ok(sql) => sql,
        Err(response) => return response,
    };

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT o.id AS order_id,
                  o.order_number,
                  UPPER(o.currency) AS order_currency,
                  o.phase,
                  o.status AS order_status,
                  p.id AS patient_id,
                  p.patient_id AS patient_code,
                  p.first_name,
                  p.last_name,
                  dm.status,
                  dm.note,
                  dm.owner_user_id,
                  owner_user.name AS owner_name,
                  dm.next_review_at,
                  dm.last_contact_at,
                  dm.resolution_note,
                  dm.resolved_at,
                  dm.updated_at,
                  COALESCE((
                    SELECT COUNT(*)
                    FROM invoices i
                    WHERE i.order_id = o.id
                      AND i.status = 'overdue'
                      AND i.total_gross - COALESCE(i.credited_amount, 0) > COALESCE(i.paid_amount, 0)
                                            + COALESCE(i.prepayment_applied_amount, 0)
                  ), 0) AS overdue_invoice_count,
                  COALESCE((
                    SELECT SUM(balance.released_remaining_receivable_gross)
                    FROM external_invoices external
                    JOIN external_invoice_receivable_balances balance
                      ON balance.external_invoice_id = external.id
                    WHERE external.order_id = o.id
                      AND UPPER(external.currency) = UPPER(o.currency)
                  ), 0) AS external_receivable
           FROM orders o
           JOIN patients p ON p.id = o.patient_id
           JOIN order_debt_management dm ON dm.order_id = o.id
           LEFT JOIN users owner_user ON owner_user.id = dm.owner_user_id
           WHERE o.status NOT IN ('completed', 'cancelled')
             AND ($1::text IS NULL OR dm.status = $1)
             AND ($2::uuid IS NULL OR dm.owner_user_id = $2)
             AND (
                    $3::bool = false
                    OR dm.status IN ('review_required', 'payment_plan', 'awaiting_payment', 'escalated')
                    OR EXISTS (
                        SELECT 1
                        FROM invoices i
                        WHERE i.order_id = o.id
                          AND i.status = 'overdue'
                          AND i.total_gross - COALESCE(i.credited_amount, 0) > COALESCE(i.paid_amount, 0)
                                                + COALESCE(i.prepayment_applied_amount, 0)
                    )
                 )
             AND (
                    $4::uuid IS NULL
                    OR EXISTS (
                        SELECT 1
                        FROM patient_assignments pa
                        WHERE pa.patient_id = o.patient_id
                          AND pa.user_id = $4
                          AND pa.revoked_at IS NULL
                    )
                 )
             AND (
                    $5::uuid IS NULL
                    OR EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE n.id = $5
                            UNION ALL
                            SELECT child.id
                            FROM provider_taxonomy_nodes child
                            JOIN selected_taxonomy parent
                              ON child.parent_id = parent.id
                        )
                        SELECT 1
                        FROM order_leistungen ol
                        JOIN provider_taxonomy_assignments pta_filter
                          ON pta_filter.provider_id = ol.provider_id
                        JOIN selected_taxonomy st
                          ON st.id = pta_filter.taxonomy_node_id
                        WHERE ol.order_id = o.id
                    )
                 )
             AND {not_denied}
           ORDER BY overdue_invoice_count DESC,
                    dm.next_review_at NULLS LAST,
                    dm.updated_at DESC,
                    o.created_at DESC
           LIMIT 200"#
    )))
    .bind(status_filter)
    .bind(query.owner_user_id)
    .bind(open_only)
    .bind(scope_user_id)
    .bind(query.provider_taxonomy_node_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            // Net of the money GMED holds, like reminders, the statement and
            // the order card: an invoice a paid advance or a credit balance
            // covers is no debt (QA 2026-11-01, X3 NEW-2). The query above
            // only narrows the list down by gross.
            let order_ids = rows
                .iter()
                .filter_map(|row| row.try_get::<Uuid, _>("order_id").ok())
                .collect::<Vec<_>>();
            let net_invoices = match crate::routes::debt_management::load_net_open_order_invoices(
                &state, &order_ids,
            )
            .await
            {
                Ok(invoices) => invoices,
                Err(e) => {
                    tracing::error!(error = %e, "load net open invoices of the debt queue");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load debt-management queue",
                    );
                }
            };
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
                let order_currency = row
                    .try_get::<String, _>("order_currency")
                    .unwrap_or_else(|_| "EUR".to_string());
                let order_invoices = || {
                    net_invoices
                        .iter()
                        .filter(|invoice| invoice.order_id == Some(order_id))
                };
                let (overdue_invoice_count, open_invoices) =
                    crate::routes::debt_management::net_debt_figures_for_currency(
                        order_invoices(),
                        &order_currency,
                    );
                let (_, overdue_balance) =
                    crate::routes::debt_management::net_debt_figures_for_currency(
                        order_invoices().filter(|invoice| invoice.overdue),
                        &order_currency,
                    );
                let outstanding_balance = open_invoices
                    + row
                        .try_get::<rust_decimal::Decimal, _>("external_receivable")
                        .unwrap_or(rust_decimal::Decimal::ZERO);
                let status: String = row
                    .try_get("status")
                    .unwrap_or_else(|_| "not_required".to_string());
                if open_only
                    && overdue_invoice_count == 0
                    && !crate::routes::debt_management::debt_status_is_open(&status)
                {
                    continue;
                }
                let effective_status =
                    crate::routes::debt_management::effective_status(&status, overdue_invoice_count);
                let next_review_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("next_review_at").unwrap_or_default();
                let blocking_reason = crate::routes::debt_management::build_blocking_reason(
                    &effective_status,
                    overdue_invoice_count,
                    next_review_at,
                );

                items.push(serde_json::json!({
                    "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "currency": order_currency,
                    "phase": row.try_get::<String, _>("phase").unwrap_or_default(),
                    "order_status": row.try_get::<String, _>("order_status").unwrap_or_default(),
                    "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
                    "patient_code": row.try_get::<String, _>("patient_code").unwrap_or_default(),
                    "patient_name": format!(
                        "{} {}",
                        row.try_get::<String, _>("first_name").unwrap_or_default(),
                        row.try_get::<String, _>("last_name").unwrap_or_default(),
                    ),
                    "status": status,
                    "effective_status": effective_status,
                    "blocking_reason": blocking_reason,
                    "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
                    "owner_user_id": row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default(),
                    "owner_name": row.try_get::<Option<String>, _>("owner_name").unwrap_or_default(),
                    "next_review_at": next_review_at.map(|value| value.to_rfc3339()),
                    "last_contact_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_contact_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "resolution_note": row.try_get::<Option<String>, _>("resolution_note").unwrap_or_default(),
                    "resolved_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("resolved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "updated_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("updated_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "overdue_invoice_count": overdue_invoice_count,
                    "overdue_balance": overdue_balance.round_cents().normalize().to_string(),
                    "outstanding_balance": outstanding_balance.round_cents().normalize().to_string(),
                }));
            }
            items.sort_by_key(|item| {
                std::cmp::Reverse(item["overdue_invoice_count"].as_i64().unwrap_or_default())
            });

            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list debt-management queue");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load debt-management queue",
            )
        }
    }
}

fn is_valid_order_phase(value: &str) -> bool {
    matches!(
        value,
        "discovery" | "intake" | "execution" | "closure" | "followup"
    )
}

fn is_valid_order_status(value: &str) -> bool {
    matches!(value, "active" | "paused" | "completed" | "cancelled")
}

fn is_valid_package_coverage_status(value: &str) -> bool {
    matches!(value, "unknown" | "covered" | "not_covered")
}

fn parse_optional_datetime(
    value: Option<&str>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::DateTime::parse_from_rfc3339(raw)
            .map(|value| Some(value.with_timezone(&chrono::Utc)))
            .map_err(|_| "Invalid datetime (RFC3339)"),
        _ => Ok(None),
    }
}

fn is_valid_treatment_plan_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "sent" | "agreed" | "correction_requested" | "finalized"
    )
}

fn is_valid_preparation_documents_status(value: &str) -> bool {
    matches!(value, "pending" | "sent" | "not_required")
}

fn is_valid_interpreter_briefing_status(value: &str) -> bool {
    matches!(value, "not_needed" | "pending" | "completed")
}

fn resolve_interpreter_briefing_status(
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

fn is_valid_execution_arrival_status(value: &str) -> bool {
    matches!(value, "pending" | "arrived" | "not_required")
}

fn is_valid_execution_step_status(value: &str) -> bool {
    matches!(
        value,
        "pending" | "in_progress" | "completed" | "not_required"
    )
}

fn is_valid_execution_issue_status(value: &str) -> bool {
    matches!(
        value,
        "pending" | "monitoring" | "resolved" | "not_required"
    )
}

fn is_valid_followup_status(value: &str) -> bool {
    matches!(
        value,
        "pending" | "scheduled" | "completed" | "not_required"
    )
}

fn is_valid_results_handoff_status(value: &str) -> bool {
    matches!(value, "pending" | "completed" | "not_required")
}

struct OrderProcessReadiness {
    execution_ready: bool,
    blocking_reasons: Vec<String>,
    payload: serde_json::Value,
}

struct OrderPlanningReadiness {
    planning_ready: bool,
    blocking_reasons: Vec<String>,
    payload: serde_json::Value,
}

struct OrderExecutionReadiness {
    closure_ready: bool,
    blocking_reasons: Vec<String>,
    payload: serde_json::Value,
}

struct OrderFollowupReadiness {
    followup_ready: bool,
    blocking_reasons: Vec<String>,
    payload: serde_json::Value,
}

fn next_order_phase(current: &str) -> Option<&'static str> {
    match current {
        "discovery" => Some("intake"),
        "intake" => Some("execution"),
        "execution" => Some("closure"),
        "closure" => Some("followup"),
        _ => None,
    }
}

const ORDER_STEPS_LOCKED_CODE: &str = "order_steps_locked";

/// The planning, preparation, execution and follow-up steps record how an
/// order went; once it is completed or cancelled they are locked (owner
/// decision 2026-09-28).
pub(crate) async fn ensure_order_steps_open(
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

fn allowed_order_statuses(current: &str) -> &'static [&'static str] {
    match current {
        "active" => &["paused", "completed", "cancelled"],
        "paused" => &["active", "cancelled"],
        _ => &[],
    }
}

/// A follow-up milestone of an order: its status (and, for the 1-week,
/// 1-month and 6-month contacts, its planned date) in `order_followup_flows`,
/// and the follow-up visits that belong to it.
struct FollowupMilestoneSpec {
    /// Value of `appointments.followup_milestone`.
    key: &'static str,
    status_column: &'static str,
    date_column: Option<&'static str>,
    /// Name used in blocking reasons.
    label: &'static str,
}

const FOLLOWUP_MILESTONE_SPECS: [FollowupMilestoneSpec; 5] = [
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

/// Milestone of a follow-up visit: `appointments.followup_milestone`, or for
/// rows written before that column the title patterns of its backfill
/// (migrations/20260919190000_appointment_followup_milestone.sql).
const FOLLOWUP_VISIT_MILESTONE_SQL: &str = r#"COALESCE(followup_milestone, CASE
        WHEN title ILIKE '1-week follow-up check-in%' OR title ILIKE 'Контроль%1 неделю%' OR title ILIKE 'Nachsorge nach 1 Woche%' THEN 'post_1w'
        WHEN title ILIKE '1-month follow-up check-in%' OR title ILIKE 'Контроль%1 месяц%' OR title ILIKE 'Nachsorge nach 1 Monat%' THEN 'post_1m'
        WHEN title ILIKE '6-month follow-up check-in%' OR title ILIKE 'Контроль%6 месяцев%' OR title ILIKE 'Nachsorge nach 6 Monaten%' THEN 'post_6m'
        WHEN title ILIKE 'Doctor-directed:%' THEN 'doctor'
        WHEN title ILIKE 'Package-end:%' THEN 'package_end'
    END)"#;

/// A follow-up visit of an order that is not cancelled.
#[derive(Debug, Clone)]
struct FollowupVisit {
    id: Uuid,
    milestone: Option<String>,
    date: chrono::NaiveDate,
    status: String,
}

impl FollowupVisit {
    /// Neither completed nor cancelled yet.
    fn is_open(&self) -> bool {
        self.status != "completed"
    }
}

/// The order's follow-up visits (follow-up checklist phase or care path) that
/// are not cancelled, earliest first.
async fn load_followup_visits<'e, E>(
    executor: E,
    order_id: Uuid,
) -> Result<Vec<FollowupVisit>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    load_followup_visits_scoped(executor, order_id, false).await
}

/// The follow-up visits; with `released_only` only those the patient portal
/// shows (owner decision 2026-11-02).
async fn load_followup_visits_scoped<'e, E>(
    executor: E,
    order_id: Uuid,
    released_only: bool,
) -> Result<Vec<FollowupVisit>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT id, date, status, {FOLLOWUP_VISIT_MILESTONE_SQL} AS milestone
           FROM appointments
           WHERE order_id = $1
             AND (checklist_phase = 'followup' OR care_path_kind = 'followup')
             AND status <> 'cancelled'
             AND (NOT $2 OR portal_released_at IS NOT NULL)
           ORDER BY date, created_at, id"#
    )))
    .bind(order_id)
    .bind(released_only)
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(FollowupVisit {
                id: row.try_get("id").ok()?,
                milestone: row.try_get("milestone").unwrap_or_default(),
                date: row.try_get("date").ok()?,
                status: row.try_get("status").unwrap_or_default(),
            })
        })
        .collect())
}

fn followup_milestone_visits<'a>(
    visits: &'a [FollowupVisit],
    milestone: &'a str,
) -> impl Iterator<Item = &'a FollowupVisit> + 'a {
    visits
        .iter()
        .filter(move |visit| visit.milestone.as_deref() == Some(milestone))
}

/// Earliest visit of the milestone that is neither completed nor cancelled.
fn open_followup_visit<'a>(
    visits: &'a [FollowupVisit],
    milestone: &'a str,
) -> Option<&'a FollowupVisit> {
    followup_milestone_visits(visits, milestone).find(|visit| visit.is_open())
}

/// Why a follow-up milestone cannot count as completed (yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FollowupCompletionBlock {
    /// A visit of the milestone is neither completed nor cancelled.
    OpenVisit {
        appointment_id: Uuid,
        date: chrono::NaiveDate,
    },
    /// The milestone has no visit and its planned date is still ahead.
    BeforeDate { date: chrono::NaiveDate },
}

impl FollowupCompletionBlock {
    fn reason(self, label: &str) -> String {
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

    fn details(self, milestone: &str) -> serde_json::Value {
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

/// A milestone is completed through its visits: every visit of it must be
/// completed (or cancelled). A milestone without a visit (a call or message)
/// cannot be completed before its planned date; without a date nothing is
/// planned yet that the completion could precede.
fn followup_completion_block(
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

async fn load_order_completion_blockers(
    state: &AppState,
    order_id: Uuid,
    process_gates: &OrderProcessReadiness,
) -> Result<Vec<String>, axum::response::Response> {
    let mut reasons = Vec::new();
    if !process_gates.execution_ready {
        reasons.extend(process_gates.blocking_reasons.clone());
    }

    let followup = sqlx::query(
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
    })?;

    let Some(followup) = followup else {
        reasons.push("Follow-up state has not been prepared".to_string());
        return Ok(reasons);
    };

    let visits = load_followup_visits(&state.db, order_id)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, order_id = %order_id, "load follow-up visits before completion");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate order completion",
            )
        })?;
    let today = crate::app_time::today();
    for spec in &FOLLOWUP_MILESTONE_SPECS {
        let value: String = followup.try_get(spec.status_column).unwrap_or_default();
        match value.as_str() {
            // A milestone marked completed counts only once its visits took
            // place and its date is reached.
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
            // A visit kept for a milestone marked not required must still be
            // held or cancelled.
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

    let open_checklist_count: i64 = sqlx::query_scalar(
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
    })?;
    if open_checklist_count > 0 {
        reasons.push(format!(
            "{open_checklist_count} workflow checklist item(s) are still open"
        ));
    }

    let unsettled_service_count: i64 = sqlx::query_scalar(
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
    })?;
    if unsettled_service_count > 0 {
        reasons.push(format!(
            "{unsettled_service_count} service item(s) are not approved or invoiced"
        ));
    }

    Ok(reasons)
}

/// What still has to be invoiced or paid before an order leaves the closure
/// stage (→ follow-up) or is completed; the same condition as the pipeline's
/// closure stage: every approved service is invoiced and no patient invoice
/// of the order is open (draft, sent, partially paid or overdue). One reason
/// per open item so staff see what is left. Cancelling stays possible.
async fn load_order_billing_closure_blockers(
    state: &AppState,
    order_id: Uuid,
) -> Result<Vec<String>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = $1 AND status = 'approved'
                   AND billing_waived_at IS NULL
                   -- Recorded as not billed to the patient (2026-12-01).
                   AND patient_billable) AS approved_uninvoiced,
               (SELECT COUNT(*) FROM invoices
                 WHERE order_id = $1 AND status = 'draft') AS draft_invoices,
               COALESCE((
                   SELECT array_agg(
                              COALESCE(NULLIF(BTRIM(invoice_number), ''), id::text)
                              || '|' || status
                              ORDER BY created_at, id)
                   FROM invoices
                   WHERE order_id = $1
                     AND status IN ('sent', 'partially_paid', 'overdue')
               ), ARRAY[]::text[]) AS unpaid_invoices,
               EXISTS(
                   SELECT 1 FROM quotes
                   WHERE order_id = $1
                     AND status NOT IN ('rejected', 'expired', 'superseded')
               ) AS has_open_quote,
               (SELECT COUNT(*)
                  FROM concierge_services cs
                  LEFT JOIN appointments a ON a.id = cs.appointment_id
                  WHERE COALESCE(cs.order_id, a.order_id) = $1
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
           FROM (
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
               WHERE COALESCE(consumption.order_id, patient_package.order_id) = $1
                 AND consumption.overage_quantity > 0
           ) overage"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_id = %order_id, "load order billing closure state");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate order billing",
        )
    })?;
    let approved_uninvoiced: i64 = row.try_get("approved_uninvoiced").unwrap_or(0);
    let draft_invoices: i64 = row.try_get("draft_invoices").unwrap_or(0);
    let unpaid_invoices: Vec<String> = row.try_get("unpaid_invoices").unwrap_or_default();
    let unbilled_concierge_services: i64 = row.try_get("unbilled_concierge_services").unwrap_or(0);
    let mut reasons =
        order_billing_closure_reasons(approved_uninvoiced, draft_invoices, &unpaid_invoices);
    if let Some(reason) = concierge_billing_closure_reason(unbilled_concierge_services) {
        reasons.push(reason);
    }
    // A package overage is money of the order too: it stayed unbilled once the
    // quote was invoiced and the order closed over it (QA 2026-11-01, X3
    // NEW-1). A pending one could still be approved after the close.
    reasons.extend(package_overage_closure_reasons(
        row.try_get("approved_unbilled").unwrap_or(0),
        row.try_get("approved_unpriced").unwrap_or(0),
        row.try_get("pending").unwrap_or(0),
        row.try_get("has_open_quote").unwrap_or(false),
    ));
    Ok(reasons)
}

/// An interim invoice bills an overage from a quote, so without a quote or a
/// price the blocker names what can be done instead (QA 2026-11-01, Y2 B2, B3).
fn package_overage_closure_reasons(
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

fn concierge_billing_closure_reason(unbilled_concierge_services: i64) -> Option<String> {
    (unbilled_concierge_services > 0).then(|| {
        format!("{unbilled_concierge_services} billable concierge service(s) are not invoiced yet")
    })
}

/// `unpaid_invoices` holds `number|status` of issued invoices still open.
fn order_billing_closure_reasons(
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

struct OrderLifecycleGate {
    blocked: bool,
    reasons: Vec<String>,
}

async fn load_order_transition_gate(
    state: &AppState,
    order_id: Uuid,
    current_phase: &str,
    process_gates: &OrderProcessReadiness,
) -> Result<OrderLifecycleGate, axum::response::Response> {
    let mut reasons = Vec::new();

    match next_order_phase(current_phase) {
        Some("execution") => {
            if !process_gates.execution_ready {
                reasons.extend(process_gates.blocking_reasons.clone());
            }
            // Execution starts on the estimate the client signed for the
            // order as it stands (owner 2026-11-11).
            if load_estimate_outdated(state, order_id, false)
                .await?
                .is_some()
            {
                reasons.push(ESTIMATE_OUTDATED_REASON.to_string());
            }
            let planning = load_order_planning_readiness(state, order_id).await?;
            if !planning.planning_ready {
                reasons.extend(planning.blocking_reasons);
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
            let execution = load_order_execution_readiness(state, order_id).await?;
            if !execution.closure_ready {
                reasons.extend(execution.blocking_reasons);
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
            let followup = load_order_followup_readiness(state, order_id).await?;
            if !followup.followup_ready {
                reasons.extend(followup.blocking_reasons);
            }
        }
        _ => {}
    }

    Ok(OrderLifecycleGate {
        blocked: !reasons.is_empty(),
        reasons,
    })
}

async fn load_order_lifecycle(
    state: &AppState,
    order_id: Uuid,
    current_phase: &str,
    current_status: &str,
    created_at: chrono::DateTime<chrono::Utc>,
    process_gates: &OrderProcessReadiness,
) -> Result<serde_json::Value, axum::response::Response> {
    let mut history =
        crate::routes::workflow_lifecycle::load_history(state, "order", order_id).await?;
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

    let status_history = load_order_status_history(state, order_id).await?;

    let next_phase = next_order_phase(current_phase);
    let mut transition_gate =
        load_order_transition_gate(state, order_id, current_phase, process_gates).await?;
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
        "stage_entered_at": crate::routes::workflow_lifecycle::stage_entered_at(&history, current_phase)
            .or_else(|| Some(created_at.to_rfc3339())),
        "next_stage": next_phase,
        "allowed_transitions": allowed_transitions,
        "allowed_status_transitions": status_transitions,
        "history": history,
        "status_history": status_history,
    }))
}

/// The status changes of an order (pause, resumption, completion,
/// cancellation), newest first, from the audit rows written with them: who
/// changed the status, when, and the reason given. The phase history above
/// holds phase changes only (QA T2-33); a pause reason is the note of its
/// status change (QA T2-34). Audit rows of orders are kept for the configured
/// retention (`cleanup_audit_log_days`, 365 days by default).
async fn load_order_status_history(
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

fn lifecycle_gate_err(phase: &str, reasons: &[String]) -> axum::response::Response {
    let mut body = serde_json::json!({
        "error": StatusCode::UNPROCESSABLE_ENTITY
            .canonical_reason()
            .unwrap_or("error"),
        "message": format!("Order cannot move to {phase} yet"),
        "blocking_reasons": reasons,
    });
    // The outdated estimate has its own code (owner 2026-11-11): a new
    // estimate must be made and signed.
    if reasons
        .iter()
        .any(|reason| reason == ESTIMATE_OUTDATED_REASON)
    {
        body["code"] = serde_json::json!(ESTIMATE_OUTDATED_CODE);
    }
    (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response()
}

/// The blocking reason of an outdated signed estimate (owner 2026-11-11).
pub(crate) const ESTIMATE_OUTDATED_REASON: &str =
    "The signed cost estimate no longer matches the order; a new estimate must be signed";
const ESTIMATE_OUTDATED_CODE: &str = "estimate_outdated";

/// The stale-estimate rule on the order (owner 2026-10-25; QA 2026-11-11,
/// F3): the order's current quote is accepted, but the order now holds more
/// money than it states, or the terms its newest estimate document states
/// changed since it was made. Money means the lines' quantities, unit prices
/// and VAT rates (so the sum and the VAT): a renamed service or a note leaves
/// the estimate current (owner 2026-11-11). The lines are compared per unit
/// price and VAT rate: the order may hold fewer units of a quoted price and
/// rate than the quote (approved interpreter hours below the plan, a
/// delivered visit split off a planned block, a cancelled service), never
/// more, and no price or rate the quote does not state (owner 2026-11-13:
/// actuals that only lower the amount need no new signature; a new line, more
/// units, a changed price or rate do). For a negative price (a discount)
/// fewer units are more money. The order's lines are the open (not invoiced,
/// not cancelled) ones and the invoiced ones the quote was made from. A
/// quoted line without a VAT rate counts as 0 %, as on the invoice (QA
/// 2026-11-11, B-17: such a quote was reported as outdated with an equal
/// sum). The terms are the prepayment and the contracting party
/// (`prepayment_terms_changed_at`,
/// `contracting_party_changed_at`). `reasons` names what changed: `lines`
/// (a line, a quantity or a price), `vat` (only a VAT rate), `prepayment`,
/// `contracting_party`. `None` while the estimate is current.
///
/// `open_quote`: the same money rule for a current quote still in `draft` or
/// `sent`, so marking an outdated draft as sent can be confirmed first (QA
/// 2026-12-08, T1-05); the prepayment and party terms are compared with an
/// estimate document only a signed quote has, so they stay out of it.
/// Whether an `order_leistungen` row participates in `estimate_outdated`
/// comparison against the order's current quote (mirrors `load_estimate_outdated`
/// `order_lines` CTE; QA 2026-12-08, T1-11).
#[cfg_attr(not(test), allow(dead_code))]
fn estimate_outdated_includes_order_line(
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

async fn load_estimate_outdated(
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

fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

async fn load_order_process_readiness(
    state: &AppState,
    order_id: Uuid,
    patient_id: Option<Uuid>,
) -> Result<OrderProcessReadiness, axum::response::Response> {
    let gate_row = sqlx::query(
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
    })?;

    let Some(gate_row) = gate_row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };
    let order_currency = gate_row
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());

    let finance_row = sqlx::query(
        r#"SELECT COUNT(*) FILTER (
                    WHERE status = 'overdue'
                      AND total_gross - COALESCE(credited_amount, 0) > COALESCE(paid_amount, 0)
                                         + COALESCE(prepayment_applied_amount, 0)
                ) AS overdue_invoice_count,
                  COALESCE(
                    SUM(
                        CASE
                            WHEN status NOT IN ('draft', 'paid', 'cancelled')
                             AND UPPER(currency) = $3
                            THEN GREATEST(
                                total_gross
                                - COALESCE(credited_amount, 0)
                                - COALESCE(paid_amount, 0)
                                - COALESCE(prepayment_applied_amount, 0),
                                0
                            )
                            ELSE 0
                        END
                    ),
                    0
                ) + COALESCE((
                    SELECT SUM(balance.released_remaining_receivable_gross)
                    FROM external_invoices external
                    JOIN external_invoice_receivable_balances balance
                      ON balance.external_invoice_id = external.id
                    WHERE external.patient_id = $1
                      AND UPPER(external.currency) = $3
                ), 0) AS outstanding_balance,
                  COALESCE((
                    SELECT SUM(balance.released_remaining_receivable_gross)
                    FROM external_invoices external
                    JOIN external_invoice_receivable_balances balance
                      ON balance.external_invoice_id = external.id
                    WHERE external.patient_id = $1
                      AND UPPER(external.currency) = $3
                ), 0) AS external_receivable,
                  COUNT(*) FILTER (
                    WHERE order_id = $2
                      AND invoice_type = 'advance'
                      AND status NOT IN ('draft', 'cancelled')
                      AND (total_gross <= 0 OR COALESCE(credited_amount, 0) < total_gross)
                ) AS advance_invoice_count,
                  COUNT(*) FILTER (
                    WHERE order_id = $2
                      AND invoice_type = 'advance'
                      AND status = 'paid'
                      AND COALESCE(paid_amount, 0) > 0
                      AND (total_gross <= 0 OR COALESCE(credited_amount, 0) < total_gross)
                ) AS paid_advance_invoice_count
           FROM invoices
           WHERE patient_id = $1"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(&order_currency)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = ?patient_id, order_id = %order_id, "load order finance gates");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order process gates",
        )
    })?;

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
    // The client had signed; a later change of the services reset both
    // signatures (owner 2026-11-19: keeps resetting) — the to-do names it.
    let signature_reset: bool = gate_row.try_get("signature_reset").unwrap_or(false);
    let overdue_invoice_count: i64 = finance_row
        .try_get("overdue_invoice_count")
        .unwrap_or_default();
    let outstanding_balance: rust_decimal::Decimal = finance_row
        .try_get("outstanding_balance")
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

    // Net of the money GMED holds, like reminders and the statement (R3-11).
    let (overdue_invoice_count, outstanding_balance) = match patient_id {
        Some(patient_id) => {
            let net_invoices =
                crate::routes::debt_management::load_net_open_invoices(state, patient_id)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, %order_id, "load net open invoices");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load order process gates",
                        )
                    })?;
            let (overdue, open) = crate::routes::debt_management::net_debt_figures_for_currency(
                net_invoices.iter(),
                &order_currency,
            );
            (overdue, open + external_receivable)
        }
        None => (overdue_invoice_count, outstanding_balance),
    };
    let debt_management = crate::routes::debt_management::load_order_debt_management_state(
        state,
        order_id,
        overdue_invoice_count,
        outstanding_balance,
    )
    .await?;
    let debt_hold = debt_management.blocking;
    // No manual billing release (owner decision 2026-10-05): debts, the signed
    // order (or a covering package) and the payment tracking already decide
    // whether an order may go ahead.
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
    // Payment progress is tracked and notified independently of operational access.

    let payment_tracking: serde_json::Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('status',payment_status,'required_amount',required_amount::text,'received_amount',received_amount::text,'remaining_amount',remaining_amount::text,'currency',currency,'due_at',prepayment_due_at) FROM order_payment_tracking WHERE order_id=$1"
    ).bind(order_id).fetch_optional(&state.db).await.map_err(|error| {
        tracing::error!(%error,"load order payment tracking");
        err(StatusCode::INTERNAL_SERVER_ERROR,"Failed to load payment tracking")
    })?.unwrap_or(serde_json::Value::Null);
    // The stale-estimate rule on the order (QA 2026-11-11, F3): shown in the
    // workspace; it blocks the start of execution (`load_order_transition_gate`).
    let estimate_outdated = load_estimate_outdated(state, order_id, false)
        .await?
        .unwrap_or(serde_json::Value::Null);
    // A draft or sent quote the order outgrew: marking it sent asks first
    // (QA 2026-12-08, T1-05).
    let open_estimate_outdated = load_estimate_outdated(state, order_id, true)
        .await?
        .unwrap_or(serde_json::Value::Null);
    let execution_ready = blocking_reasons.is_empty();

    Ok(OrderProcessReadiness {
        execution_ready,
        blocking_reasons: blocking_reasons.clone(),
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

async fn ensure_order_planning_preparation_state(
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
    // The set-up after a conversion runs past its commit: when it failed, the
    // first read creates the row and still takes the lead's interpreter and
    // non-medical needs along (QA 2026-10-30).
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

async fn load_order_planning_readiness(
    state: &AppState,
    order_id: Uuid,
) -> Result<OrderPlanningReadiness, axum::response::Response> {
    ensure_order_planning_preparation_state(state, order_id).await?;

    let planning_row = sqlx::query(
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
    })?;

    let Some(planning_row) = planning_row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };

    let appointment_counts = sqlx::query(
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
    })?;

    let treatment_plan_status: String = planning_row
        .try_get("treatment_plan_status")
        .unwrap_or_else(|_| "draft".to_string());
    let treatment_plan_note: Option<String> = planning_row
        .try_get("treatment_plan_note")
        .unwrap_or_default();
    // A purely non-medical order (concierge, interpreter, consulting) has no
    // medical appointment to confirm; the manager switches the requirement off.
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
    // A concierge service linked to the order directly (Services page or the
    // order's blocker) is a non-medical booking like a non-medical
    // appointment; a confirmed one clears the gate (QA 2026-11-11 L1). A
    // service with an appointment is counted in `non_medical_total` through
    // that appointment, and if the service itself is confirmed while its
    // linked non-medical appointment is still planned, count that appointment
    // once as confirmed (deduped by appointment_id).
    let (linked_services_total, linked_services_confirmed): (i64, i64) = sqlx::query_as(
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
    })?;
    let appointment_linked_services_confirmed: i64 = sqlx::query_scalar(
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
    })?;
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

    // One booked interpreter no longer settles a plan of many visits: every
    // open medical appointment that needs an interpreter gets one and every
    // such booking is accepted. When all medical visits explicitly set
    // interpreter_needed = false (e.g. Russian-speaking doctor), the gate does
    // not deadlock; an order with no medical visits still needs at least one
    // interpreter booking when interpreter_required is enabled.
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

async fn ensure_order_execution_flow_state(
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

async fn ensure_order_followup_flow_state(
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

fn pending_when_required(status: String, required: bool) -> String {
    if required && status == "not_required" {
        "pending".to_string()
    } else {
        status
    }
}

async fn load_order_execution_readiness(
    state: &AppState,
    order_id: Uuid,
) -> Result<OrderExecutionReadiness, axum::response::Response> {
    ensure_order_execution_flow_state(state, order_id).await?;

    let execution_row = sqlx::query(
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
    })?;

    let Some(execution_row) = execution_row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };

    let evidence_row = sqlx::query(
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
    })?;

    let delivered_leistungen: i64 = sqlx::query_scalar(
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
    })?;

    let concierge_counts = sqlx::query(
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
    let (concierge_completed, concierge_open): (i64, i64) = match concierge_counts {
        Ok(row) => (
            row.try_get("concierge_completed").unwrap_or_default(),
            row.try_get("concierge_open").unwrap_or_default(),
        ),
        Err(_) => (0, 0),
    };

    let approved_interpreter_reports: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*)
           FROM interpreter_reports ir
           JOIN appointments a ON a.id = ir.appointment_id
           WHERE a.order_id = $1
             AND ir.approval_status = 'approved'"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_default();

    let open_execution_checklist_count: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*)
           FROM workflow_checklist_items
           WHERE order_id = $1
             AND checklist_key = 'order_execution'
             AND NOT is_completed"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_default();

    let execution_documents: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*)
           FROM documents
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_default();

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
    let medical_required: bool = execution_row.try_get("medical_required").unwrap_or(true);
    let non_medical_required: bool = execution_row
        .try_get("non_medical_required")
        .unwrap_or(false);
    let interpreter_required: bool = execution_row
        .try_get("interpreter_required")
        .unwrap_or(false);
    // The execution row starts as "not_required"; once planning requires the
    // service, that value would read as done while the gate still blocks.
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

    // Evidence-first readiness: completed visits, concierge services, and
    // approved interpreter reports satisfy their gates automatically once no
    // open items remain, while manual overrides remain supported.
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
    // Deviations only block closure when actively flagged for monitoring.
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

    Ok(OrderExecutionReadiness {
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
            // Open visits with a booked or needed interpreter: the tile of
            // interpreter reports counts them like the visit cards (QA T2-18).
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
    })
}

async fn load_order_followup_readiness(
    state: &AppState,
    order_id: Uuid,
) -> Result<OrderFollowupReadiness, axum::response::Response> {
    load_order_followup_readiness_scoped(state, order_id, FollowupVisitScope::All).await
}

/// Which follow-up visits the readiness counts: staff see every visit, the
/// patient portal only those released to the patient.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FollowupVisitScope {
    All,
    ReleasedToPortal,
}

async fn load_order_followup_readiness_scoped(
    state: &AppState,
    order_id: Uuid,
    scope: FollowupVisitScope,
) -> Result<OrderFollowupReadiness, axum::response::Response> {
    let released_only = scope == FollowupVisitScope::ReleasedToPortal;
    ensure_order_followup_flow_state(state, order_id).await?;

    let followup_row = sqlx::query(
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
                  off.followup_summary,
                  o.patient_id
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
    })?;

    let Some(followup_row) = followup_row else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };

    let patient_id: Uuid = followup_row.try_get("patient_id").unwrap_or_default();

    let followup_visits = load_followup_visits_scoped(&state.db, order_id, released_only)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, "load follow-up appointment activity");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order follow-up flow",
            )
        })?;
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

    let reminder_row = sqlx::query(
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
    })?;

    let task_row = sqlx::query(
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
    })?;

    let results_portal_shares: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*)
           FROM document_shares ds
           JOIN documents d ON d.id = ds.document_id
           JOIN patient_assignments pa ON pa.user_id = ds.shared_with_user_id
           WHERE d.order_id = $1
             AND pa.patient_id = $2
             AND pa.revoked_at IS NULL
             AND ds.revoked_at IS NULL
             AND ds.channel = 'patient_portal'"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_default();

    // Follow-up reminders created from the order page are attached to this
    // appointment of the order (the latest completed one, else the latest
    // one still open), so they count for the order.
    let reminder_anchor = sqlx::query(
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
    .unwrap_or_default();
    let reminder_anchor_appointment_id = reminder_anchor
        .as_ref()
        .and_then(|row| row.try_get::<Uuid, _>("id").ok());

    let closure_anchor_at: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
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
    .unwrap_or_default();

    let suggested_package_end_date: Option<chrono::NaiveDate> = sqlx::query_scalar(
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
    .flatten();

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
    // A milestone is ready when it is done or not needed, when a follow-up
    // visit or reminder exists for it, or when the follow-up section planned
    // it: status "scheduled" with a date.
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

    // German calendar arithmetic (QA 2026-11-11 L6): 182 UTC days put the
    // 6-month date one day and, across the DST change, one hour late; the
    // patient saw it in the portal too. One month is a calendar month as the
    // order page counts it, not 30 days (QA T2-32: 07.01. beside 08.01.).
    let recommended_followup_1w_at =
        closure_anchor_at.map(|value| crate::app_time::add_local_days(value, 7));
    let recommended_followup_1m_at =
        closure_anchor_at.map(|value| crate::app_time::add_local_months(value, 1));
    let recommended_followup_6m_at =
        closure_anchor_at.map(|value| crate::app_time::add_local_months(value, 6));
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
    // Operational follow-up / closure is decoupled from billing (late outlays
    // and consolidated invoices may arrive months after completion). Report
    // `billing_closed` as informational metadata without blocking follow-up.
    let billing_closure_reasons = load_order_billing_closure_blockers(state, order_id).await?;
    let billing_closed = billing_closure_reasons.is_empty();
    // Staff see what keeps billing open before they complete the order (a
    // warning, never a block, QA T2-01); the patient's own view does not.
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
            // Visits of a milestone that are neither completed nor cancelled:
            // the milestone cannot be completed before them, and they block
            // the order's completion even when the milestone is not required.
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

fn patient_recheck_err(
    readiness: &crate::routes::patients::PatientRecheckReadiness,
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

pub(crate) async fn ensure_created_order_state(
    state: &AppState,
    order_id: Uuid,
    actor_id: Uuid,
) -> Result<(), axum::response::Response> {
    let preparing: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM orders WHERE id=$1 AND intake_state='draft')",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to initialize order",
        )
    })?;
    if preparing {
        return Ok(());
    }
    ensure_order_planning_preparation_state(state, order_id).await?;
    // The planning row appears only once the order has left its draft, so the
    // lead's interpreter and non-medical needs are seeded here. Seeding while the
    // wizard still prepares the draft finds no row to update.
    let source_lead_id = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT source_lead_id FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_id = %order_id, "load created order source lead");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to initialize order",
        )
    })?
    .flatten();
    if let Some(source_lead_id) = source_lead_id {
        initialize_order_planning_from_lead(state, order_id, source_lead_id).await?;
    }
    ensure_order_execution_flow_state(state, order_id).await?;
    ensure_order_followup_flow_state(state, order_id).await?;
    crate::routes::debt_management::ensure_order_debt_management_state(state, order_id).await?;
    let patient_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, order_id = %order_id, "load created order subject");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to initialize order",
                )
            })?
            .flatten();
    if patient_id.is_some() {
        crate::routes::workflow_checklists::ensure_default_order_workflow(
            state,
            order_id,
            Some(actor_id),
        )
        .await?;
    }
    Ok(())
}

async fn initialize_order_planning_from_lead(
    state: &AppState,
    order_id: Uuid,
    lead_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"UPDATE order_planning_preparation AS planning
           SET interpreter_required = source.requires_interpreter,
               interpreter_briefing_status = CASE
                   WHEN source.requires_interpreter THEN 'pending'
                   ELSE planning.interpreter_briefing_status
               END,
               non_medical_required = source.requires_non_medical
           FROM (
               SELECT
                   COALESCE(needs_interpreter, false)
                       OR COALESCE(services, ARRAY[]::text[])
                          && ARRAY['interpreter_support']::text[]
                       AS requires_interpreter,
                   COALESCE(services, ARRAY[]::text[])
                       && ARRAY[
                           'driver',
                           'concierge',
                           'concierge_support',
                           'medical-transport',
                           'medical_transport',
                           'air-ambulance',
                           'air_ambulance',
                           'business-aviation',
                           'business_aviation',
                           'document_translation',
                           'visa_support'
                       ]::text[]
                       AS requires_non_medical
               FROM leads
               WHERE id = $2
           ) AS source
           WHERE planning.order_id = $1
             AND planning.updated_at = planning.created_at"#,
    )
    .bind(order_id)
    .bind(lead_id)
    .execute(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_id = %order_id, lead_id = %lead_id, "initialize order planning from lead");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to initialize order",
        )
    })?;
    Ok(())
}

/// The planning row is created together with the lead's order, long before the
/// wizard collects the requested services, so the initial seeding sees an empty
/// lead. At conversion the lead is final: carry its interpreter and non-medical
/// needs over. It only switches requirements on and never removes a manager's choice.
pub(crate) async fn carry_lead_needs_into_order_planning(
    state: &AppState,
    order_id: Uuid,
    lead_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE order_planning_preparation AS planning
           SET interpreter_required = planning.interpreter_required OR source.requires_interpreter,
               interpreter_briefing_status = CASE
                   WHEN source.requires_interpreter
                        AND planning.interpreter_briefing_status = 'not_needed' THEN 'pending'
                   ELSE planning.interpreter_briefing_status
               END,
               non_medical_required = planning.non_medical_required OR source.requires_non_medical
           FROM (
               SELECT
                   COALESCE(needs_interpreter, false)
                       OR COALESCE(services, ARRAY[]::text[])
                          && ARRAY['interpreter_support']::text[]
                       AS requires_interpreter,
                   COALESCE(services, ARRAY[]::text[])
                       && ARRAY[
                           'driver',
                           'concierge',
                           'concierge_support',
                           'medical-transport',
                           'medical_transport',
                           'air-ambulance',
                           'air_ambulance',
                           'business-aviation',
                           'business_aviation',
                           'document_translation',
                           'visa_support'
                       ]::text[]
                       AS requires_non_medical
               FROM leads
               WHERE id = $2
           ) AS source
           WHERE planning.order_id = $1
             AND (source.requires_interpreter OR source.requires_non_medical)"#,
    )
    .bind(order_id)
    .bind(lead_id)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Resolve the clinical episode an order belongs to (RFC D8). An explicit
/// `case_id` must belong to the order's subject; otherwise the lead's case is
/// used when there is one.
async fn resolve_order_case(
    state: &AppState,
    case_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    source_lead_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    if let Some(case_id) = case_id {
        let row = match sqlx::query(
            "SELECT patient_id, lead_id, source_lead_id FROM cases WHERE id = $1",
        )
        .bind(case_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, case_id = %case_id, "validate order case");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        };
        let Some(row) = row else {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Case not found"));
        };
        let case_patient_id = row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let case_lead_id = row
            .try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default();
        let case_source_lead_id = row
            .try_get::<Option<Uuid>, _>("source_lead_id")
            .unwrap_or_default();
        let matches_patient = patient_id.is_some() && case_patient_id == patient_id;
        let matches_lead = source_lead_id.is_some()
            && (case_lead_id == source_lead_id || case_source_lead_id == source_lead_id);
        if !matches_patient && !matches_lead {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Case does not belong to the order subject",
            ));
        }
        return Ok(Some(case_id));
    }

    let Some(source_lead_id) = source_lead_id else {
        return Ok(None);
    };
    match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM cases WHERE lead_id = $1 OR source_lead_id = $1",
    )
    .bind(source_lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => Ok(value),
        Err(error) => {
            tracing::error!(error = %error, source_lead_id = %source_lead_id, "resolve lead case for order");
            Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))
        }
    }
}

async fn create_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateOrderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }

    let CreateOrderRequest {
        patient_id,
        contract_id,
        needs_description,
        source_lead_id,
        case_id,
        date_from,
        date_to,
        prepayment_required,
        prepayment_amount,
        prepayment_due_at,
    } = body;
    let prepayment = match parse_create_order_prepayment(
        prepayment_required,
        prepayment_amount.as_deref(),
        prepayment_due_at.as_deref(),
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    // The payment terms are set by the roles that prepare orders in the order
    // and lead wizards.
    if prepayment.is_some() && !matches!(auth.role, Role::Ceo | Role::PatientManager) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the CEO or a patient manager can require a prepayment",
        );
    }
    let date_from = match parse_optional_order_date(date_from.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let date_to = match parse_optional_order_date(date_to.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = validate_order_date_range(date_from, date_to) {
        return resp;
    }
    if patient_id.is_none() && source_lead_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order requires patient_id or source_lead_id",
        );
    }

    if let Some(source_lead_id) = source_lead_id {
        let existing = match sqlx::query(
            r#"SELECT id, order_number, patient_id, created_at
               FROM orders
               WHERE source_lead_id = $1"#,
        )
        .bind(source_lead_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, source_lead_id = %source_lead_id, "find source lead order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Some(row) = existing {
            let order_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            match can_access_order_preparation(&state, &auth, order_id, None).await {
                Ok(true) => {}
                // The lead's order is another manager's (QA T2-39): the
                // wizard names that instead of a failed order creation.
                Ok(false) => {
                    return coded_err(
                        StatusCode::FORBIDDEN,
                        "lead_order_of_another_manager",
                        "Another manager prepares the order of this lead",
                    );
                }
                Err(resp) => return resp,
            }
            if let Err(resp) = ensure_created_order_state(&state, order_id, auth.user_id).await {
                return resp;
            }
            if let Err(resp) =
                initialize_order_planning_from_lead(&state, order_id, source_lead_id).await
            {
                return resp;
            }
            return (
                StatusCode::OK,
                Json(serde_json::json!({
                    "id": order_id,
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
                    "lead_id": source_lead_id,
                    "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "idempotent_replay": true,
                })),
            )
                .into_response();
        }
    }

    if let Some(patient_id) = patient_id
        && let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await
    {
        return resp;
    }
    // Art. 18 DSGVO: a restricted patient gets no new orders.
    if let Some(patient_id) = patient_id
        && let Err(resp) = super::patients::ensure_patient_processing_allows(
            &state,
            patient_id,
            "creating an order",
        )
        .await
    {
        return resp;
    }

    let lead_wizard_draft_allowed = if let Some(source_lead_id) = source_lead_id {
        let lead = match sqlx::query(
            "SELECT converted_patient_id, qualification_status FROM leads WHERE id = $1",
        )
        .bind(source_lead_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
            Err(error) => {
                tracing::error!(error = %error, source_lead_id = %source_lead_id, "validate source lead");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let converted_patient_id = lead
            .try_get::<Option<Uuid>, _>("converted_patient_id")
            .unwrap_or_default();
        let qualification_status = lead
            .try_get::<String, _>("qualification_status")
            .unwrap_or_default();
        match patient_id {
            None if converted_patient_id.is_some() => {
                return err(
                    StatusCode::CONFLICT,
                    "Converted lead must use its patient context",
                );
            }
            Some(patient_id)
                if converted_patient_id != Some(patient_id)
                    || qualification_status != "converted" =>
            {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Source lead is not converted to this patient",
                );
            }
            _ => {}
        }
        patient_id.is_some()
    } else {
        false
    };

    if let Some(contract_id) = contract_id {
        let contract = match sqlx::query(
            "SELECT patient_id, lead_id, status FROM framework_contracts WHERE id = $1",
        )
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Framework contract not found",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, contract_id = %contract_id, "validate contract");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        // A terminated contract is final; the order needs a new contract.
        if contract.try_get::<String, _>("status").unwrap_or_default() == "terminated" {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Framework contract was terminated; create a new contract",
            );
        }
        let contract_patient_id = contract
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let contract_lead_id = contract
            .try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default();
        let belongs_to_subject = match patient_id {
            Some(patient_id) => contract_patient_id == Some(patient_id),
            None => {
                (source_lead_id.is_some() && contract_lead_id == source_lead_id)
                    || match can_reuse_patient_contract(
                        &state,
                        &auth,
                        source_lead_id,
                        contract_patient_id,
                    )
                    .await
                    {
                        Ok(allowed) => allowed,
                        Err(response) => return response,
                    }
            }
        };
        if !belongs_to_subject {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                if patient_id.is_some() {
                    "Framework contract does not belong to patient"
                } else {
                    "Framework contract does not belong to lead"
                },
            );
        }
    }

    if let Some(patient_id) = patient_id {
        let patient_recheck =
            match crate::routes::patients::load_patient_recheck_readiness(&state, patient_id).await
            {
                Ok(Some(readiness)) => readiness,
                Ok(None) => return err(StatusCode::NOT_FOUND, "Patient not found"),
                Err(resp) => return resp,
            };

        if !patient_recheck.can_create_order {
            if lead_wizard_draft_allowed {
                state.audit_sender.try_send(audit::domain_event(
                    "create_order_draft_before_recheck",
                    Some(auth.user_id),
                    "patient",
                    Some(patient_id),
                    serde_json::json!({
                        "source_lead_id": source_lead_id,
                        "blocking_reasons": patient_recheck.blocking_reasons.clone(),
                    }),
                ));
            } else {
                state.audit_sender.try_send(audit::domain_event(
                    "create_order_blocked_recheck",
                    Some(auth.user_id),
                    "patient",
                    Some(patient_id),
                    serde_json::json!({
                        "blocking_reasons": patient_recheck.blocking_reasons.clone(),
                        "recheck": patient_recheck.payload.clone(),
                    }),
                ));
                return patient_recheck_err(&patient_recheck);
            }
        }
    }

    let case_id = match resolve_order_case(&state, case_id, patient_id, source_lead_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let repeat_patient: Option<Uuid> = if let Some(lead_id) = source_lead_id {
        match sqlx::query_scalar(
            "SELECT repeat_patient_id FROM leads WHERE id=$1 AND converted_patient_id IS NULL",
        )
        .bind(lead_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(value) => value.flatten(),
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load repeat intake",
                );
            }
        }
    } else {
        None
    };
    if let Some(patient_id) = repeat_patient
        && let Err(response) = ensure_patient_access(&state, &auth, patient_id).await
    {
        return response;
    }

    // An order for an existing patient attaches to the patient's current
    // signed framework contract unless the caller picked one explicitly, so
    // repeat orders inherit the contract date and per-contract numbering.
    let contract_id = match (contract_id, patient_id.or(repeat_patient)) {
        (Some(id), _) => Some(id),
        (None, Some(owner_patient_id)) => {
            match sqlx::query_scalar::<_, Uuid>(
                r#"SELECT id
                   FROM framework_contracts
                   WHERE patient_id = $1
                     AND status = 'signed'
                   ORDER BY COALESCE(signed_at, created_at) DESC, created_at DESC
                   LIMIT 1"#,
            )
            .bind(owner_patient_id)
            .fetch_optional(&state.db)
            .await
            {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(error = %error, patient_id = %owner_patient_id, "resolve default framework contract");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        (None, None) => None,
    };

    let seq: i64 = match sqlx::query_scalar!("SELECT nextval('order_number_seq') AS \"v!\"")
        .fetch_one(&state.db)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "seq");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let num = gen_order_number(seq);

    match sqlx::query_as::<_, CreatedOrderRow>(
        r#"INSERT INTO orders (
               order_number,
               patient_id,
               contract_id,
               needs_description,
               source_lead_id,
               case_id,
               date_from,
               date_to,
               created_by, intake_state,
               prepayment_required, prepayment_amount, prepayment_due_at
           )
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
           ON CONFLICT (source_lead_id) WHERE source_lead_id IS NOT NULL DO NOTHING
           RETURNING id, order_number, created_at"#,
    )
    .bind(num)
    .bind(patient_id.or(repeat_patient))
    .bind(contract_id)
    .bind(needs_description)
    .bind(source_lead_id)
    .bind(case_id)
    .bind(date_from)
    .bind(date_to)
    .bind(auth.user_id)
    .bind(if repeat_patient.is_some() {
        "draft"
    } else {
        "legacy"
    })
    .bind(prepayment.is_some())
    .bind(prepayment.as_ref().map(|value| value.amount))
    .bind(prepayment.as_ref().and_then(|value| value.due_at))
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(r)) => {
            let order_number = r.order_number.clone();
            if let Err(resp) = ensure_created_order_state(&state, r.id, auth.user_id).await {
                return resp;
            }
            if let Some(source_lead_id) = source_lead_id
                && let Err(resp) =
                    initialize_order_planning_from_lead(&state, r.id, source_lead_id).await
            {
                return resp;
            }
            // A third-party payer declared on the lead pays this order.
            if let Some(source_lead_id) = source_lead_id
                && let Err(error) = super::lead_payer::sync_lead_order_payers(
                    &state.db,
                    source_lead_id,
                    auth.user_id,
                )
                .await
            {
                tracing::error!(%error, order_id = %r.id, "order payer from lead declaration");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            // An order of a converted patient starts with the third party the
            // patient's payer declaration names (unless staff set a default
            // payer relation).
            if source_lead_id.is_none()
                && let Some(patient_id) = patient_id
                && let Err(error) = super::lead_payer::preset_patient_order_payer(
                    &state.db,
                    r.id,
                    patient_id,
                    auth.user_id,
                )
                .await
            {
                tracing::error!(%error, order_id = %r.id, "order payer from patient declaration");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            state.audit_sender.try_send(audit::domain_event(
                "create_order",
                Some(auth.user_id),
                "order",
                Some(r.id),
                serde_json::json!({
                    "order_number": order_number.clone(),
                    "patient_id": patient_id,
                    "lead_id": source_lead_id,
                }),
            ));
            if let Err(resp) = crate::routes::workflow_lifecycle::record_event(
                &state,
                crate::routes::workflow_lifecycle::RecordEvent {
                    entity_type: "order",
                    entity_id: r.id,
                    from_stage: None,
                    to_stage: "discovery",
                    transition_kind: "created",
                    changed_by: Some(auth.user_id),
                    note: None,
                    metadata: serde_json::json!({
                        "order_number": order_number.clone(),
                        "patient_id": patient_id,
                        "lead_id": source_lead_id,
                    }),
                },
            )
            .await
            {
                return resp;
            }
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.created",
                r.id,
                serde_json::json!({
                    "order_number": order_number.clone(),
                    "patient_id": patient_id,
                    "lead_id": source_lead_id,
                    "phase": "discovery",
                }),
            )
            .await;
            tracing::info!(by = %auth.user_id, order = %order_number, "Order created");
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "id": r.id,
                    "order_number": order_number,
                    "patient_id": patient_id,
                    "lead_id": source_lead_id,
                    "case_id": case_id,
                    "date_from": date_from.map(|value| value.to_string()),
                    "date_to": date_to.map(|value| value.to_string()),
                    "created_at": r.created_at,
                })),
            )
                .into_response()
        }
        Ok(None) => {
            let Some(source_lead_id) = source_lead_id else {
                tracing::error!("order insert returned no row without a source lead");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            };

            match sqlx::query_as::<_, CreatedOrderRow>(
                "SELECT id, order_number, created_at FROM orders WHERE source_lead_id = $1",
            )
            .bind(source_lead_id)
            .fetch_optional(&state.db)
            .await
            {
                Ok(Some(r)) => {
                    if let Err(resp) = ensure_created_order_state(&state, r.id, auth.user_id).await
                    {
                        return resp;
                    }
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "id": r.id,
                            "order_number": r.order_number,
                            "patient_id": patient_id,
                            "lead_id": source_lead_id,
                            "created_at": r.created_at,
                            "idempotent_replay": true,
                        })),
                    )
                        .into_response()
                }
                Ok(None) => {
                    tracing::error!(source_lead_id = %source_lead_id, "conflicting source lead order not found");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                }
                Err(e) => {
                    tracing::error!(error = %e, source_lead_id = %source_lead_id, "load conflicting source lead order");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                }
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "create order");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn get_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    // Every role that lists orders (orders.view) may open the ones it can
    // access; the order-scope check below applies to each of them.
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }

    let order = match sqlx::query(
        r#"SELECT o.id, o.order_number,
                  COALESCE(o.patient_id, l.converted_patient_id) AS patient_id,
                  o.source_lead_id, o.contract_id,
                  o.case_id, cs.case_id AS case_code,
                  o.phase, o.status, o.needs_description, o.signed_patient,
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
    let needs_description = order
        .try_get::<Option<String>, _>("needs_description")
        .unwrap_or_default();
    let signed_patient = order.try_get::<bool, _>("signed_patient").unwrap_or(false);
    let signed_agency = order.try_get::<bool, _>("signed_agency").unwrap_or(false);
    // Which version the client signed, and whether changes wait for a new
    // signature (QA C3-01).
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
        match can_access_scoped_order(&state, &auth, order_db_id, patient_id).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(resp) => return resp,
        }
        return match scoped_order_detail(&state, &order, order_db_id, read_scope).await {
            Ok(payload) => Json(payload).into_response(),
            Err(resp) => resp,
        };
    }

    match can_access_order_preparation(&state, &auth, order_db_id, patient_id).await {
        Ok(true) => {}
        Ok(false) => return order_draft_refusal(&state, &auth, order_db_id).await,
        Err(resp) => return resp,
    }

    let (order_date_from, order_date_to) =
        match sqlx::query("SELECT date_from, date_to FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&state.db)
            .await
        {
            Ok(row) => (
                row.try_get::<Option<chrono::NaiveDate>, _>("date_from")
                    .unwrap_or_default(),
                row.try_get::<Option<chrono::NaiveDate>, _>("date_to")
                    .unwrap_or_default(),
            ),
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "load order service period");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };

    let leistungen = match sqlx::query(
        r#"SELECT ol.id, ol.description, ol.quantity, ol.unit_price, ol.currency, ol.vat_rate,
                  ol.patient_billable, ol.not_billable_reason,
                  ol.discount_percent,
                  ol.is_cost_passthrough, ol.status, ol.delivered_at, ol.service_date,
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
           ORDER BY ol.created_at"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order services");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order services",
            );
        }
    };

    let can_view_medical = auth.can(Capability::PatientsMedicalView);
    let visible_needs_description = can_view_medical.then_some(needs_description).flatten();
    // The requested specialties, German as the documents print them: the
    // order page fills the catalogue texts' [Fachrichtung n] with them, as
    // the lead wizard and the PDFs do (release QA 2026-11-30). Medical data,
    // like the purpose above.
    let specialty_names = if can_view_medical {
        match order_specialty_names(&state, order_db_id).await {
            Ok(names) => Some(names),
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "load order specialties");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order");
            }
        }
    } else {
        None
    };
    let can_view_line_billing = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
    );
    let can_view_order_costs = matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant);
    let mut leist_json = Vec::new();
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
        // Payment state from the invoices that still bill the service after
        // credit notes, never from a credited invoice's stored status.
        // «Erfasst, nicht berechnen»: nothing is owed for the service, so it
        // is not a service still waiting for an invoice.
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
            // The day stated when the service was marked delivered by hand.
            "service_date": l.try_get::<Option<chrono::NaiveDate>, _>("service_date").unwrap_or_default().map(|v| v.to_string()),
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
            // Readable charge source (QA C3-11): the visit's date always, its
            // title only for readers of medical data (it can name the
            // treatment), the reported hours of an interpreter report.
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

    let preparing =
        match sqlx::query_scalar::<_, bool>("SELECT intake_state='draft' FROM orders WHERE id=$1")
            .bind(order_id)
            .fetch_one(&state.db)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(%error, %order_id, "load order preparation state");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order");
            }
        };
    if preparing {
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

    let external_invoice_rows = match sqlx::query(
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
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order external invoices");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order external invoices",
            );
        }
    };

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

    let process_gate_readiness =
        match load_order_process_readiness(&state, order_id, patient_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let process_gates = process_gate_readiness.payload.clone();
    let mut planning_preparation = match load_order_planning_readiness(&state, order_id).await {
        Ok(value) => value.payload,
        Err(resp) => return resp,
    };
    let mut execution_flow = match load_order_execution_readiness(&state, order_id).await {
        Ok(value) => value.payload,
        Err(resp) => return resp,
    };
    let mut followup_flow = match load_order_followup_readiness(&state, order_id).await {
        Ok(value) => value.payload,
        Err(resp) => return resp,
    };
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
    // The open invoices behind the billing reasons are for the roles that
    // read the billing of the order's lines.
    if !can_view_line_billing && let Some(map) = followup_flow.as_object_mut() {
        map.insert(
            "billing_closure_reasons".to_string(),
            serde_json::Value::Null,
        );
    }
    let lifecycle = match load_order_lifecycle(
        &state,
        order_id,
        &phase,
        &status,
        created_at,
        &process_gate_readiness,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    // A cancelled order (not a contract termination, which has its own
    // settlement) shows what stays as the basis for final billing or a refund.
    let cancellation_reason = order
        .try_get::<Option<String>, _>("cancellation_reason")
        .unwrap_or_default();
    let cancellation = if status == "cancelled"
        && cancellation_reason.as_deref()
            != Some(crate::routes::invoices::termination_settlements::CONTRACT_TERMINATED_REASON)
    {
        let settlement = match state.db.acquire().await {
            Ok(mut conn) => {
                match crate::routes::invoices::termination_settlements::compute_order_settlement(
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
        Some(serde_json::json!({
            "reason": cancellation_reason,
            "cancelled_at": order.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("cancelled_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "cancelled_by": order.try_get::<Option<Uuid>, _>("cancelled_by").unwrap_or_default(),
            "cancelled_by_name": order.try_get::<Option<String>, _>("cancelled_by_name").unwrap_or_default(),
            "settlement": settlement,
        }))
    } else {
        None
    };

    let sanctions_hold = order_sanctions_hold(&state, patient_id, source_lead_id).await;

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

/// The German names of the specialties an order was requested for: its
/// lead's (as `repeat_order_document_context` prints them), else those of its
/// order preparation's catalogue snapshot.
async fn order_specialty_names(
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

/// Whether the sanctions gate holds new work on this order (QA C2-07): the
/// code of the block (`sanctions_review_pending`, `sanctions_confirmed`), so
/// the full order view can say so before an action fails. Staff only — the
/// scoped views and everything a patient, lead or payer sees never carry it
/// (no tipping-off), and it names no person, list entry or reason. Read only:
/// nobody is screened again here.
async fn order_sanctions_hold(
    state: &AppState,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
) -> Option<&'static str> {
    let scope = crate::sanctions::gate::Scope {
        patient_ids: patient_id.into_iter().collect(),
        lead_ids: lead_id.into_iter().collect(),
        ..Default::default()
    };
    if scope.is_empty() {
        return None;
    }
    match crate::sanctions::gate::evaluate(
        state,
        scope,
        crate::sanctions::gate::GateAction::OrderContractWork,
    )
    .await
    {
        Ok(block) => block.map(|block| block.code),
        Err(error) => {
            tracing::error!(%error, "order sanctions hold");
            None
        }
    }
}

/// Notes of an order line as a reader may see them.
///
/// Lines billed from an approved interpreter report used to copy the report's
/// free text into their notes (`Report: …`). The report describes the visit
/// and can carry medical content, while billing reads order lines. New lines
/// only reference the report; for the lines written before, a reader without
/// `patients.medical.view` (billing) gets the reference instead of the text.
/// The stored notes stay unchanged (history is not rewritten), and the report
/// itself remains readable where the appointment's access rules allow it.
pub(crate) fn order_line_notes_for_reader(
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

fn redact_interpreter_report_text(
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
    // Fall back to hiding everything from a copied `Report:` line on when the
    // exact text cannot be matched (e.g. whitespace changed on the report).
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

fn economics_money(value: rust_decimal::Decimal) -> String {
    money::money_string(value)
}

/// Whether an `order_leistungen` row counts toward the order's planned
/// economics (`planned.revenue_*`, `planned.partner_cost_*`).
///
/// Mirrors `order_service_total_gross`, `contracts.rs`, and `budget.rs`:
/// basket actuals (`basket_added_at IS NOT NULL`) are excluded from planned
/// totals whenever the order has at least one non-cancelled billable planned
/// service, while basket-only orders keep counting their billable basket lines.
/// Lines marked «Учтено, не выставлять» (`patient_billable = false`) are never
/// part of planned revenue.
fn economics_line_counts_as_planned(
    currency_matches_order: bool,
    calculation_valid: bool,
    cancelled: bool,
    patient_billable: bool,
    basket_item: bool,
    has_planned_billable: bool,
) -> bool {
    currency_matches_order
        && calculation_valid
        && !cancelled
        && patient_billable
        && !(has_planned_billable && basket_item)
}

/// What the patient still has to pay on an order («Осталось получить»):
/// paid advance cash not applied yet settles the order's open settlement
/// invoices, never the advances' own open rest (QA 2026-11-16 S2-1: an
/// advance of 1.000 paid 400 still asks 600); overpaid cash is netted last.
fn order_patient_open_gross(
    invoice_outstanding: rust_decimal::Decimal,
    advance_outstanding: rust_decimal::Decimal,
    advance_available: rust_decimal::Decimal,
    patient_credit: rust_decimal::Decimal,
) -> rust_decimal::Decimal {
    let zero = rust_decimal::Decimal::ZERO;
    let settlement_open = (invoice_outstanding - advance_available.max(zero)).max(zero);
    (settlement_open + advance_outstanding.max(zero) - patient_credit.max(zero)).max(zero)
}

/// Net revenue and partner cost of an order's pass-through services.
#[derive(Debug, Default, Clone, Copy)]
struct PassthroughAmounts {
    revenue_net: rust_decimal::Decimal,
    cost_net: rust_decimal::Decimal,
}

impl PassthroughAmounts {
    /// Agency margin of the order: revenue less partner cost, both without
    /// the pass-through services, which are re-billed at cost.
    fn margin_of(
        self,
        revenue_net: rust_decimal::Decimal,
        cost_net: rust_decimal::Decimal,
    ) -> rust_decimal::Decimal {
        (revenue_net - self.revenue_net) - (cost_net - self.cost_net)
    }
}

/// The invoices that count for an order's economics, each with the part that
/// belongs to the order (`order_invoice_shares`). An invoice of the order
/// counts in full. A patient invoice without an order bills several orders
/// together (patient billing tab): it counts with its lines that name this
/// order (`source_order_id`), with the credit notes on those lines (a credit
/// note without lines pro rata) and with the same share of what was paid on
/// the invoice, so the figures of its orders add up to the invoice.
/// Parameters: `$1` the order, `$2` its currency, `$3` its patient.
macro_rules! order_invoice_shares_cte {
    () => {
        r#"invoice_credit_totals AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END)
                          FILTER (WHERE COALESCE(jsonb_typeof(transaction.line_items), '') <> 'array'), 0) AS unlined_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END)
                          FILTER (WHERE COALESCE(jsonb_typeof(transaction.line_items), '') <> 'array'), 0) AS unlined_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END)
                          FILTER (WHERE COALESCE(jsonb_typeof(transaction.line_items), '') <> 'array'), 0) AS unlined_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
               GROUP BY transaction.invoice_id
           ), orderless_line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(credited.value ->> 'invoice_line_index', '')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_vat', '')::NUMERIC, 0)), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(transaction.line_items) = 'array'
                        THEN transaction.line_items ELSE '[]'::jsonb END
               ) AS credited(value)
               WHERE invoice.order_id IS NULL
                 AND invoice.patient_id = $3
                 AND UPPER(invoice.currency) = $2
               GROUP BY 1, 2
           ), orderless_own_lines AS (
               SELECT invoice.id AS invoice_id,
                      COALESCE(SUM(COALESCE(NULLIF(line.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS own_net,
                      COALESCE(SUM(COALESCE(NULLIF(line.value ->> 'line_vat', '')::NUMERIC, 0)), 0) AS own_vat,
                      COALESCE(SUM(COALESCE(NULLIF(line.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS own_gross,
                      COALESCE(SUM(COALESCE(credit.amount_net, 0)), 0) AS credited_net,
                      COALESCE(SUM(COALESCE(credit.amount_vat, 0)), 0) AS credited_vat,
                      COALESCE(SUM(COALESCE(credit.amount_gross, 0)), 0) AS credited_gross
               FROM invoices invoice
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                        THEN invoice.line_items ELSE '[]'::jsonb END
               ) WITH ORDINALITY AS line(value, position)
               LEFT JOIN orderless_line_credits credit
                      ON credit.invoice_id = invoice.id
                     AND credit.invoice_line_index = (line.position - 1)::INTEGER
               WHERE invoice.order_id IS NULL
                 AND invoice.patient_id = $3
                 AND UPPER(invoice.currency) = $2
                 AND line.value ->> 'source_order_id' = $1::TEXT
               GROUP BY invoice.id
           ), orderless_shares AS (
               SELECT own.invoice_id,
                      own.own_net,
                      own.own_vat,
                      own.own_gross,
                      ROUND(own.credited_net + CASE WHEN invoice.total_net > 0
                          THEN COALESCE(credit.unlined_net, 0) * own.own_net / invoice.total_net
                          ELSE 0 END, 2) AS credited_net,
                      ROUND(own.credited_vat + CASE WHEN invoice.total_vat > 0
                          THEN COALESCE(credit.unlined_vat, 0) * own.own_vat / invoice.total_vat
                          ELSE 0 END, 2) AS credited_vat,
                      ROUND(own.credited_gross + CASE WHEN invoice.total_gross > 0
                          THEN COALESCE(credit.unlined_gross, 0) * own.own_gross / invoice.total_gross
                          ELSE 0 END, 2) AS credited_gross,
                      invoice.total_gross,
                      invoice.total_gross - COALESCE(credit.amount_gross, 0) AS invoice_due_gross
               FROM orderless_own_lines own
               JOIN invoices invoice ON invoice.id = own.invoice_id
               LEFT JOIN invoice_credit_totals credit ON credit.invoice_id = invoice.id
           ), order_invoice_shares AS (
               SELECT invoice.id AS invoice_id,
                      invoice.total_net AS own_net,
                      invoice.total_vat AS own_vat,
                      invoice.total_gross AS own_gross,
                      COALESCE(credit.amount_net, 0) AS credited_net,
                      COALESCE(credit.amount_vat, 0) AS credited_vat,
                      COALESCE(credit.amount_gross, 0) AS credited_gross,
                      1::NUMERIC AS paid_share
               FROM invoices invoice
               LEFT JOIN invoice_credit_totals credit ON credit.invoice_id = invoice.id
               WHERE invoice.order_id = $1
                 AND UPPER(invoice.currency) = $2
               UNION ALL
               SELECT share.invoice_id,
                      share.own_net,
                      share.own_vat,
                      share.own_gross,
                      share.credited_net,
                      share.credited_vat,
                      share.credited_gross,
                      -- What is paid on the invoice goes to its orders by what
                      -- each still asks for after the credit notes.
                      ROUND(CASE
                          WHEN share.invoice_due_gross > 0
                              THEN LEAST(GREATEST(
                                  (share.own_gross - share.credited_gross) / share.invoice_due_gross, 0), 1)
                          WHEN share.total_gross > 0
                              THEN LEAST(GREATEST(share.own_gross / share.total_gross, 0), 1)
                          ELSE 0
                      END, 10) AS paid_share
               FROM orderless_shares share
           )"#
    };
}

async fn get_order_economics(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersView) {
        return response;
    }
    if let Err(response) = require_full_order_read(&auth) {
        return response;
    }

    let order = match sqlx::query(
        r#"SELECT id, patient_id, UPPER(currency) AS currency
           FROM orders
           WHERE id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order economics context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    let patient_id = order
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    match can_access_order(&state, &auth, order_id, patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let currency = order
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let mut economics_transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "begin order economics snapshot");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    if let Err(error) = sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *economics_transaction)
        .await
    {
        tracing::error!(error = %error, order_id = %order_id, "configure order economics snapshot");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order economics",
        );
    }

    let invoice = match sqlx::query(concat!(
        "WITH ",
        order_invoice_shares_cte!(),
        r#", payments AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'payment'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_payment_transactions transaction
               WHERE transaction.invoice_id IN (SELECT invoice_id FROM order_invoice_shares)
               GROUP BY transaction.invoice_id
           ), refunds AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'refund'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_refund_transactions transaction
               WHERE transaction.invoice_id IN (SELECT invoice_id FROM order_invoice_shares)
               GROUP BY transaction.invoice_id
           ), eligible AS (
               SELECT share.own_net AS total_net,
                      share.own_vat AS total_vat,
                      share.own_gross AS total_gross,
                      share.credited_net,
                      share.credited_vat,
                      share.credited_gross,
                      -- The order's part of what was paid on the invoice.
                      ROUND((GREATEST(COALESCE(payments.amount_gross, 0) - COALESCE(refunds.amount_gross, 0), 0)
                             + COALESCE(invoice.prepayment_applied_amount, 0)) * share.paid_share, 2) AS settled_gross,
                      ROUND((COALESCE(payments.amount_gross, 0) - COALESCE(refunds.amount_gross, 0)
                             + COALESCE(invoice.prepayment_applied_amount, 0)) * share.paid_share, 2) AS paid_gross
               FROM order_invoice_shares share
               JOIN invoices invoice ON invoice.id = share.invoice_id
               LEFT JOIN payments ON payments.invoice_id = invoice.id
               LEFT JOIN refunds ON refunds.invoice_id = invoice.id
               WHERE invoice.invoice_type <> 'advance'
                 AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
           )
           SELECT COALESCE(SUM(GREATEST(total_net - credited_net, 0)), 0) AS revenue_net,
                  COALESCE(SUM(GREATEST(total_vat - credited_vat, 0)), 0) AS revenue_vat,
                  COALESCE(SUM(GREATEST(total_gross - credited_gross, 0)), 0) AS revenue_gross,
                  COALESCE(SUM(credited_net), 0) AS credited_net,
                  COALESCE(SUM(credited_vat), 0) AS credited_vat,
                  COALESCE(SUM(credited_gross), 0) AS credited_gross,
                  COALESCE(SUM(LEAST(
                      GREATEST(total_gross - credited_gross, 0),
                      settled_gross
                  )), 0) AS invoice_settled_gross,
                  COALESCE(SUM(GREATEST(
                      total_gross - credited_gross - paid_gross,
                      0
                  )), 0) AS invoice_outstanding_gross,
                  (SELECT COUNT(*)
                   FROM invoices mismatched
                   WHERE mismatched.order_id = $1
                     AND mismatched.status IN ('sent', 'partially_paid', 'paid', 'overdue')
                     AND UPPER(mismatched.currency) <> $2) AS currency_mismatch_count
           FROM eligible"#
    ))
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load recognized order revenue");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };

    // Issued advance invoices are billed to the patient too; the part already
    // credited into a settlement invoice (prepayment applied) is counted there.
    let advances = match sqlx::query(
        r#"WITH credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND UPPER(invoice.currency) = $2
               GROUP BY transaction.invoice_id
           ), payments AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'payment'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_payment_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND UPPER(invoice.currency) = $2
               GROUP BY transaction.invoice_id
           ), refunds AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'refund'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_refund_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.order_id = $1
                 AND UPPER(invoice.currency) = $2
               GROUP BY transaction.invoice_id
           )
           SELECT
               COALESCE(SUM(GREATEST(invoice.total_gross - COALESCE(credits.amount_gross, 0), 0))
                   FILTER (WHERE invoice.invoice_type = 'advance'), 0) AS advance_invoiced_gross,
               COALESCE(SUM(GREATEST(
                   invoice.total_gross - COALESCE(credits.amount_gross, 0)
                       - COALESCE(payments.amount_gross, 0) + COALESCE(refunds.amount_gross, 0),
                   0
               )) FILTER (WHERE invoice.invoice_type = 'advance'), 0) AS advance_outstanding_gross,
               COALESCE(SUM(COALESCE(invoice.prepayment_applied_amount, 0))
                   FILTER (WHERE invoice.invoice_type <> 'advance'), 0) AS prepayment_applied_gross
           FROM invoices invoice
           LEFT JOIN credits ON credits.invoice_id = invoice.id
           LEFT JOIN payments ON payments.invoice_id = invoice.id
           LEFT JOIN refunds ON refunds.invoice_id = invoice.id
           WHERE invoice.order_id = $1
             AND UPPER(invoice.currency) = $2
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order advance invoices");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };

    let cash = match sqlx::query(concat!(
        "WITH ",
        order_invoice_shares_cte!(),
        r#", payments AS (
               SELECT COALESCE(SUM(ROUND(CASE WHEN transaction.transaction_type = 'payment'
                                              THEN transaction.amount_gross ELSE -transaction.amount_gross END
                                         * share.paid_share, 2)), 0) AS amount
               FROM invoice_payment_transactions transaction
               JOIN order_invoice_shares share ON share.invoice_id = transaction.invoice_id
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.status <> 'cancelled'
                 AND COALESCE(transaction.payment_method, '') <> 'credit_transfer'
           ), refunds AS (
               SELECT COALESCE(SUM(ROUND(CASE WHEN transaction.transaction_type = 'refund'
                                              THEN transaction.amount_gross ELSE -transaction.amount_gross END
                                         * share.paid_share, 2)), 0) AS amount
               FROM invoice_refund_transactions transaction
               JOIN order_invoice_shares share ON share.invoice_id = transaction.invoice_id
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE invoice.status <> 'cancelled'
                 AND COALESCE(transaction.payment_method, '') <> 'credit_transfer'
           )
           SELECT payments.amount AS received_gross,
                  refunds.amount AS refunded_gross,
                  payments.amount - refunds.amount AS collected_gross
           FROM payments CROSS JOIN refunds"#
    ))
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order cash journal");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };

    // Money the patient already paid that no invoice has taken yet: paid
    // advances not applied to a settlement invoice, and cash beyond what an
    // invoice asks for (overpayments, credit notes after payment). What is
    // still to be received from the patient is net of both.
    let held = match sqlx::query(concat!(
        "WITH ",
        order_invoice_shares_cte!(),
        r#"
           SELECT
               COALESCE(SUM(ROUND(GREATEST(
                   LEAST(invoice.paid_amount, invoice.total_gross - invoice.credited_amount)
                   - COALESCE((
                       SELECT SUM(allocation.amount_gross)
                       FROM invoice_prepayment_allocations allocation
                       WHERE allocation.advance_invoice_id = invoice.id
                   ), 0),
                   0
               ) * share.paid_share, 2)) FILTER (WHERE invoice.invoice_type = 'advance'), 0) AS advance_available_gross,
               COALESCE(SUM(ROUND(invoice.prepayment_applied_amount * share.paid_share, 2))
                   FILTER (WHERE invoice.invoice_type <> 'advance'), 0) AS advance_applied_gross,
               COALESCE(SUM(ROUND(GREATEST(
                   invoice.paid_amount + invoice.prepayment_applied_amount
                   - (invoice.total_gross - invoice.credited_amount),
                   0
               ) * share.paid_share, 2)), 0) AS patient_credit_gross
           FROM invoices invoice
           JOIN order_invoice_shares share ON share.invoice_id = invoice.id
           WHERE invoice.status NOT IN ('draft', 'cancelled')"#
    ))
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order patient credit");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    let advance_available_gross = held
        .try_get::<rust_decimal::Decimal, _>("advance_available_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let patient_credit_gross = held
        .try_get::<rust_decimal::Decimal, _>("patient_credit_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    // Unpaid advances are open too, as the portal shows them (QA 2026-11-01,
    // T3-9: an order with only an issued advance read 0,00).
    let patient_open_gross = order_patient_open_gross(
        invoice
            .try_get::<rust_decimal::Decimal, _>("invoice_outstanding_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO),
        advances
            .try_get::<rust_decimal::Decimal, _>("advance_outstanding_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO),
        advance_available_gross,
        patient_credit_gross,
    );

    let external = match sqlx::query(
        r#"SELECT
               COALESCE(SUM(amount_net) FILTER (
                   WHERE status <> 'cancelled'
                     AND paid_by <> 'patient'
                     AND (service_delivered OR status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(currency) = $2
                     AND amount_net >= 0 AND amount_vat >= 0 AND amount_gross >= 0
                     AND amount_net + amount_vat = amount_gross
               ), 0) AS incurred_net,
               COALESCE(SUM(amount_vat) FILTER (
                   WHERE status <> 'cancelled'
                     AND paid_by <> 'patient'
                     AND (service_delivered OR status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(currency) = $2
                     AND amount_net >= 0 AND amount_vat >= 0 AND amount_gross >= 0
                     AND amount_net + amount_vat = amount_gross
               ), 0) AS incurred_vat,
               COALESCE(SUM(amount_gross) FILTER (
                   WHERE status <> 'cancelled'
                     AND paid_by <> 'patient'
                     AND (service_delivered OR status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(currency) = $2
                     AND amount_net >= 0 AND amount_vat >= 0 AND amount_gross >= 0
                     AND amount_net + amount_vat = amount_gross
               ), 0) AS incurred_gross,
               COALESCE(SUM(amount_gross) FILTER (
                   WHERE status <> 'cancelled' AND paid_by = 'patient'
                     AND UPPER(currency) = $2
                     AND amount_net >= 0 AND amount_vat >= 0 AND amount_gross >= 0
                     AND amount_net + amount_vat = amount_gross
               ), 0) AS patient_paid_direct_gross,
               COALESCE(SUM(settlement.company_paid_gross) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND external.paid_by <> 'patient'
                     AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
               ), 0) AS company_paid_gross,
               -- Still to pay: approved invoices only; one in review is a
               -- cost of a delivered service but no debt yet (owner
               -- 2026-12-09, QA T5-39).
               COALESCE(SUM(settlement.remaining_provider_liability_gross) FILTER (
                   WHERE external.status IN ('approved', 'overdue', 'paid')
                     AND external.paid_by <> 'patient'
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
               ), 0) AS remaining_liability_gross,
               COALESCE(SUM(receivable.remaining_receivable_gross) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
               ), 0) AS unbilled_patient_receivable_gross,
               COUNT(*) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND UPPER(external.currency) <> $2
               ) AS currency_mismatch_count,
               COUNT(*) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND (external.amount_net < 0 OR external.amount_vat < 0
                          OR external.amount_gross < 0
                          OR external.amount_net + external.amount_vat <> external.amount_gross)
               ) AS amount_mismatch_count,
               COUNT(*) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND external.paid_by <> 'patient'
                     AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
                     AND external.order_leistung_id IS NULL
                     -- A posted Concierge receipt has no order line by design
                     -- (owner 2026-11-12 #1): nothing to fix (QA 2026-11-13, F-B4).
                     AND external.source_concierge_expense_id IS NULL
               ) AS unassigned_cost_count,
               COALESCE(SUM(external.amount_gross) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND external.paid_by <> 'patient'
                     AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                     AND external.order_leistung_id IS NULL
                     AND external.source_concierge_expense_id IS NULL
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
               ), 0) AS unassigned_cost_gross,
               COALESCE(SUM(external.amount_net) FILTER (
                   WHERE external.status <> 'cancelled'
                     AND external.paid_by <> 'patient'
                     AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                     AND UPPER(external.currency) = $2
                     AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                     AND external.amount_net + external.amount_vat = external.amount_gross
                     AND external.order_leistung_id IS NULL
                     AND NOT receivable.concierge_sale_billed
                     AND (
                         receivable.released_allocated_receivable_gross > 0
                         OR (external.source_concierge_expense_id IS NOT NULL
                             AND receivable.patient_receivable_gross > 0)
                     )
               ), 0) AS unlinked_passthrough_cost_net
           FROM external_invoices external
           JOIN external_invoice_provider_settlement_balances settlement
             ON settlement.external_invoice_id = external.id
           JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = external.id
           WHERE external.order_id = $1"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order provider costs");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };

    // Revenue per order service: what its invoice lines billed, less the
    // credit notes of those lines. A credit note with credited lines reduces
    // only them (crediting the interpreter hours leaves the transfer as
    // billed); a legacy credit note without lines stays spread pro rata over
    // its invoice. Advance invoices are payments on account, not service
    // revenue, and an advance applied to a settlement invoice does not reduce
    // its lines.
    let service_rows = match sqlx::query(
        r#"WITH legacy_credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (
                   invoice.order_id = $1
                   OR (
                       invoice.order_id IS NULL
                       AND EXISTS (
                           SELECT 1 FROM invoice_service_billings billing
                           WHERE billing.invoice_id = invoice.id
                             AND billing.order_id = $1
                       )
                   )
               )
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NULL
               GROUP BY transaction.invoice_id
           ), line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(
                          invoice.line_items
                              -> ((credited.value ->> 'invoice_line_index')::INTEGER)
                              ->> 'quote_line_index',
                          ''
                      )::INTEGER AS quote_line_index,
                      (credited.value ->> 'invoice_line_index')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_vat', '')::NUMERIC, 0)), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(transaction.line_items) AS credited(value)
               WHERE (
                   invoice.order_id = $1
                   OR (
                       invoice.order_id IS NULL
                       AND EXISTS (
                           SELECT 1 FROM invoice_service_billings billing
                           WHERE billing.invoice_id = invoice.id
                             AND billing.order_id = $1
                       )
                   )
               )
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NOT NULL
                 AND jsonb_typeof(invoice.line_items) = 'array'
               GROUP BY 1, 2, 3
           ), service_revenue AS (
               -- Estimate allocations, lines outside the estimate (QA3 D
               -- S2-1) and a final's credit of a never delivered quantity
               -- (negative, QA3 C S1-1), including orderless patient invoices
               -- attributed back to their order via `invoice_service_billings`.
               SELECT allocation.order_leistung_id,
                      COALESCE(SUM(CASE WHEN allocation.amount_net < 0 THEN allocation.amount_net
                          ELSE GREATEST(
                          CASE WHEN invoice.total_net > 0 THEN allocation.amount_net
                               * GREATEST(invoice.total_net - COALESCE(legacy.amount_net, 0), 0)
                               / invoice.total_net ELSE allocation.amount_net END
                          - COALESCE(line_credit.amount_net, 0),
                          0
                      ) END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN allocation.amount_gross < 0 THEN allocation.amount_vat
                          ELSE GREATEST(
                          CASE WHEN invoice.total_vat > 0 THEN allocation.amount_vat
                               * GREATEST(invoice.total_vat - COALESCE(legacy.amount_vat, 0), 0)
                               / invoice.total_vat ELSE 0 END
                          - COALESCE(line_credit.amount_vat, 0),
                          0
                      ) END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN allocation.amount_gross < 0 THEN allocation.amount_gross
                          ELSE GREATEST(
                          CASE WHEN invoice.total_gross > 0 THEN allocation.amount_gross
                               * GREATEST(invoice.total_gross - COALESCE(legacy.amount_gross, 0), 0)
                               / invoice.total_gross ELSE allocation.amount_gross END
                          - COALESCE(line_credit.amount_gross, 0),
                          0
                      ) END), 0) AS amount_gross
               FROM invoice_service_billings allocation
               JOIN invoices invoice ON invoice.id = allocation.invoice_id
               LEFT JOIN legacy_credits legacy ON legacy.invoice_id = invoice.id
               LEFT JOIN line_credits line_credit
                      ON line_credit.invoice_id = invoice.id
                     AND (
                         CASE
                             WHEN allocation.invoice_line_index IS NOT NULL
                                 THEN line_credit.invoice_line_index = allocation.invoice_line_index
                             ELSE line_credit.quote_line_index = allocation.quote_line_index
                         END
                     )
               WHERE UPPER(invoice.currency) = $2
                 AND allocation.order_id = $1
                 AND invoice.invoice_type <> 'advance'
                 AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
                 AND allocation.order_leistung_id IS NOT NULL
               GROUP BY allocation.order_leistung_id
           ), service_cost AS (
               SELECT external.order_leistung_id,
                      COALESCE(SUM(external.amount_net), 0) AS amount_net,
                      COALESCE(SUM(external.amount_vat), 0) AS amount_vat,
                      COALESCE(SUM(external.amount_gross), 0) AS amount_gross,
                      COALESCE(SUM(settlement.company_paid_gross), 0) AS paid_gross,
                      -- Approved invoices only (QA T5-39), as in the order total.
                      COALESCE(SUM(settlement.remaining_provider_liability_gross) FILTER (
                          WHERE external.status IN ('approved', 'overdue', 'paid')
                      ), 0) AS unpaid_gross
               FROM external_invoices external
               JOIN external_invoice_provider_settlement_balances settlement
                 ON settlement.external_invoice_id = external.id
               WHERE external.order_id = $1
                 AND external.order_leistung_id IS NOT NULL
                 AND external.status <> 'cancelled'
                 AND external.paid_by <> 'patient'
                 AND (external.service_delivered OR external.status IN ('approved', 'overdue', 'paid'))
                 AND UPPER(external.currency) = $2
                 AND external.amount_net >= 0 AND external.amount_vat >= 0 AND external.amount_gross >= 0
                 AND external.amount_net + external.amount_vat = external.amount_gross
               GROUP BY external.order_leistung_id
           )
           SELECT service.id,
                  COALESCE(service.agency_service_name_snapshot, service.description) AS name,
                  service.description,
                  -- The catalogue's key and Russian name: the UI shows the
                  -- service in its language like the service list (QA D3-03).
                  COALESCE(service.agency_service_key_snapshot, catalog.service_key) AS agency_service_key,
                  catalog.service_name AS catalog_service_name,
                  catalog.name_ru AS catalog_name_ru,
                  service.status,
                  service.is_cost_passthrough,
                  service.patient_billable,
                  service.basket_added_at IS NOT NULL AS basket_item,
                  UPPER(service.currency) AS currency,
                  CASE WHEN service.quantity > 0
                             AND service.quantity <= 1000000
                             AND service.unit_price_snapshot >= 0
                             AND service.unit_price_snapshot <= 9999999999.99
                             AND service.vat_rate_snapshot BETWEEN 0 AND 100
                             AND service.quantity * service.unit_price_snapshot <= 9999999999.99
                       THEN service.quantity ELSE 0 END AS quantity,
                  CASE WHEN service.quantity > 0
                             AND service.quantity <= 1000000
                             AND service.unit_price_snapshot >= 0
                             AND service.unit_price_snapshot <= 9999999999.99
                             AND service.vat_rate_snapshot BETWEEN 0 AND 100
                             AND service.quantity * service.unit_price_snapshot <= 9999999999.99
                       THEN service.unit_price_snapshot ELSE 0 END AS unit_price_snapshot,
                  CASE WHEN service.vat_rate_snapshot BETWEEN 0 AND 100
                       THEN service.vat_rate_snapshot ELSE 0 END AS vat_rate_snapshot,
                  service.discount_percent,
                  COALESCE(
                      service.quantity > 0
                      AND service.quantity <= 1000000
                      AND service.unit_price_snapshot >= 0
                      AND service.unit_price_snapshot <= 9999999999.99
                      AND service.vat_rate_snapshot BETWEEN 0 AND 100
                      AND service.quantity * service.unit_price_snapshot <= 9999999999.99,
                      false
                  ) AS calculation_valid,
                  service.planned_partner_cost_net,
                  service.planned_partner_cost_vat,
                  service.planned_partner_cost_gross,
                  COALESCE(revenue.amount_net, 0) AS actual_revenue_net,
                  COALESCE(revenue.amount_vat, 0) AS actual_revenue_vat,
                  COALESCE(revenue.amount_gross, 0) AS actual_revenue_gross,
                  COALESCE(cost.amount_net, 0) AS actual_cost_net,
                  COALESCE(cost.amount_vat, 0) AS actual_cost_vat,
                  COALESCE(cost.amount_gross, 0) AS actual_cost_gross,
                  COALESCE(cost.paid_gross, 0) AS partner_paid_gross,
                  COALESCE(cost.unpaid_gross, 0) AS partner_unpaid_gross
           FROM order_leistungen service
           LEFT JOIN service_revenue revenue ON revenue.order_leistung_id = service.id
           LEFT JOIN service_cost cost ON cost.order_leistung_id = service.id
           LEFT JOIN agency_service_catalog catalog ON catalog.id = service.agency_service_id
           WHERE service.order_id = $1
           ORDER BY service.created_at, service.id"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_all(&mut *economics_transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order service economics");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load order economics");
        }
    };
    // Concierge services of the order (owner 2026-11-12, decision 7). The
    // concierge is salaried: a service adds no cost of its own (partner
    // invoices and posted receipts above are the only costs). Its sale price
    // (quantity × unit price) is listed for information only: no order line
    // or invoice line names the concierge service, so it never enters the
    // totals above. A billed one is already in the invoice revenue, an
    // unbilled one may be an order line as well; adding it would count it
    // twice. Cancelled, waived and reversed services and services without a
    // sale price add nothing.
    let concierge_rows = match sqlx::query(
        r#"SELECT service.id,
                  service.title,
                  service.service_kind,
                  service.status,
                  service.billing_status,
                  UPPER(service.currency) AS currency,
                  service.quantity,
                  service.unit_price,
                  service.starts_at
           FROM concierge_services service
           LEFT JOIN appointments appointment ON appointment.id = service.appointment_id
           WHERE COALESCE(service.order_id, appointment.order_id) = $1
             AND service.status <> 'cancelled'
             AND service.billing_status NOT IN ('waived', 'reversed')
             AND service.unit_price IS NOT NULL
             AND service.unit_price > 0
             AND service.quantity > 0
             -- A service whose receipt a live invoice re-bills is billed at
             -- cost, not at its sale price (QA D-02); it is not «готово к
             -- выставлению счёта» any more (QA T7-11), as in the budget.
             AND NOT EXISTS (
                 SELECT 1
                 FROM concierge_receipt_services receipt_service
                 JOIN external_invoices external
                   ON external.id = receipt_service.external_invoice_id
                  AND external.status <> 'cancelled'
                 JOIN external_invoice_patient_invoice_allocations allocation
                   ON allocation.external_invoice_id = receipt_service.external_invoice_id
                  AND allocation.reversed_at IS NULL
                 JOIN invoices rebilling ON rebilling.id = allocation.patient_invoice_id
                 WHERE receipt_service.concierge_service_id = service.id
                   AND rebilling.status <> 'cancelled'
                   AND NOT (rebilling.total_gross > 0
                            AND COALESCE(rebilling.credited_amount, 0) >= rebilling.total_gross)
             )
           ORDER BY service.starts_at NULLS LAST, service.created_at, service.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *economics_transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order concierge sales");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    // Concierge services billed by an issued invoice line of this order
    // (F-C8, `invoice_concierge_service_lines`): their revenue is exact, net
    // of the credit notes on that line, the same way as an order service
    // above. It is already in the invoice revenue; here it is assigned.
    let concierge_invoiced_rows = match sqlx::query(
        r#"WITH legacy_credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NULL
               GROUP BY transaction.invoice_id
           ), line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(credited.value ->> 'invoice_line_index', '')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_vat', '')::NUMERIC, 0)), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(transaction.line_items) AS credited(value)
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NOT NULL
                 AND jsonb_typeof(transaction.line_items) = 'array'
               GROUP BY 1, 2
           )
           SELECT link.concierge_service_id,
                  COALESCE(SUM(GREATEST(
                      CASE WHEN invoice.total_net > 0 THEN link.amount_net
                           * GREATEST(invoice.total_net - COALESCE(legacy.amount_net, 0), 0)
                           / invoice.total_net ELSE 0 END
                      - COALESCE(line_credit.amount_net, 0),
                      0
                  )), 0) AS amount_net,
                  COALESCE(SUM(GREATEST(
                      CASE WHEN invoice.total_vat > 0 THEN link.amount_vat
                           * GREATEST(invoice.total_vat - COALESCE(legacy.amount_vat, 0), 0)
                           / invoice.total_vat ELSE 0 END
                      - COALESCE(line_credit.amount_vat, 0),
                      0
                  )), 0) AS amount_vat,
                  COALESCE(SUM(GREATEST(
                      CASE WHEN invoice.total_gross > 0 THEN link.amount_gross
                           * GREATEST(invoice.total_gross - COALESCE(legacy.amount_gross, 0), 0)
                           / invoice.total_gross ELSE 0 END
                      - COALESCE(line_credit.amount_gross, 0),
                      0
                  )), 0) AS amount_gross
           FROM invoice_concierge_service_lines link
           JOIN invoices invoice ON invoice.id = link.invoice_id
           LEFT JOIN legacy_credits legacy ON legacy.invoice_id = invoice.id
           LEFT JOIN line_credits line_credit
                  ON line_credit.invoice_id = invoice.id
                 AND line_credit.invoice_line_index = link.invoice_line_index
           WHERE (
                 invoice.order_id = $1
                 OR (
                     invoice.order_id IS NULL
                     AND invoice.patient_id = $3
                     AND invoice.line_items -> link.invoice_line_index ->> 'source_order_id' = $1::TEXT
                 )
             )
             AND UPPER(invoice.currency) = $2
             AND invoice.invoice_type <> 'advance'
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
           GROUP BY link.concierge_service_id"#,
    )
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_all(&mut *economics_transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order concierge invoice lines");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    let concierge_invoiced = concierge_invoiced_revenue(&concierge_invoiced_rows);
    // Receipts and supplier invoices re-billed at cost by an issued invoice
    // of this order (patient billing tab, the canonical path for Concierge
    // receipts — owner 2026-11-12 #1) have no order line either: their
    // revenue is assigned to its receipt, net of credit notes the same way
    // (QA 2026-11-13, F-B4).
    let rebilled_receipts_net = match sqlx::query_scalar::<_, rust_decimal::Decimal>(
        r#"WITH legacy_credits AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NULL
               GROUP BY transaction.invoice_id
           ), line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(credited.value ->> 'invoice_line_index', '')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(transaction.line_items) AS credited(value)
               WHERE (invoice.order_id = $1 OR (invoice.order_id IS NULL AND invoice.patient_id = $3))
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NOT NULL
                 AND jsonb_typeof(transaction.line_items) = 'array'
               GROUP BY 1, 2
           )
           SELECT COALESCE(SUM(GREATEST(
                      CASE WHEN invoice.total_net > 0
                           THEN COALESCE(NULLIF(line.value ->> 'line_net', '')::NUMERIC, 0)
                                * GREATEST(invoice.total_net - COALESCE(legacy.amount_net, 0), 0)
                                / invoice.total_net
                           ELSE 0 END
                      - COALESCE(line_credit.amount_net, 0),
                      0
                  )), 0)
           FROM invoices invoice
           CROSS JOIN LATERAL jsonb_array_elements(
               CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                    THEN invoice.line_items ELSE '[]'::jsonb END
           ) WITH ORDINALITY AS line(value, position)
           LEFT JOIN legacy_credits legacy ON legacy.invoice_id = invoice.id
           LEFT JOIN line_credits line_credit
                  ON line_credit.invoice_id = invoice.id
                 AND line_credit.invoice_line_index = line.position - 1
           WHERE (
                 invoice.order_id = $1
                 OR (
                     invoice.order_id IS NULL
                     AND invoice.patient_id = $3
                     AND line.value ->> 'source_order_id' = $1::TEXT
                 )
             )
             AND UPPER(invoice.currency) = $2
             AND invoice.invoice_type <> 'advance'
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
             AND line.value ->> 'source' = 'external_invoice'
             AND COALESCE(line.value ->> 'source_order_leistung_id', '') = ''"#,
    )
    .bind(order_id)
    .bind(&currency)
    .bind(patient_id)
    .fetch_one(&mut *economics_transaction)
    .await
    {
        Ok(value) => value.round_commercial(2),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order re-billed receipts");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    // Issued invoices to clinics and other counterparties that name this
    // order (`related_order_id`), net of their credit notes.
    let counterparty_rows = match sqlx::query(
        r#"SELECT invoice.id,
                  invoice.invoice_number,
                  invoice.status::text AS status,
                  UPPER(invoice.currency) AS currency,
                  COALESCE(invoice.recipient_snapshot ->> 'name', invoice.payer_contact_name) AS recipient_name,
                  GREATEST(invoice.total_net - credit.amount_net, 0) AS revenue_net,
                  GREATEST(invoice.total_vat - credit.amount_vat, 0) AS revenue_vat,
                  GREATEST(invoice.total_gross - credit.amount_gross, 0) AS revenue_gross,
                  GREATEST(invoice.total_gross - invoice.credited_amount - invoice.paid_amount, 0) AS outstanding_gross,
                  -- Lines and active credit notes: the pass-through part
                  -- stays out of the margin (owner 2026-12-09, QA T5-41).
                  invoice.line_items,
                  invoice.total_net,
                  COALESCE((
                      SELECT jsonb_agg(jsonb_build_object(
                                 'amount_net', credit_note.amount_net,
                                 'line_items', credit_note.line_items
                             ) ORDER BY credit_note.created_at, credit_note.id)
                      FROM invoice_credit_note_transactions credit_note
                      WHERE credit_note.invoice_id = invoice.id
                        AND credit_note.transaction_type = 'credit_note'
                        AND NOT EXISTS (
                            SELECT 1 FROM invoice_credit_note_transactions reversal
                            WHERE reversal.reverses_transaction_id = credit_note.id
                              AND reversal.transaction_type = 'reversal'
                        )
                  ), '[]'::jsonb) AS active_credits
           FROM invoices invoice
           CROSS JOIN LATERAL (
               SELECT COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_net ELSE -transaction.amount_net END), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_vat ELSE -transaction.amount_vat END), 0) AS amount_vat,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               WHERE transaction.invoice_id = invoice.id
           ) credit
           WHERE invoice.related_order_id = $1
             AND invoice.invoice_scope = 'counterparty'
             AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
           ORDER BY invoice.issued_at, invoice.created_at, invoice.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut *economics_transaction)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order counterparty invoices");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load order economics",
            );
        }
    };
    if let Err(error) = economics_transaction.commit().await {
        tracing::error!(error = %error, order_id = %order_id, "commit order economics snapshot");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order economics",
        );
    }

    let margin_visible = matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant);
    let currency_mismatch_count = external
        .try_get::<i64, _>("currency_mismatch_count")
        .unwrap_or_default();
    let invoice_currency_mismatch_count = invoice
        .try_get::<i64, _>("currency_mismatch_count")
        .unwrap_or_default();
    let amount_mismatch_count = external
        .try_get::<i64, _>("amount_mismatch_count")
        .unwrap_or_default();
    let service_currency_mismatch_count = service_rows
        .iter()
        .filter(|row| {
            row.try_get::<String, _>("currency")
                .is_ok_and(|service_currency| service_currency != currency)
        })
        .count();
    let service_amount_mismatch_count = service_rows
        .iter()
        .filter(|row| !row.try_get::<bool, _>("calculation_valid").unwrap_or(false))
        .count();
    let economics_valid = currency_mismatch_count == 0
        && invoice_currency_mismatch_count == 0
        && amount_mismatch_count == 0
        && service_currency_mismatch_count == 0
        && service_amount_mismatch_count == 0;

    let revenue_net = invoice
        .try_get::<rust_decimal::Decimal, _>("revenue_net")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let incurred_net = external
        .try_get::<rust_decimal::Decimal, _>("incurred_net")
        .unwrap_or(rust_decimal::Decimal::ZERO);

    let mut planned_revenue_net = rust_decimal::Decimal::ZERO;
    let mut planned_revenue_vat = rust_decimal::Decimal::ZERO;
    let mut planned_cost_net = rust_decimal::Decimal::ZERO;
    let mut planned_cost_vat = rust_decimal::Decimal::ZERO;
    let mut planned_cost_gross = rust_decimal::Decimal::ZERO;
    let mut assigned_revenue_net = rust_decimal::Decimal::ZERO;
    // Pass-through services (Auslagen, hotel at cost) are re-billed at cost:
    // their revenue and cost stay in the order figures but not in the
    // agency margin.
    let mut planned_passthrough = PassthroughAmounts::default();
    let mut actual_passthrough = PassthroughAmounts::default();
    let has_planned_billable = service_rows.iter().any(|row| {
        let cancelled = row
            .try_get::<String, _>("status")
            .is_ok_and(|status| status == "cancelled");
        let billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
        let basket_item = row.try_get::<bool, _>("basket_item").unwrap_or(false);
        !cancelled && billable && !basket_item
    });
    let services = service_rows
        .into_iter()
        .map(|row| {
            let service_currency = row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| currency.clone());
            let currency_matches_order = service_currency == currency;
            let calculation_valid = row
                .try_get::<bool, _>("calculation_valid")
                .unwrap_or(false);
            // A cancelled service stays on the order for the record but is no
            // longer part of the plan (quotes, invoices and completion skip it).
            let cancelled = row
                .try_get::<String, _>("status")
                .is_ok_and(|status| status == "cancelled");
            let is_cost_passthrough = row
                .try_get::<bool, _>("is_cost_passthrough")
                .unwrap_or(false);
            let patient_billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
            let basket_item = row.try_get::<bool, _>("basket_item").unwrap_or(false);
            let counts_as_planned = economics_line_counts_as_planned(
                currency_matches_order,
                calculation_valid,
                cancelled,
                patient_billable,
                basket_item,
                has_planned_billable,
            );
            let quantity = row
                .try_get::<rust_decimal::Decimal, _>("quantity")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let unit_price = row
                .try_get::<rust_decimal::Decimal, _>("unit_price_snapshot")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            // A pass-through line is re-billed at 0 % whatever VAT its
            // purchase carried (quotes and invoices force 0 %); the plan
            // counts only VAT that is actually billed.
            let vat_rate = if is_cost_passthrough {
                rust_decimal::Decimal::ZERO
            } else {
                row.try_get::<rust_decimal::Decimal, _>("vat_rate_snapshot")
                    .unwrap_or(rust_decimal::Decimal::ZERO)
            };
            let money::LineAmounts {
                net: service_planned_net,
                vat: service_planned_vat,
                gross: service_planned_gross,
            } = money::line_amounts(
                quantity,
                unit_price,
                vat_rate,
                row.try_get::<rust_decimal::Decimal, _>("discount_percent")
                    .unwrap_or(rust_decimal::Decimal::ZERO),
            );
            let service_planned_cost_net = row
                .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_net")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let service_planned_cost_vat = row
                .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_vat")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let service_planned_cost_gross = row
                .try_get::<rust_decimal::Decimal, _>("planned_partner_cost_gross")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            if counts_as_planned {
                planned_revenue_net += service_planned_net;
                planned_revenue_vat += service_planned_vat;
                planned_cost_net += service_planned_cost_net;
                planned_cost_vat += service_planned_cost_vat;
                planned_cost_gross += service_planned_cost_gross;
                if is_cost_passthrough {
                    planned_passthrough.revenue_net += service_planned_net;
                    planned_passthrough.cost_net += service_planned_cost_net;
                }
            }

            let actual_revenue_net = row
                .try_get::<rust_decimal::Decimal, _>("actual_revenue_net")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let actual_cost_net = row
                .try_get::<rust_decimal::Decimal, _>("actual_cost_net")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            assigned_revenue_net += actual_revenue_net;
            if is_cost_passthrough {
                actual_passthrough.revenue_net += actual_revenue_net;
                actual_passthrough.cost_net += actual_cost_net;
            }
            serde_json::json!({
                "order_leistung_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "description": row.try_get::<String, _>("description").unwrap_or_default(),
                "agency_service_key": row.try_get::<Option<String>, _>("agency_service_key").unwrap_or_default(),
                "catalog_service_name": row.try_get::<Option<String>, _>("catalog_service_name").unwrap_or_default(),
                "catalog_name_ru": row.try_get::<Option<String>, _>("catalog_name_ru").unwrap_or_default(),
                "currency": service_currency,
                "currency_matches_order": currency_matches_order,
                "calculation_valid": calculation_valid,
                "cancelled": cancelled,
                // Re-billed at cost: no agency margin of its own.
                "is_cost_passthrough": is_cost_passthrough,
                "planned_revenue_net": counts_as_planned.then(|| economics_money(service_planned_net)),
                "planned_revenue_vat": counts_as_planned.then(|| economics_money(service_planned_vat)),
                "planned_revenue_gross": counts_as_planned.then(|| economics_money(service_planned_gross)),
                "planned_partner_cost_net": (margin_visible && counts_as_planned).then(|| economics_money(service_planned_cost_net)),
                "planned_partner_cost_vat": (margin_visible && counts_as_planned).then(|| economics_money(service_planned_cost_vat)),
                "planned_partner_cost_gross": (margin_visible && counts_as_planned).then(|| economics_money(service_planned_cost_gross)),
                "actual_revenue_net": economics_money(actual_revenue_net),
                "actual_revenue_vat": economics_money(row.try_get::<rust_decimal::Decimal, _>("actual_revenue_vat").unwrap_or(rust_decimal::Decimal::ZERO)),
                "actual_revenue_gross": economics_money(row.try_get::<rust_decimal::Decimal, _>("actual_revenue_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
                "actual_partner_cost_net": (margin_visible && economics_valid).then(|| economics_money(actual_cost_net)),
                "actual_partner_cost_vat": (margin_visible && economics_valid).then(|| economics_money(row.try_get::<rust_decimal::Decimal, _>("actual_cost_vat").unwrap_or(rust_decimal::Decimal::ZERO))),
                "actual_partner_cost_gross": (margin_visible && economics_valid).then(|| economics_money(row.try_get::<rust_decimal::Decimal, _>("actual_cost_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
                "partner_paid_gross": margin_visible.then(|| economics_money(row.try_get::<rust_decimal::Decimal, _>("partner_paid_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
                "partner_unpaid_gross": margin_visible.then(|| economics_money(row.try_get::<rust_decimal::Decimal, _>("partner_unpaid_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
                "margin_net": (margin_visible && economics_valid && !is_cost_passthrough).then(|| economics_money(actual_revenue_net - actual_cost_net)),
            })
        })
        .collect::<Vec<_>>();

    // Invoice lines that bill a concierge service are assigned revenue too.
    assigned_revenue_net += concierge_invoiced
        .values()
        .map(|amounts| amounts.net)
        .sum::<rust_decimal::Decimal>();
    assigned_revenue_net += rebilled_receipts_net;
    actual_passthrough.revenue_net += rebilled_receipts_net;
    actual_passthrough.cost_net += external
        .try_get::<rust_decimal::Decimal, _>("unlinked_passthrough_cost_net")
        .unwrap_or(rust_decimal::Decimal::ZERO);

    let planned_revenue_gross = planned_revenue_net + planned_revenue_vat;
    let planned_margin_net = planned_passthrough.margin_of(planned_revenue_net, planned_cost_net);
    let agency_revenue_net = revenue_net - actual_passthrough.revenue_net;
    // Income from counterparties is not the patient's revenue (it stays out
    // of `revenue_net` and the patient figures) but it is earned on the
    // order, so the margin counts it, without its pass-through lines
    // (Durchlaufende Posten, owner 2026-12-09, QA T5-41).
    let counterparty_income = order_counterparty_income(&counterparty_rows, &currency);
    let counterparty_agency_net = counterparty_income.agency_revenue_net();
    let margin_net =
        actual_passthrough.margin_of(revenue_net, incurred_net) + counterparty_agency_net;
    let margin_base_net = agency_revenue_net + counterparty_agency_net;
    let margin_percent = if margin_base_net > rust_decimal::Decimal::ZERO {
        (margin_net / margin_base_net * rust_decimal::Decimal::new(100, 0)).round_commercial(2)
    } else {
        rust_decimal::Decimal::ZERO
    };
    let advance_invoiced_gross = advances
        .try_get::<rust_decimal::Decimal, _>("advance_invoiced_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let prepayment_applied_gross = advances
        .try_get::<rust_decimal::Decimal, _>("prepayment_applied_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    // Everything invoiced to the patient: settlement invoices plus issued
    // advances, without counting an advance again once it is credited into a
    // settlement invoice.
    let billed_to_patient_gross = (invoice
        .try_get::<rust_decimal::Decimal, _>("revenue_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO)
        + advance_invoiced_gross
        - prepayment_applied_gross.min(advance_invoiced_gross))
    .max(rust_decimal::Decimal::ZERO);
    // Still to be received from the patient: open settlement invoices plus the
    // unpaid part of issued advances.
    let patient_outstanding_gross = invoice
        .try_get::<rust_decimal::Decimal, _>("invoice_outstanding_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO)
        + advances
            .try_get::<rust_decimal::Decimal, _>("advance_outstanding_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO);
    // An issued final invoice settles the order with what was delivered
    // (owner 2026-11-17): estimate lines left out are not "still to bill".
    let final_invoice_issued = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM invoices
               WHERE order_id = $1 AND invoice_type = 'final'
                 AND status NOT IN ('draft', 'cancelled')
                 AND (total_gross <= 0 OR credited_amount < total_gross)
           )"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    let mut warnings = Vec::new();
    if currency_mismatch_count > 0 {
        warnings.push("external_invoice_currency_mismatch");
    }
    if invoice_currency_mismatch_count > 0 {
        warnings.push("invoice_currency_mismatch");
    }
    if amount_mismatch_count > 0 {
        warnings.push("external_invoice_amount_mismatch");
    }
    if service_currency_mismatch_count > 0 {
        warnings.push("order_service_currency_mismatch");
    }
    if service_amount_mismatch_count > 0 {
        warnings.push("order_service_amount_mismatch");
    }
    if external
        .try_get::<i64, _>("unassigned_cost_count")
        .unwrap_or_default()
        > 0
    {
        warnings.push("unassigned_external_costs");
    }
    if external
        .try_get::<rust_decimal::Decimal, _>("unbilled_patient_receivable_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO)
        > rust_decimal::Decimal::ZERO
    {
        warnings.push("unbilled_patient_receivable");
    }
    if revenue_net > assigned_revenue_net + rust_decimal::Decimal::new(1, 2)
        || assigned_revenue_net > revenue_net + rust_decimal::Decimal::new(1, 2)
    {
        warnings.push("unassigned_invoice_revenue");
    }
    // Only for those who see the block: the warning tells that such an
    // invoice exists.
    if margin_visible && counterparty_income.currency_mismatch_count > 0 {
        warnings.push("counterparty_invoice_currency_mismatch");
    }
    let concierge_sales = order_concierge_sales(&concierge_rows, &currency, &concierge_invoiced);

    Json(serde_json::json!({
        "order_id": order_id,
        "currency": currency,
        "economics_valid": economics_valid,
        "margin_visible": margin_visible,
        "planned": {
            "revenue_net": economics_money(planned_revenue_net),
            "revenue_vat": economics_money(planned_revenue_vat),
            "revenue_gross": economics_money(planned_revenue_gross),
            "partner_cost_net": (margin_visible && economics_valid).then(|| economics_money(planned_cost_net)),
            "partner_cost_vat": (margin_visible && economics_valid).then(|| economics_money(planned_cost_vat)),
            "partner_cost_gross": (margin_visible && economics_valid).then(|| economics_money(planned_cost_gross)),
            "margin_net": (margin_visible && economics_valid).then(|| economics_money(planned_margin_net)),
            "passthrough_revenue_net": economics_money(planned_passthrough.revenue_net),
            "passthrough_cost_net": (margin_visible && economics_valid).then(|| economics_money(planned_passthrough.cost_net)),
        },
        "actual": {
            "recognized_revenue_net": economics_money(revenue_net),
            "agency_revenue_net": economics_money(agency_revenue_net),
            "passthrough_revenue_net": economics_money(actual_passthrough.revenue_net),
            "passthrough_cost_net": (margin_visible && economics_valid).then(|| economics_money(actual_passthrough.cost_net)),
            "recognized_revenue_vat": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("revenue_vat").unwrap_or(rust_decimal::Decimal::ZERO)),
            "recognized_revenue_gross": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("revenue_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "credited_net": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("credited_net").unwrap_or(rust_decimal::Decimal::ZERO)),
            "credited_vat": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("credited_vat").unwrap_or(rust_decimal::Decimal::ZERO)),
            "credited_gross": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("credited_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "advance_invoiced_gross": economics_money(advance_invoiced_gross),
            "prepayment_applied_gross": economics_money(prepayment_applied_gross),
            "billed_to_patient_gross": economics_money(billed_to_patient_gross),
            "final_invoice_issued": final_invoice_issued,
            "patient_outstanding_gross": economics_money(patient_outstanding_gross),
            "invoice_settled_gross": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("invoice_settled_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "invoice_outstanding_gross": economics_money(invoice.try_get::<rust_decimal::Decimal, _>("invoice_outstanding_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "advance_available_gross": economics_money(advance_available_gross),
            "advance_applied_gross": economics_money(held.try_get::<rust_decimal::Decimal, _>("advance_applied_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "patient_credit_gross": economics_money(patient_credit_gross),
            "patient_open_gross": economics_money(patient_open_gross),
            "patient_cash_received_gross": economics_money(cash.try_get::<rust_decimal::Decimal, _>("received_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "patient_cash_refunded_gross": economics_money(cash.try_get::<rust_decimal::Decimal, _>("refunded_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "patient_cash_collected_gross": economics_money(cash.try_get::<rust_decimal::Decimal, _>("collected_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "partner_cost_net": (margin_visible && economics_valid).then(|| economics_money(incurred_net)),
            "partner_cost_vat": (margin_visible && economics_valid).then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("incurred_vat").unwrap_or(rust_decimal::Decimal::ZERO))),
            "partner_cost_gross": (margin_visible && economics_valid).then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("incurred_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
            "paid_to_partner_gross": margin_visible.then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("company_paid_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
            "unpaid_to_partner_gross": margin_visible.then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("remaining_liability_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
            "paid_directly_by_patient_gross": economics_money(external.try_get::<rust_decimal::Decimal, _>("patient_paid_direct_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "unbilled_patient_receivable_gross": economics_money(external.try_get::<rust_decimal::Decimal, _>("unbilled_patient_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO)),
            "margin_net": (margin_visible && economics_valid).then(|| economics_money(margin_net)),
            "margin_percent": (margin_visible && economics_valid).then(|| economics_money(margin_percent)),
        },
        "unassigned_external_cost_gross": margin_visible.then(|| economics_money(external.try_get::<rust_decimal::Decimal, _>("unassigned_cost_gross").unwrap_or(rust_decimal::Decimal::ZERO))),
        "counterparty_income": margin_visible.then(|| counterparty_income.to_json()),
        "warnings": warnings,
        "services": services,
        "concierge_sales": concierge_sales,
    }))
    .into_response()
}

/// Income of an order from issued invoices to clinics and other
/// counterparties that name it: outside the patient's invoices, inside the
/// margin. An invoice in another currency is listed but not counted.
#[derive(Debug, Default)]
struct CounterpartyIncome {
    revenue_net: rust_decimal::Decimal,
    revenue_vat: rust_decimal::Decimal,
    revenue_gross: rust_decimal::Decimal,
    /// Net of the pass-through lines (Durchlaufende Posten) in
    /// `revenue_net`: billed on at cost, outside the margin (QA T5-41).
    passthrough_revenue_net: rust_decimal::Decimal,
    outstanding_gross: rust_decimal::Decimal,
    currency_mismatch_count: usize,
    invoices: Vec<serde_json::Value>,
}

impl CounterpartyIncome {
    /// The income the margin counts: without the pass-through lines.
    fn agency_revenue_net(&self) -> rust_decimal::Decimal {
        self.revenue_net - self.passthrough_revenue_net
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "revenue_net": economics_money(self.revenue_net),
            "revenue_vat": economics_money(self.revenue_vat),
            "revenue_gross": economics_money(self.revenue_gross),
            "agency_revenue_net": economics_money(self.agency_revenue_net()),
            "passthrough_revenue_net": economics_money(self.passthrough_revenue_net),
            "outstanding_gross": economics_money(self.outstanding_gross),
            "invoices": self.invoices,
        })
    }
}

/// Net of the pass-through lines of a counterparty invoice, less what its
/// active credit notes took from them: a credit note with lines by its
/// pass-through lines, a legacy one without lines pro rata to the invoice's
/// pass-through share. Never above the invoice's remaining net.
fn counterparty_passthrough_net(
    line_items: &serde_json::Value,
    total_net: rust_decimal::Decimal,
    active_credits: &serde_json::Value,
    revenue_net: rust_decimal::Decimal,
) -> rust_decimal::Decimal {
    let zero = rust_decimal::Decimal::ZERO;
    let json_amount = |item: &serde_json::Value, key: &str| {
        match item.get(key) {
            Some(serde_json::Value::String(text)) => {
                rust_decimal::Decimal::from_str(text.trim()).ok()
            }
            Some(serde_json::Value::Number(number)) => {
                rust_decimal::Decimal::from_str(&number.to_string()).ok()
            }
            _ => None,
        }
        .unwrap_or(zero)
    };
    let invoice_passthrough: rust_decimal::Decimal = line_items
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| money::json_line_pass_through(*item))
        .map(|item| json_amount(item, "line_net"))
        .sum();
    if invoice_passthrough <= zero {
        return zero;
    }
    let credited: rust_decimal::Decimal = active_credits
        .as_array()
        .into_iter()
        .flatten()
        .map(|credit| {
            match crate::routes::invoices::credit_notes::parse_credit_note_lines(
                credit.get("line_items"),
            ) {
                Some(lines) => lines
                    .iter()
                    .filter(|line| line.is_cost_passthrough)
                    .map(|line| line.net)
                    .sum::<rust_decimal::Decimal>(),
                None if total_net > zero => money::round_cents(
                    json_amount(credit, "amount_net") * invoice_passthrough / total_net,
                ),
                None => zero,
            }
        })
        .sum();
    (invoice_passthrough - credited)
        .max(zero)
        .min(revenue_net.max(zero))
}

fn order_counterparty_income(
    rows: &[sqlx::postgres::PgRow],
    order_currency: &str,
) -> CounterpartyIncome {
    let mut income = CounterpartyIncome::default();
    for row in rows {
        let amount = |column: &str| {
            row.try_get::<rust_decimal::Decimal, _>(column)
                .unwrap_or(rust_decimal::Decimal::ZERO)
        };
        let passthrough_net = counterparty_passthrough_net(
            &row.try_get::<serde_json::Value, _>("line_items")
                .unwrap_or(serde_json::Value::Null),
            amount("total_net"),
            &row.try_get::<serde_json::Value, _>("active_credits")
                .unwrap_or(serde_json::Value::Null),
            amount("revenue_net"),
        );
        let currency = row.try_get::<String, _>("currency").unwrap_or_default();
        let counted = currency == order_currency;
        if counted {
            income.revenue_net += amount("revenue_net");
            income.revenue_vat += amount("revenue_vat");
            income.revenue_gross += amount("revenue_gross");
            income.passthrough_revenue_net += passthrough_net;
            income.outstanding_gross += amount("outstanding_gross");
        } else {
            income.currency_mismatch_count += 1;
        }
        income.invoices.push(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "recipient_name": row.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
            "currency": currency,
            "counted": counted,
            "revenue_net": economics_money(amount("revenue_net")),
            "passthrough_revenue_net": economics_money(passthrough_net),
            "revenue_gross": economics_money(amount("revenue_gross")),
            "outstanding_gross": economics_money(amount("outstanding_gross")),
        }));
    }
    income
}

/// Sale price of a concierge service: quantity × unit price, commercially
/// rounded to cents.
fn concierge_sale_price(
    quantity: rust_decimal::Decimal,
    unit_price: rust_decimal::Decimal,
) -> rust_decimal::Decimal {
    (quantity * unit_price).round_commercial(2)
}

/// Revenue of one concierge service from the issued invoice lines that bill
/// it (net of their credit notes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ConciergeInvoicedAmounts {
    net: rust_decimal::Decimal,
    vat: rust_decimal::Decimal,
    gross: rust_decimal::Decimal,
}

fn concierge_invoiced_revenue(
    rows: &[sqlx::postgres::PgRow],
) -> std::collections::HashMap<Uuid, ConciergeInvoicedAmounts> {
    rows.iter()
        .filter_map(|row| {
            let service_id = row.try_get::<Uuid, _>("concierge_service_id").ok()?;
            let amount = |column: &str| {
                row.try_get::<rust_decimal::Decimal, _>(column)
                    .unwrap_or(rust_decimal::Decimal::ZERO)
                    .round_commercial(2)
            };
            Some((
                service_id,
                ConciergeInvoicedAmounts {
                    net: amount("amount_net"),
                    vat: amount("amount_vat"),
                    gross: amount("amount_gross"),
                },
            ))
        })
        .collect()
}

/// One concierge service of the order as the «Concierge services» block
/// counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConciergeSaleState {
    /// Billed by an issued invoice line of the order: counted exactly in the
    /// order revenue (F-C8).
    Invoiced,
    /// Billing status billed/settled set by hand, no invoice line names it:
    /// information only.
    BilledWithoutInvoiceLine,
    /// Not billed yet (draft/ready, also when a draft holds it): planned,
    /// information only.
    NotBilled,
}

fn concierge_sale_state(billing_status: &str, invoiced: bool) -> ConciergeSaleState {
    if invoiced {
        ConciergeSaleState::Invoiced
    } else if matches!(billing_status, "billed" | "settled") {
        ConciergeSaleState::BilledWithoutInvoiceLine
    } else {
        ConciergeSaleState::NotBilled
    }
}

/// The «Concierge services» block of the order economics (owner 2026-11-12,
/// decision 7; F-C8). A service billed by an issued invoice line of the order
/// is counted exactly: its revenue (net of credit notes) is part of the
/// invoice revenue and assigned like an order service (`invoiced_total`).
/// Every other service stays information next to the totals, never added to
/// them (`counted_in_totals` = false for `billed_total`/`unbilled_total`): a
/// service billed by hand has no invoice line to count, an unbilled one may
/// be an order line as well.
fn order_concierge_sales(
    rows: &[sqlx::postgres::PgRow],
    currency: &str,
    invoiced: &std::collections::HashMap<Uuid, ConciergeInvoicedAmounts>,
) -> serde_json::Value {
    let mut invoiced_total = rust_decimal::Decimal::ZERO;
    let mut billed_total = rust_decimal::Decimal::ZERO;
    let mut unbilled_total = rust_decimal::Decimal::ZERO;
    let mut other_currency_count = 0_usize;
    let services = rows
        .iter()
        .map(|row| {
            let service_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let quantity = row
                .try_get::<rust_decimal::Decimal, _>("quantity")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let unit_price = row
                .try_get::<Option<rust_decimal::Decimal>, _>("unit_price")
                .unwrap_or_default()
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let sale_price = concierge_sale_price(quantity, unit_price);
            let billing_status = row
                .try_get::<String, _>("billing_status")
                .unwrap_or_default();
            let invoice_amounts = invoiced.get(&service_id).copied();
            let state = concierge_sale_state(&billing_status, invoice_amounts.is_some());
            let service_currency = row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| currency.to_string());
            let currency_matches_order = service_currency == currency;
            match (state, invoice_amounts) {
                // An invoice of the order is in the order's currency.
                (ConciergeSaleState::Invoiced, Some(amounts)) => invoiced_total += amounts.net,
                _ if !currency_matches_order => other_currency_count += 1,
                (ConciergeSaleState::BilledWithoutInvoiceLine, _) => billed_total += sale_price,
                _ => unbilled_total += sale_price,
            }
            serde_json::json!({
                "id": service_id,
                "title": row.try_get::<String, _>("title").unwrap_or_default(),
                "service_kind": row.try_get::<String, _>("service_kind").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "billing_status": billing_status,
                "billed": state != ConciergeSaleState::NotBilled,
                // Counted in the order revenue through its invoice line.
                "invoiced": state == ConciergeSaleState::Invoiced,
                "invoiced_net": invoice_amounts.map(|amounts| economics_money(amounts.net)),
                "invoiced_vat": invoice_amounts.map(|amounts| economics_money(amounts.vat)),
                "invoiced_gross": invoice_amounts.map(|amounts| economics_money(amounts.gross)),
                "currency": service_currency,
                "currency_matches_order": currency_matches_order,
                "quantity": economics_money(quantity),
                "unit_price": economics_money(unit_price),
                "sale_price": economics_money(sale_price),
                "starts_at": row
                    .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("starts_at")
                    .unwrap_or_default()
                    .map(|value| value.to_rfc3339()),
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        // `billed_total` and `unbilled_total` are information next to the
        // order totals; `invoiced_total` is already part of them.
        "counted_in_totals": false,
        "invoiced_total": economics_money(invoiced_total),
        "billed_total": economics_money(billed_total),
        "unbilled_total": economics_money(unbilled_total),
        "other_currency_count": other_currency_count,
        "services": services,
    })
}

/// Persist the commercial basis assembled by the lead wizard: the live gross
/// estimate and, when requested, the framework contract all orders refer to.
async fn update_order_commercial_basis(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderCommercialBasisRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::OrdersEdit) {
        return resp;
    }

    let order = match sqlx::query(
        r#"SELECT patient_id, source_lead_id, date_from, date_to,
                  total_estimated, order_service_total_gross(id) AS service_total,
                  prepayment_amount, signed_patient, signed_agency,
                  intake_state = 'draft' AND EXISTS (
                      SELECT 1 FROM leads l WHERE l.id = orders.source_lead_id
                      AND l.repeat_patient_id = orders.patient_id AND l.converted_patient_id IS NULL
                      AND l.failed_outcome_status = 'none'
                  ) AS repeat_draft
           FROM orders
           WHERE id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order commercial subject");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let order_patient_id = order
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let order_lead_id = order
        .try_get::<Option<Uuid>, _>("source_lead_id")
        .unwrap_or_default();
    let current_date_from = order
        .try_get::<Option<chrono::NaiveDate>, _>("date_from")
        .unwrap_or_default();
    let current_date_to = order
        .try_get::<Option<chrono::NaiveDate>, _>("date_to")
        .unwrap_or_default();
    let current_total_estimated = order
        .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
        .unwrap_or_default();
    let service_total = order
        .try_get::<Option<rust_decimal::Decimal>, _>("service_total")
        .unwrap_or_default();
    let current_prepayment_amount = order
        .try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount")
        .unwrap_or_default();
    match can_access_order_preparation(&state, &auth, order_id, order_patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    // Owner decision 2026-10-12 (QA C2-14): the client's signature of the
    // single order (Einzelauftrag) counts only with proof, like the framework
    // contract. It is recorded by the signed order document itself — a QES or
    // the scan of the signed copy (`POST /documents/{id}/paper-signature`) —
    // never by setting the flag by hand. A flag set earlier stays as it is.
    if body.signed_patient == Some(true) && !order.get::<bool, _>("signed_patient") {
        return coded_err(
            StatusCode::CONFLICT,
            "order_signature_evidence_required",
            "The client's signature of the order is recorded only by its signed document: a qualified electronic signature or the scan of the signed copy",
        );
    }

    if order.get::<bool, _>("repeat_draft")
        && (body.signed_patient == Some(true) || body.signed_agency == Some(true))
    {
        let current_document = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM documents d WHERE d.order_id=$1
             AND d.generated_template_id='single_order' AND d.status='active' AND d.file_deleted_at IS NULL
             AND d.order_intake_context=repeat_order_document_context($1)
             AND NOT EXISTS(SELECT 1 FROM documents n WHERE n.replaces_document_id=d.id))")
            .bind(order_id).fetch_one(&state.db).await;
        match current_document {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::CONFLICT,
                    "Generate the current order document before confirming its signatures",
                );
            }
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to verify signed order version",
                );
            }
        }
    }

    // GMED confirms a lead's order only after the client signed it and the
    // payer declaration is complete (third party: signed cost assumption).
    if body.signed_agency == Some(true)
        && order_lead_id.is_some()
        && let Err(response) = super::lead_payer::check_order_agency_signature(
            &state.db,
            order_id,
            body.signed_patient,
        )
        .await
    {
        return response;
    }
    // Owner decision 2026-11-12 (QA L11): GMED's signature waits for the
    // signed KÜE of the order, for every order (the KÜE says so).
    if body.signed_agency == Some(true) && !order.get::<bool, _>("signed_agency") {
        match sqlx::query_scalar::<_, bool>(
            crate::document_signatures::ORDER_COST_COVERAGE_PENDING_SQL,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(false) => {}
            Ok(true) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "order_agency_signature_waits_for_cost_coverage",
                    "GMED confirms the order only after the signed cost coverage declaration (Kostenübernahmeerklärung) is there",
                );
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "check the order's cost coverage declaration");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to verify the cost coverage declaration",
                );
            }
        }
    }

    let total_estimated = match body.total_estimated.as_deref() {
        Some(raw) => match raw.trim().parse::<rust_decimal::Decimal>() {
            Ok(value) if value >= rust_decimal::Decimal::ZERO => Some(value),
            _ => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "total_estimated must be a non-negative decimal",
                );
            }
        },
        None => None,
    };
    let prepayment_amount = match body.prepayment_amount.as_deref() {
        Some(raw) => match raw.trim().parse::<rust_decimal::Decimal>() {
            Ok(value) if value >= rust_decimal::Decimal::ZERO => Some(value),
            _ => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "prepayment_amount must be a non-negative decimal",
                );
            }
        },
        None => None,
    };
    let prepayment_due_patch = match body.prepayment_due_at.as_deref() {
        None => None,
        Some("") => Some(None),
        Some(value) => match chrono::DateTime::parse_from_rfc3339(value) {
            Ok(date) => Some(Some(date.with_timezone(&chrono::Utc))),
            Err(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "prepayment_due_at must be an ISO date and time with timezone",
                );
            }
        },
    };
    let date_from_patch = match body.date_from.as_deref() {
        Some(value) => match parse_optional_order_date(Some(value)) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let date_to_patch = match body.date_to.as_deref() {
        Some(value) => match parse_optional_order_date(Some(value)) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let effective_date_from = date_from_patch.unwrap_or(current_date_from);
    let effective_date_to = date_to_patch.unwrap_or(current_date_to);
    if let Err(resp) = validate_order_date_range(effective_date_from, effective_date_to) {
        return resp;
    }
    // The prepayment is measured against the order total shown everywhere: the
    // gross of the services, the stored estimate only for an order without
    // any (QA 2026-10-31). A request that leaves both as they are is not
    // checked: an order whose total fell below its prepayment keeps saving,
    // and the order workspace asks to adjust the prepayment.
    let effective_total_estimated = service_total
        .or(total_estimated)
        .or(current_total_estimated);
    let effective_prepayment_amount = if body.prepayment_required == Some(false) {
        None
    } else {
        prepayment_amount.or(current_prepayment_amount)
    };
    let checks_prepayment =
        prepayment_amount.is_some() || (service_total.is_none() && total_estimated.is_some());
    if checks_prepayment
        && let (Some(amount), Some(total)) =
            (effective_prepayment_amount, effective_total_estimated)
        && amount > total
    {
        return prepayment_exceeds_total_err(Some(total));
    }

    if let Some(contract_id) = body.contract_id {
        let contract = match sqlx::query(
            "SELECT patient_id, lead_id, status FROM framework_contracts WHERE id = $1",
        )
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Framework contract not found",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_id, contract_id = %contract_id, "validate order commercial contract");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        // A terminated contract is final; the order needs a new contract.
        if contract.try_get::<String, _>("status").unwrap_or_default() == "terminated" {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Framework contract was terminated; create a new contract",
            );
        }
        let contract_patient_id = contract
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let contract_lead_id = contract
            .try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default();
        let belongs_to_subject = match order_patient_id {
            Some(patient_id) => {
                contract_patient_id == Some(patient_id)
                    || (order.get::<bool, _>("repeat_draft")
                        && contract_patient_id.is_none()
                        && order_lead_id.is_some()
                        && contract_lead_id == order_lead_id)
            }
            None => {
                (order_lead_id.is_some() && contract_lead_id == order_lead_id)
                    || match can_reuse_patient_contract(
                        &state,
                        &auth,
                        order_lead_id,
                        contract_patient_id,
                    )
                    .await
                    {
                        Ok(allowed) => allowed,
                        Err(response) => return response,
                    }
            }
        };
        if !belongs_to_subject {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                if order_patient_id.is_some() {
                    "Framework contract does not belong to patient"
                } else {
                    "Framework contract does not belong to lead"
                },
            );
        }
    }

    // A moved programme period or a changed prepayment changes the terms the
    // client signed (QA C3-01, QA 2026-10-31): the order row is locked and its
    // terms compared around the update.
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %order_id, "begin order commercial basis update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order commercial basis",
            );
        }
    };
    if body.contract_id.is_some()
        || body.signed_patient == Some(true)
        || body.signed_agency == Some(true)
    {
        match super::lead_representatives::contract_subject_details_missing(
            &mut transaction,
            order_lead_id,
            order_patient_id,
            Some(order_id),
        )
        .await
        {
            Ok(missing) if !missing.is_empty() => {
                return super::lead_representatives::contract_details_incomplete(&missing);
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, %order_id, "validate contracting representatives for commercial basis");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check representatives",
                );
            }
        }
    }
    let terms_before = match client_terms::lock_before(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order terms for commercial basis");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order commercial basis",
            );
        }
    };

    let persisted_total_estimated = service_total.or(total_estimated);
    let updated = sqlx::query(
        r#"UPDATE orders
         SET total_estimated = COALESCE(order_service_total_gross(id), $2, total_estimated),
             contract_id = COALESCE($3, contract_id),
             signed_patient = COALESCE($4, signed_patient),
             signed_agency = COALESCE($5, signed_agency),
             prepayment_required = COALESCE($6, prepayment_required),
             prepayment_amount = CASE
                 WHEN $6 IS FALSE THEN NULL
                 ELSE COALESCE($7, prepayment_amount)
             END,
             prepayment_due_at = CASE WHEN $6 IS FALSE THEN NULL WHEN $13 THEN $14 ELSE prepayment_due_at END,
             needs_description = COALESCE($8, needs_description),
             date_from = CASE WHEN $9 THEN $10 ELSE date_from END,
             date_to = CASE WHEN $11 THEN $12 ELSE date_to END,
             signed_patient_at = CASE
                 WHEN $4 IS TRUE THEN COALESCE(signed_patient_at, now())
                 WHEN $4 IS FALSE THEN NULL
                 ELSE signed_patient_at
             END,
             signed_agency_at = CASE
                 WHEN $5 IS TRUE THEN COALESCE(signed_agency_at, now())
                 WHEN $5 IS FALSE THEN NULL
                 ELSE signed_agency_at
             END,
             signed_at = CASE
                 WHEN COALESCE($4, signed_patient) AND COALESCE($5, signed_agency)
                     THEN COALESCE(signed_at, now())
                 ELSE NULL
             END,
             updated_at = now()
         WHERE id = $1
           AND (
               NOT $15
               OR CASE
                   WHEN $6 IS FALSE THEN NULL
                   ELSE COALESCE($7, prepayment_amount)
               END IS NULL
               OR COALESCE(order_service_total_gross(id), $2, total_estimated) IS NULL
               OR CASE
                   WHEN $6 IS FALSE THEN NULL
                   ELSE COALESCE($7, prepayment_amount)
               END <= COALESCE(order_service_total_gross(id), $2, total_estimated)
           )
         RETURNING contract_id, total_estimated, signed_patient, signed_agency,
                   signed_patient_at, signed_agency_at, prepayment_required,
                   prepayment_amount, prepayment_due_at, signed_at,
                   date_from, date_to"#,
    )
    .bind(order_id)
    .bind(persisted_total_estimated)
    .bind(body.contract_id)
    .bind(body.signed_patient)
    .bind(body.signed_agency)
    .bind(body.prepayment_required)
    .bind(prepayment_amount)
    .bind(body.needs_description.as_deref())
    .bind(date_from_patch.is_some())
    .bind(date_from_patch.flatten())
    .bind(date_to_patch.is_some())
    .bind(date_to_patch.flatten())
    .bind(prepayment_due_patch.is_some())
    .bind(prepayment_due_patch.flatten())
    .bind(checks_prepayment)
    .fetch_optional(&mut *transaction)
    .await;
    let updated = match updated {
        Ok(Some(row)) => {
            match client_terms::settle(
                &mut transaction,
                order_id,
                &terms_before,
                body.confirm_signature_reset,
                Some(auth.user_id),
                "order_commercial_basis",
            )
            .await
            {
                Ok(change) => match transaction.commit().await {
                    Ok(()) => Ok(Some((row, change))),
                    Err(error) => Err(error),
                },
                Err(client_terms::TermsError::Refused(response)) => return response,
                Err(client_terms::TermsError::Database(error)) => Err(error),
            }
        }
        Ok(None) => Ok(None),
        Err(error) => Err(error),
    };
    match updated {
        Ok(Some((row, terms_change))) => {
            // A reset by the changed terms leaves the order unsigned.
            let signature_reset = terms_change.signature_reset();
            let contract_id = row
                .try_get::<Option<Uuid>, _>("contract_id")
                .unwrap_or_default();
            let total_estimated = row
                .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
                .unwrap_or_default();
            let signed_patient =
                !signature_reset && row.try_get::<bool, _>("signed_patient").unwrap_or(false);
            let signed_agency =
                !signature_reset && row.try_get::<bool, _>("signed_agency").unwrap_or(false);
            let signed_patient_at = row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_patient_at")
                .unwrap_or_default()
                .filter(|_| !signature_reset);
            let signed_agency_at = row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_agency_at")
                .unwrap_or_default()
                .filter(|_| !signature_reset);
            let prepayment_required = row
                .try_get::<bool, _>("prepayment_required")
                .unwrap_or(false);
            let prepayment_amount = row
                .try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount")
                .unwrap_or_default();
            let signed_at = row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at")
                .unwrap_or_default()
                .filter(|_| !signature_reset);
            let date_from = row
                .try_get::<Option<chrono::NaiveDate>, _>("date_from")
                .unwrap_or_default();
            let date_to = row
                .try_get::<Option<chrono::NaiveDate>, _>("date_to")
                .unwrap_or_default();
            state.audit_sender.try_send(audit::domain_event(
                "update_order_commercial_basis",
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "contract_id": contract_id,
                    "total_estimated": total_estimated.map(|value| value.to_string()),
                    "signed_patient": signed_patient,
                    "signed_agency": signed_agency,
                    "prepayment_required": prepayment_required,
                    "prepayment_amount": prepayment_amount.map(|value| value.to_string()),
                    "prepayment_due_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepayment_due_at").unwrap_or_default(),
                    "date_from": date_from.map(|value| value.to_string()),
                    "date_to": date_to.map(|value| value.to_string()),
                }),
            ));
            if let Err(error) =
                crate::services::order_payment_tracking::sync_notifications(&state, Some(order_id))
                    .await
            {
                tracing::error!(%error, %order_id, "notify commercial payment deadline change");
            }
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.updated",
                order_id,
                serde_json::json!({
                    "action": "update_order_commercial_basis",
                    "signature_reset": signature_reset,
                }),
            )
            .await;
            Json(serde_json::json!({
                "ok": true,
                "order_id": order_id,
                "patient_id": order_patient_id,
                "lead_id": order_lead_id,
                "contract_id": contract_id,
                "total_estimated": total_estimated.map(|value| value.to_string()),
                "signed_patient": signed_patient,
                "signed_agency": signed_agency,
                "signed_patient_at": signed_patient_at.map(|value| value.to_rfc3339()),
                "signed_agency_at": signed_agency_at.map(|value| value.to_rfc3339()),
                "signed_at": signed_at.map(|value| value.to_rfc3339()),
                "prepayment_required": prepayment_required,
                "prepayment_amount": prepayment_amount.map(|value| value.to_string()),
                    "prepayment_due_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepayment_due_at").unwrap_or_default(),
                "date_from": date_from.map(|value| value.to_string()),
                "date_to": date_to.map(|value| value.to_string()),
                "signature_reset": signature_reset,
            }))
            .into_response()
        }
        Ok(None) => prepayment_exceeds_total_err(effective_total_estimated),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update order commercial basis");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order commercial basis",
            )
        }
    }
}

async fn update_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<StatusRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEdit) {
        return response;
    }
    let requested_status = body.status.trim().to_lowercase();
    let discards_draft = requested_status == "cancelled"
        && match super::order_intakes::can_discard_draft(&state, &auth, order_id).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    if !discards_draft {
        match can_access_order(&state, &auth, order_id, None).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(response) => return response,
        }
    }

    if !is_valid_order_status(&requested_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid order status");
    }

    let context = match sqlx::query(
        r#"SELECT phase, status,
                  COALESCE(o.patient_id, l.converted_patient_id) AS patient_id
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order status context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order status",
            );
        }
    };
    let current_status: String = context.try_get("status").unwrap_or_default();
    let current_phase: String = context.try_get("phase").unwrap_or_default();
    if current_status == requested_status {
        return Json(serde_json::json!({"ok": true})).into_response();
    }
    if !allowed_order_statuses(&current_status).contains(&requested_status.as_str()) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("Order status cannot change from {current_status} to {requested_status}"),
        );
    }

    if requested_status == "cancelled" {
        let reason = match normalize_order_cancellation_reason(
            body.reason.as_deref().or(body.note.as_deref()),
        ) {
            Ok(value) => value,
            Err(response) => return response,
        };
        return cancel_order(&state, &auth, order_id, &reason).await;
    }

    // A pause carries its reason, as a cancellation does (QA T2-34). It is
    // kept as the note of the status change in the audit trail.
    let pause_reason = if requested_status == "paused" {
        let reason = body
            .reason
            .as_deref()
            .or(body.note.as_deref())
            .map(str::trim)
            .unwrap_or_default();
        if !(3..=1000).contains(&reason.chars().count()) {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_pause_reason_length",
                "A pause reason of 3 to 1000 characters is required",
            );
        }
        Some(reason.to_string())
    } else {
        None
    };

    if requested_status == "completed" {
        if current_phase != "followup" {
            return lifecycle_gate_err(
                "completed",
                &["Order must reach the follow-up phase before completion".to_string()],
            );
        }
        let patient_id = context
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let Some(patient_id) = patient_id else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be linked to a patient before completion",
            );
        };
        let process_gates =
            match load_order_process_readiness(&state, order_id, Some(patient_id)).await {
                Ok(value) => value,
                Err(response) => return response,
            };
        let blockers = match load_order_completion_blockers(&state, order_id, &process_gates).await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !blockers.is_empty() {
            return lifecycle_gate_err("completed", &blockers);
        }
    }

    let note = pause_reason.or_else(|| {
        body.note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    });
    let payload = serde_json::json!({
        "from_status": current_status,
        "status": requested_status,
        "phase": current_phase,
        "note": note,
    });
    let failed = |error: sqlx::Error, step: &str| {
        tracing::error!(error = %error, order_id = %order_id, step, "update order status");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order status",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin"),
    };
    // Lock the order row before re-verifying gates so concurrent mutations
    // cannot slip between the gate check and the status update. FOR NO KEY
    // UPDATE serializes against order updates/FOR UPDATE without conflicting
    // with FOR KEY SHARE FK checks from child-table ensure queries.
    let locked = match sqlx::query(
        r#"SELECT o.phase, o.status,
                  COALESCE(o.patient_id, l.converted_patient_id) AS patient_id
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1
           FOR NO KEY UPDATE OF o"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock"),
    };
    let locked_status: String = locked.try_get("status").unwrap_or_default();
    let locked_phase: String = locked.try_get("phase").unwrap_or_default();
    if locked_status != current_status || locked_phase != current_phase {
        return err(
            StatusCode::CONFLICT,
            "The order status changed meanwhile; reload the order and try again",
        );
    }
    if requested_status == "completed" {
        let Some(locked_patient_id) = locked
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default()
        else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be linked to a patient before completion",
            );
        };
        let process_gates =
            match load_order_process_readiness(&state, order_id, Some(locked_patient_id)).await {
                Ok(value) => value,
                Err(response) => return response,
            };
        let blockers = match load_order_completion_blockers(&state, order_id, &process_gates).await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        if !blockers.is_empty() {
            return lifecycle_gate_err("completed", &blockers);
        }
    }
    // The status only changes from the state the checks above saw, and the
    // audit row commits with it.
    let updated = match sqlx::query(
        r#"UPDATE orders
           SET status = $2
           WHERE id = $1 AND status = $3 AND phase = $4"#,
    )
    .bind(order_id)
    .bind(&requested_status)
    .bind(&current_status)
    .bind(&current_phase)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected() > 0,
        Err(error) => return failed(error, "update"),
    };
    if updated {
        if let Err(error) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "update_order_status",
                Some(auth.user_id),
                "order",
                Some(order_id),
                payload.clone(),
            ),
        )
        .await
        {
            return failed(error, "audit");
        }
        // The order's tariff follows a pause and its resumption (QA C-02,
        // 2026-11-12): a paused subscription closes new portal actions but
        // keeps booked visits, the chat and the patient's own requests
        // readable (`portal_subscription.rs`, owner decision 2026-11-10).
        let subscription_change = match (current_status.as_str(), requested_status.as_str()) {
            ("active", "paused") => Some(("active", "paused", "pause_patient_service_package")),
            ("paused", "active") => Some(("paused", "active", "resume_patient_service_package")),
            _ => None,
        };
        if let Some((from, to, action)) = subscription_change {
            let changed = match sqlx::query_as::<_, (Uuid, Uuid)>(
                r#"UPDATE patient_service_packages
                   SET status = $3, updated_at = now()
                   WHERE order_id = $1 AND status = $2
                   RETURNING id, patient_id"#,
            )
            .bind(order_id)
            .bind(from)
            .bind(to)
            .fetch_all(&mut *tx)
            .await
            {
                Ok(rows) => rows,
                Err(error) => return failed(error, "subscription"),
            };
            for (patient_service_package_id, patient_id) in changed {
                if let Err(error) = audit::write_in_transaction(
                    &mut tx,
                    &audit::domain_event(
                        action,
                        Some(auth.user_id),
                        "patient",
                        Some(patient_id),
                        serde_json::json!({
                            "patient_service_package_id": patient_service_package_id,
                            "order_id": order_id,
                            "from_status": from,
                            "status": to,
                        }),
                    ),
                )
                .await
                {
                    return failed(error, "subscription audit");
                }
            }
        }
        if let Err(error) = tx.commit().await {
            return failed(error, "commit");
        }
    }
    if !updated {
        return err(
            StatusCode::CONFLICT,
            "The order status changed meanwhile; reload the order and try again",
        );
    }
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.status_changed",
        order_id,
        payload,
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

/// What cancelling an order changed inside its transaction; used for the
/// response, the preview, audit and realtime events after commit.
struct OrderCancellation {
    previous_status: String,
    phase: String,
    cancelled_services: Vec<serde_json::Value>,
    cancelled_service_ids: Vec<Uuid>,
    /// Every appointment cancelled with the order, upcoming and past.
    cancelled_appointment_ids: Vec<Uuid>,
    /// The past-dated unfinished ones among them (QA T2-06).
    cancelled_past_appointment_ids: Vec<Uuid>,
    /// Past-dated unfinished appointments left open (in progress, or an
    /// interpreter is booked or reported).
    kept_past_appointment_ids: Vec<Uuid>,
    /// Open concierge services cancelled with the order.
    cancelled_concierge_service_ids: Vec<Uuid>,
    /// Partner bookings and billed services kept for the concierge's decision.
    kept_concierge_service_ids: Vec<Uuid>,
    /// Partner bookings flagged for a decision instead (published after commit).
    concierge_decision_notifications:
        Vec<crate::services::concierge_service_tasks::PendingBookingDecisionNotification>,
    closed_quotes: Vec<crate::routes::contracts::ClosedOrderQuote>,
    rejected_amendment_ids: Vec<Uuid>,
    settlement: Option<serde_json::Value>,
    /// Open checklist items resolved as "not required" (`order_cancelled`).
    checklist_changes: Vec<crate::routes::workflow_checklists::ChecklistItemSync>,
    /// Draft invoices that bill planned services of the order: the
    /// cancellation waits for them ([`cancel_order`]), the preview names them.
    draft_invoices: Vec<serde_json::Value>,
}

impl OrderCancellation {
    fn summary_json(&self, reason: Option<&str>) -> serde_json::Value {
        serde_json::json!({
            "reason": reason,
            "previous_status": self.previous_status,
            "phase": self.phase,
            "cancelled_services": self.cancelled_services,
            "cancelled_appointment_ids": self.cancelled_appointment_ids,
            "cancelled_past_appointment_ids": self.cancelled_past_appointment_ids,
            "kept_past_appointment_ids": self.kept_past_appointment_ids,
            "cancelled_concierge_service_ids": self.cancelled_concierge_service_ids,
            "kept_concierge_service_ids": self.kept_concierge_service_ids,
            "closed_quotes": self
                .closed_quotes
                .iter()
                .map(|quote| serde_json::json!({
                    "id": quote.id,
                    "quote_number": quote.quote_number,
                    "previous_status": quote.previous_status,
                }))
                .collect::<Vec<_>>(),
            "rejected_amendment_ids": self.rejected_amendment_ids,
            // What stays on the order as the basis for final billing or a
            // refund: delivered/approved/invoiced services and third-party
            // costs (accrued), released invoices and received cash.
            "settlement": self.settlement,
            "draft_invoices": self.draft_invoices,
        })
    }
}

fn normalize_order_cancellation_reason(
    reason: Option<&str>,
) -> Result<String, axum::response::Response> {
    let reason = reason.map(str::trim).unwrap_or_default();
    let reason_len = reason.chars().count();
    if !(3..=1000).contains(&reason_len)
        || reason == crate::routes::invoices::termination_settlements::CONTRACT_TERMINATED_REASON
        || reason == LEAD_ARCHIVED_CANCELLATION_REASON
        || reason == LEAD_DELETED_CANCELLATION_REASON
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancellation reason of 3 to 1000 characters is required",
        ));
    }
    Ok(reason.to_string())
}

/// Draft invoices that bill planned services of the order. A draft only
/// reserves its lines and they cannot be edited, so it is cancelled first, as
/// for a single service (`service_reversal`, QA 2026-10-31). Read under the
/// locks of the cancellation: no new draft comes from the order's quotes.
async fn draft_invoices_of_planned_services(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
) -> Result<Vec<serde_json::Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT invoice.id, invoice.total_gross, UPPER(invoice.currency) AS currency
           FROM invoices invoice
           WHERE invoice.status = 'draft'
             AND (
                 (invoice.invoice_type = 'advance' AND invoice.order_id = $1)
                 OR (
                     invoice.invoice_type <> 'advance'
                     AND EXISTS (
                         SELECT 1
                         FROM order_leistungen service
                         WHERE service.order_id = $1
                           AND service.status = 'planned'
                           AND (
                               EXISTS (
                                   SELECT 1
                                   FROM invoice_order_line_allocations allocation
                                   WHERE allocation.invoice_id = invoice.id
                                     AND allocation.order_leistung_id = service.id
                               )
                               OR invoice.line_items @> jsonb_build_array(
                                   jsonb_build_object('source_order_leistung_id', service.id::text)
                               )
                           )
                     )
                 )
             )
           ORDER BY invoice.created_at, invoice.id"#,
    )
    .bind(order_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "total_gross": row
                    .try_get::<rust_decimal::Decimal, _>("total_gross")
                    .map(money::money_string)
                    .unwrap_or_default(),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
            })
        })
        .collect())
}

/// Cancels an order inside `tx`. Planned services are cancelled (they keep
/// who, when and why); upcoming appointments and past unfinished ones nothing
/// shows to have taken place are cancelled with the side effects of a manual
/// cancellation; open quotes are closed so nothing more
/// is invoiced from them; pending amount amendments are rejected. Delivered,
/// approved and invoiced services, issued invoices and payments stay: they
/// are the basis for the final invoice or a refund, returned as `settlement`.
async fn cancel_order_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    actor_id: Uuid,
    reason: &str,
) -> Result<OrderCancellation, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %order_id, "cancel order");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order status",
        )
    };

    let order = sqlx::query("SELECT status, phase FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(failed)?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Order not found"))?;
    let previous_status: String = order.try_get("status").unwrap_or_default();
    let phase: String = order.try_get("phase").unwrap_or_default();
    if !allowed_order_statuses(&previous_status).contains(&"cancelled") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("Order status cannot change from {previous_status} to cancelled"),
        ));
    }

    // Quotes before services: the lock order of an invoice from a quote.
    crate::routes::contracts::lock_open_order_quotes_tx(tx, order_id)
        .await
        .map_err(failed)?;
    let draft_invoices = draft_invoices_of_planned_services(tx, order_id)
        .await
        .map_err(failed)?;

    let service_rows = sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'cancelled',
               cancelled_at = now(),
               cancelled_by = $2,
               cancellation_reason = $3
           WHERE order_id = $1
             AND status = 'planned'
           RETURNING id,
                     COALESCE(NULLIF(BTRIM(agency_service_name_snapshot), ''), description) AS description,
                     quantity, unit_price_snapshot, vat_rate_snapshot, is_cost_passthrough,
                     discount_percent, UPPER(currency) AS currency"#,
    )
    .bind(order_id)
    .bind(actor_id)
    .bind(reason)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;
    let mut cancelled_service_ids = Vec::with_capacity(service_rows.len());
    let mut cancelled_services = Vec::with_capacity(service_rows.len());
    for row in &service_rows {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let quantity = row
            .try_get::<rust_decimal::Decimal, _>("quantity")
            .unwrap_or_default();
        let vat_rate = if row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false)
        {
            rust_decimal::Decimal::ZERO
        } else {
            row.try_get::<rust_decimal::Decimal, _>("vat_rate_snapshot")
                .unwrap_or_default()
        };
        let amounts = money::line_amounts(
            quantity,
            row.try_get::<rust_decimal::Decimal, _>("unit_price_snapshot")
                .unwrap_or_default(),
            vat_rate,
            row.try_get::<rust_decimal::Decimal, _>("discount_percent")
                .unwrap_or_default(),
        );
        cancelled_service_ids.push(id);
        cancelled_services.push(serde_json::json!({
            "id": id,
            "description": row.try_get::<String, _>("description").unwrap_or_default(),
            "quantity": quantity.normalize().to_string(),
            "gross": money::money_string(amounts.gross),
            "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
        }));
    }

    let appointments =
        crate::routes::appointments::cancel_open_order_appointments_in_tx(tx, order_id, actor_id)
            .await?;

    // Open concierge services of the order are cancelled with it; a partner
    // booking is flagged for its concierge's decision (QA 2026-11-30 D-7).
    // A withdrawn lead order is reopened as it was, so it keeps them.
    let (cancelled_concierge_service_ids, kept_concierge_service_ids, closed_concierge) =
        if reason == LEAD_ARCHIVED_CANCELLATION_REASON {
            Default::default()
        } else {
            crate::services::concierge_service_tasks::close_services_of_cancelled_order_in_tx(
                tx, order_id, actor_id,
            )
            .await
            .map_err(failed)?
        };

    // Open checklist work of the order no longer applies; its tasks are
    // cancelled with it (owner decision 2026-09-28).
    let mut checklist_changes =
        crate::routes::workflow_checklists::resolve_items_of_cancelled_order_in_tx(
            tx, order_id, actor_id,
        )
        .await
        .map_err(failed)?;
    checklist_changes.extend(closed_concierge.checklist_changes);

    // Cancel any remaining open non-concierge-service tasks linked to this
    // cancelled order (e.g. manual order tasks or interpreter-assignment tasks)
    // so they do not stay orphaned in the Work Center.
    if reason != LEAD_ARCHIVED_CANCELLATION_REASON {
        sqlx::query(
            r#"UPDATE tasks
               SET status = 'cancelled', updated_at = now()
               WHERE order_id = $1
                 AND concierge_service_id IS NULL
                 AND status NOT IN ('completed', 'cancelled')
                 AND deleted_at IS NULL"#,
        )
        .bind(order_id)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
    }

    let closed_quotes = crate::routes::contracts::close_open_order_quotes_for_cancelled_order_tx(
        tx, order_id, actor_id,
    )
    .await
    .map_err(failed)?;

    let rejected_amendment_ids = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE order_amendments
           SET status = 'rejected', decided_by = $2, decided_at = now(), decision_note = $3
           WHERE order_id = $1 AND status = 'pending'
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(actor_id)
    .bind(format!("Auftrag storniert: {reason}"))
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;

    sqlx::query(
        r#"UPDATE orders
           SET status = 'cancelled',
               cancelled_at = now(),
               cancelled_by = $2,
               cancellation_reason = $3,
               total_estimated = COALESCE(order_service_total_gross(id), total_estimated)
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(actor_id)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;

    let settlement =
        crate::routes::invoices::termination_settlements::compute_order_settlement(tx, order_id)
            .await
            .map_err(failed)?
            .map(|settlement| settlement.preview_json());

    Ok(OrderCancellation {
        previous_status,
        phase,
        cancelled_services,
        cancelled_service_ids,
        cancelled_appointment_ids: appointments.cancelled,
        cancelled_past_appointment_ids: appointments.cancelled_past,
        kept_past_appointment_ids: appointments.kept_past,
        cancelled_concierge_service_ids,
        kept_concierge_service_ids,
        concierge_decision_notifications: closed_concierge.decision_notifications,
        closed_quotes,
        rejected_amendment_ids,
        settlement,
        checklist_changes,
        draft_invoices,
    })
}

async fn cancel_order(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    reason: &str,
) -> axum::response::Response {
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, %order_id, "begin order cancellation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order status",
            );
        }
    };
    let cancellation = match cancel_order_in_tx(&mut tx, order_id, auth.user_id, reason).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    // Dropping the transaction rolls the cancellation back.
    if !cancellation.draft_invoices.is_empty() {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "order_services_on_draft_invoice",
                "message": "Planned services of the order are on a draft invoice; cancel the draft invoice first, then the order",
                "draft_invoices": cancellation.draft_invoices,
            })),
        )
            .into_response();
    }
    if let Err(error) =
        crate::routes::invoices::termination_settlements::open_cancelled_order_settlement_tx(
            &mut tx,
            order_id,
            auth.user_id,
        )
        .await
    {
        tracing::error!(error = %error, %order_id, "open cancelled order settlement");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order status",
        );
    }
    // The order, its closed quotes, cancelled services and rejected amount
    // changes are audited in the cancellation transaction.
    let mut audit_events = vec![audit::domain_event(
        "cancel_order",
        Some(auth.user_id),
        "order",
        Some(order_id),
        serde_json::json!({
            "from_status": cancellation.previous_status,
            "status": "cancelled",
            "phase": cancellation.phase,
            "reason": reason,
            "cancelled_service_ids": cancellation.cancelled_service_ids,
            "cancelled_appointment_ids": cancellation.cancelled_appointment_ids,
            "cancelled_concierge_service_ids": cancellation.cancelled_concierge_service_ids,
            "kept_concierge_service_ids": cancellation.kept_concierge_service_ids,
            "closed_quote_ids": cancellation
                .closed_quotes
                .iter()
                .map(|quote| quote.id)
                .collect::<Vec<_>>(),
            "rejected_amendment_ids": cancellation.rejected_amendment_ids,
            "accrued_gross": cancellation.settlement.as_ref().map(|value| value["accrued_gross"].clone()),
            "invoiced_gross": cancellation.settlement.as_ref().map(|value| value["invoiced_gross"].clone()),
            "paid_gross": cancellation.settlement.as_ref().map(|value| value["paid_gross"].clone()),
            "balance_gross": cancellation.settlement.as_ref().map(|value| value["balance_gross"].clone()),
        }),
    )];
    audit_events.extend(cancellation.closed_quotes.iter().map(|quote| {
        audit::domain_event(
            "close_quote_for_cancelled_order",
            Some(auth.user_id),
            "quote",
            Some(quote.id),
            serde_json::json!({
                "quote_number": quote.quote_number,
                "previous_status": quote.previous_status,
                "status": "rejected",
                "order_id": order_id,
            }),
        )
    }));
    audit_events.extend(cancellation.cancelled_service_ids.iter().map(|service_id| {
        audit::domain_event(
            "cancel_order_service",
            Some(auth.user_id),
            "order_leistung",
            Some(*service_id),
            serde_json::json!({
                "order_id": order_id,
                "previous_status": "planned",
                "reason": reason,
                "cause": "order_cancelled",
            }),
        )
    }));
    audit_events.extend(
        cancellation
            .rejected_amendment_ids
            .iter()
            .map(|amendment_id| {
                audit::domain_event(
                    "reject_order_amendment",
                    Some(auth.user_id),
                    "order_amendment",
                    Some(*amendment_id),
                    serde_json::json!({
                        "order_id": order_id,
                        "previous_status": "pending",
                        "status": "rejected",
                        "cause": "order_cancelled",
                    }),
                )
            }),
    );
    for event in &audit_events {
        if let Err(error) = audit::write_in_transaction(&mut tx, event).await {
            tracing::error!(error = %error, %order_id, action = %event.action, "audit order cancellation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order status",
            );
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, %order_id, "commit order cancellation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order status",
        );
    }

    for quote in &cancellation.closed_quotes {
        crate::realtime::publish_quote_event(
            state,
            Some(auth.user_id),
            "quote.status_changed",
            quote.id,
            serde_json::json!({
                "status": "rejected",
                "previous_status": quote.previous_status,
                "order_id": order_id,
                "reason": "order_cancelled",
            }),
        )
        .await;
    }
    crate::realtime::publish_order_event(
        state,
        Some(auth.user_id),
        "order.status_changed",
        order_id,
        serde_json::json!({
            "from_status": cancellation.previous_status,
            "status": "cancelled",
            "phase": cancellation.phase,
            "note": reason,
        }),
    )
    .await;
    crate::routes::appointments::publish_cancelled_order_appointments(
        state,
        auth.user_id,
        order_id,
        &cancellation.cancelled_appointment_ids,
        "order_cancelled",
    )
    .await;
    crate::routes::workflow_checklists::publish_checklist_item_changes(
        state,
        auth.user_id,
        &cancellation.checklist_changes,
    )
    .await;
    crate::services::concierge_service_tasks::publish_booking_decision_notifications(
        state,
        &cancellation.concierge_decision_notifications,
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "status": "cancelled",
        "cancellation": cancellation.summary_json(Some(reason)),
    }))
    .into_response()
}

/// Cancellation reason of a lead's preparation order withdrawn because the
/// failed-lead workflow archived the lead. Reserved like
/// `contract_terminated`: staff cannot enter it, and returning the lead to
/// work reopens exactly the orders that carry it.
pub(crate) const LEAD_ARCHIVED_CANCELLATION_REASON: &str = "lead_archived";
/// Cancellation reason of a lead's preparation order withdrawn because the
/// lead was deleted and anonymised; that cancellation is final.
pub(crate) const LEAD_DELETED_CANCELLATION_REASON: &str = "lead_deleted";

/// A lead's preparation order withdrawn together with the failed lead. A
/// preparation order was opened for the lead while staff prepare it and no
/// patient has taken it over: a first intake's order before the conversion
/// (`patient_id IS NULL`) or a repeat intake's draft (`intake_state =
/// 'draft'`). A converted lead's order belongs to the patient.
pub(crate) struct WithdrawnLeadOrder {
    order_id: Uuid,
    reason: &'static str,
    cancellation: OrderCancellation,
}

/// Withdraws, inside the failed-lead transaction, the lead's open preparation
/// orders: each is cancelled like any order ([`cancel_order_in_tx`] cancels
/// planned services and upcoming appointments, closes open quotes and rejects
/// pending amendments) with a reserved reason, and audited in the same
/// transaction. An order with an invoice (patient or supplier, even a draft)
/// is never cancelled as a side effect: the lead stays open until the order
/// is settled in the order card (409). A lead's order has no workflow
/// checklist before it belongs to a patient, so no checklist task is open.
pub(crate) async fn withdraw_lead_orders_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor_id: Uuid,
    reason: &'static str,
    lead_reason: &str,
) -> Result<Vec<WithdrawnLeadOrder>, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %lead_id, "withdraw lead orders");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to withdraw the lead's order",
        )
    };
    let order_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM orders
           WHERE source_lead_id = $1
             AND status IN ('active', 'paused')
             AND (patient_id IS NULL OR intake_state = 'draft')
           ORDER BY created_at, id
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;
    if order_ids.is_empty() {
        return Ok(Vec::new());
    }

    let invoiced: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
                   SELECT 1 FROM invoices
                   WHERE order_id = ANY($1) AND status <> 'cancelled'
               ) OR EXISTS (
                   SELECT 1 FROM external_invoices
                   WHERE order_id = ANY($1) AND status <> 'cancelled'
               )"#,
    )
    .bind(&order_ids)
    .fetch_one(&mut **tx)
    .await
    .map_err(failed)?;
    if invoiced {
        return Err(err(
            StatusCode::CONFLICT,
            "The lead's order already has invoices; settle or cancel the order in the order card before closing the lead",
        ));
    }

    let mut withdrawn = Vec::with_capacity(order_ids.len());
    for order_id in order_ids {
        let cancellation = cancel_order_in_tx(tx, order_id, actor_id, reason).await?;
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "cancel_order",
                Some(actor_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "from_status": cancellation.previous_status,
                    "status": "cancelled",
                    "phase": cancellation.phase,
                    "reason": reason,
                    "source_lead_id": lead_id,
                    "lead_reason": lead_reason,
                    "cancelled_service_ids": cancellation.cancelled_service_ids,
                    "cancelled_appointment_ids": cancellation.cancelled_appointment_ids,
                    "closed_quote_ids": cancellation
                        .closed_quotes
                        .iter()
                        .map(|quote| quote.id)
                        .collect::<Vec<_>>(),
                    "rejected_amendment_ids": cancellation.rejected_amendment_ids,
                }),
            ),
        )
        .await
        .map_err(failed)?;
        for quote in &cancellation.closed_quotes {
            audit::write_in_transaction(
                tx,
                &audit::domain_event(
                    "close_quote_for_cancelled_order",
                    Some(actor_id),
                    "quote",
                    Some(quote.id),
                    serde_json::json!({
                        "quote_number": quote.quote_number,
                        "previous_status": quote.previous_status,
                        "status": "rejected",
                        "order_id": order_id,
                        "source_lead_id": lead_id,
                    }),
                ),
            )
            .await
            .map_err(failed)?;
        }
        withdrawn.push(WithdrawnLeadOrder {
            order_id,
            reason,
            cancellation,
        });
    }
    Ok(withdrawn)
}

/// Realtime events for lead orders withdrawn by a committed failed-lead
/// transaction.
pub(crate) async fn publish_withdrawn_lead_orders(
    state: &AppState,
    actor_id: Uuid,
    withdrawn: &[WithdrawnLeadOrder],
) {
    for order in withdrawn {
        for quote in &order.cancellation.closed_quotes {
            crate::realtime::publish_quote_event(
                state,
                Some(actor_id),
                "quote.status_changed",
                quote.id,
                serde_json::json!({
                    "status": "rejected",
                    "previous_status": quote.previous_status,
                    "order_id": order.order_id,
                    "reason": "order_cancelled",
                }),
            )
            .await;
        }
        crate::realtime::publish_order_event(
            state,
            Some(actor_id),
            "order.status_changed",
            order.order_id,
            serde_json::json!({
                "from_status": order.cancellation.previous_status,
                "status": "cancelled",
                "phase": order.cancellation.phase,
                "note": order.reason,
            }),
        )
        .await;
        crate::routes::appointments::publish_cancelled_order_appointments(
            state,
            actor_id,
            order.order_id,
            &order.cancellation.cancelled_appointment_ids,
            "order_cancelled",
        )
        .await;
    }
}

/// Reopens, when an archived lead returns to work, the preparation orders its
/// archiving withdrew ([`LEAD_ARCHIVED_CANCELLATION_REASON`]), together with
/// the planned services that withdrawal cancelled. Quotes it closed stay
/// closed: the restored intake confirms its quote again. Audited in the same
/// transaction as the lead's status change; returns the reopened order ids.
pub(crate) async fn reopen_withdrawn_lead_orders_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<Uuid>, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %lead_id, "reopen lead orders");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reopen the lead's order",
        )
    };
    let orders = sqlx::query(
        r#"SELECT id, cancelled_at, cancelled_by
           FROM orders
           WHERE source_lead_id = $1
             AND status = 'cancelled'
             AND cancellation_reason = $2
             AND (patient_id IS NULL OR intake_state = 'draft')
           ORDER BY created_at, id
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .bind(LEAD_ARCHIVED_CANCELLATION_REASON)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;

    let mut reopened = Vec::with_capacity(orders.len());
    for order in orders {
        let order_id: Uuid = order.try_get("id").map_err(failed)?;
        let cancelled_at: Option<chrono::DateTime<chrono::Utc>> =
            order.try_get("cancelled_at").map_err(failed)?;
        // The withdrawal cancelled the planned services in its own
        // transaction, so they share the order's cancellation time and reason.
        let restored_service_ids: Vec<Uuid> = sqlx::query_scalar(
            r#"UPDATE order_leistungen
               SET status = 'planned',
                   cancelled_at = NULL,
                   cancelled_by = NULL,
                   cancellation_reason = NULL
               WHERE order_id = $1
                 AND status = 'cancelled'
                 AND cancellation_reason = $2
                 AND cancelled_at IS NOT DISTINCT FROM $3
               RETURNING id"#,
        )
        .bind(order_id)
        .bind(LEAD_ARCHIVED_CANCELLATION_REASON)
        .bind(cancelled_at)
        .fetch_all(&mut **tx)
        .await
        .map_err(failed)?;
        sqlx::query(
            r#"UPDATE orders
               SET status = 'active',
                   cancelled_at = NULL,
                   cancelled_by = NULL,
                   cancellation_reason = NULL,
                   total_estimated = COALESCE(order_service_total_gross(id), total_estimated)
               WHERE id = $1"#,
        )
        .bind(order_id)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "reopen_lead_order",
                Some(actor_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "from_status": "cancelled",
                    "status": "active",
                    "source_lead_id": lead_id,
                    "previous_reason": LEAD_ARCHIVED_CANCELLATION_REASON,
                    "previous_cancelled_at": cancelled_at,
                    "previous_cancelled_by": order
                        .try_get::<Option<Uuid>, _>("cancelled_by")
                        .unwrap_or_default(),
                    "restored_service_ids": restored_service_ids,
                }),
            ),
        )
        .await
        .map_err(failed)?;
        reopened.push(order_id);
    }
    Ok(reopened)
}

/// What cancelling the order would do, without changing anything: the
/// cancellation runs in a transaction that is rolled back.
async fn preview_order_cancellation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEdit) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, %order_id, "begin order cancellation preview");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to preview order cancellation",
            );
        }
    };
    let result = cancel_order_in_tx(&mut tx, order_id, auth.user_id, "Vorschau").await;
    if let Err(error) = tx.rollback().await {
        tracing::error!(error = %error, %order_id, "roll back order cancellation preview");
    }
    match result {
        Ok(cancellation) => Json(cancellation.summary_json(None)).into_response(),
        Err(response) => response,
    }
}

async fn update_phase(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<PhaseRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    match body.phase.as_str() {
        "discovery" => {}
        "intake" => {}
        "execution" => {}
        "closure" => {}
        "followup" => {}
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid phase"),
    }

    let order_context = match sqlx::query(
        r#"SELECT COALESCE(o.patient_id, l.converted_patient_id) AS patient_id,
                  o.phase, o.status, o.created_at
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "load order lifecycle context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let patient_id = order_context
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let Some(patient_id) = patient_id else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order must be linked to a patient before changing its lifecycle phase",
        );
    };
    let current_phase: String = order_context.try_get("phase").unwrap_or_default();
    let current_status: String = order_context.try_get("status").unwrap_or_default();
    if current_status != "active" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!(
                "Order status must be active before changing phase (currently {current_status})"
            ),
        );
    }
    let created_at: chrono::DateTime<chrono::Utc> = order_context
        .try_get("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let phase_note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    if current_phase == body.phase {
        return Json(serde_json::json!({"ok": true})).into_response();
    }

    match next_order_phase(&current_phase) {
        Some(next_phase) if next_phase == body.phase => {}
        Some(next_phase) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!("Only the next lifecycle phase is allowed: {next_phase}"),
            );
        }
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order already reached the final lifecycle phase",
            );
        }
    }

    let readiness = match load_order_process_readiness(&state, order_id, Some(patient_id)).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let lifecycle_gate =
        match load_order_transition_gate(&state, order_id, &current_phase, &readiness).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    if lifecycle_gate.blocked {
        return lifecycle_gate_err(&body.phase, &lifecycle_gate.reasons);
    }

    // The phase, its history entry and audit row commit together; lock the
    // order row and re-verify gates inside the transaction so concurrent
    // changes cannot slip through.
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "begin order phase change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let locked = match sqlx::query(
        r#"SELECT COALESCE(o.patient_id, l.converted_patient_id) AS patient_id,
                  o.phase, o.status
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1
           FOR NO KEY UPDATE OF o"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "lock order for phase change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let locked_phase: String = locked.try_get("phase").unwrap_or_default();
    let locked_status: String = locked.try_get("status").unwrap_or_default();
    if locked_phase != current_phase || locked_status != "active" {
        return err(
            StatusCode::CONFLICT,
            "The order changed meanwhile; reload the order and try again",
        );
    }
    let Some(locked_patient_id) = locked
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order must be linked to a patient before changing its lifecycle phase",
        );
    };
    let readiness =
        match load_order_process_readiness(&state, order_id, Some(locked_patient_id)).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let lifecycle_gate =
        match load_order_transition_gate(&state, order_id, &locked_phase, &readiness).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    if lifecycle_gate.blocked {
        return lifecycle_gate_err(&body.phase, &lifecycle_gate.reasons);
    }
    let phase_update = sqlx::query(
        "UPDATE orders SET phase = $2 WHERE id = $1 AND phase = $3 AND status = 'active'",
    )
    .bind(order_id)
    .bind(&body.phase)
    .bind(&current_phase)
    .execute(&mut *tx)
    .await;
    if let Ok(result) = &phase_update
        && result.rows_affected() > 0
    {
        if let Err(e) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "update_phase",
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "phase": body.phase.clone(),
                    "from_phase": current_phase.clone(),
                    "note": phase_note.clone(),
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %e, order_id = %order_id, "audit order phase change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(resp) = crate::routes::workflow_lifecycle::record_event_tx(
            &mut tx,
            crate::routes::workflow_lifecycle::RecordEvent {
                entity_type: "order",
                entity_id: order_id,
                from_stage: Some(current_phase.as_str()),
                to_stage: &body.phase,
                transition_kind: "phase_change",
                changed_by: Some(auth.user_id),
                note: phase_note.as_deref(),
                metadata: serde_json::json!({
                    "from_phase": current_phase.clone(),
                    "to_phase": body.phase.clone(),
                    "created_at": created_at.to_rfc3339(),
                }),
            },
        )
        .await
        {
            return resp;
        }
        if let Err(e) = tx.commit().await {
            tracing::error!(error = %e, order_id = %order_id, "commit order phase change");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    match phase_update {
        Ok(r) if r.rows_affected() > 0 => {
            if let Err(resp) = crate::routes::workflow_checklists::ensure_default_order_workflow(
                &state,
                order_id,
                Some(auth.user_id),
            )
            .await
            {
                return resp;
            }
            // The stage just left keeps no open checklist work behind it.
            if let Err(resp) = crate::routes::workflow_checklists::resolve_passed_phase_items(
                &state,
                order_id,
                &body.phase,
                auth.user_id,
            )
            .await
            {
                return resp;
            }
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.phase_changed",
                order_id,
                serde_json::json!({
                    "from_phase": current_phase,
                    "phase": body.phase,
                    "note": phase_note,
                }),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => err(
            StatusCode::CONFLICT,
            "The order changed meanwhile; reload the order and try again",
        ),
        Err(e) => {
            tracing::error!(error = %e, "update phase");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn update_process_gates(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderProcessGatesRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let package_coverage_status = body
        .package_coverage_status
        .map(|value| value.to_lowercase());

    if package_coverage_status.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No process gate changes supplied",
        );
    }
    if package_coverage_status.is_some() && !matches!(auth.role, Role::PatientManager | Role::Ceo) {
        return err(
            StatusCode::FORBIDDEN,
            "Only patient managers or CEO may decide package coverage",
        );
    }

    if let Some(ref value) = package_coverage_status
        && !is_valid_package_coverage_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid package_coverage_status",
        );
    }

    let patient_id = match ensure_order_access(&state, &auth, order_id, "Order not found").await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE orders
           SET package_coverage_status = COALESCE($2, package_coverage_status),
               package_coverage_note = CASE WHEN $2 IS NOT NULL THEN $3 ELSE package_coverage_note END,
               package_coverage_decided_by = CASE WHEN $2 IS NOT NULL THEN $4 ELSE package_coverage_decided_by END,
               package_coverage_decided_at = CASE WHEN $2 IS NOT NULL THEN now() ELSE package_coverage_decided_at END
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(package_coverage_status.clone())
    .bind(body.package_coverage_note.clone())
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let realtime_payload = serde_json::json!({
                "package_coverage_status": package_coverage_status,
                "package_coverage_note": body.package_coverage_note,
            });
            state.audit_sender.try_send(audit::domain_event(
                "update_order_process_gates",
                Some(auth.user_id),
                "order",
                Some(order_id),
                realtime_payload.clone(),
            ));
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.process_gates_updated",
                order_id,
                realtime_payload,
            )
            .await;

            match load_order_process_readiness(&state, order_id, Some(patient_id)).await {
                Ok(readiness) => Json(readiness.payload).into_response(),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update process gates");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order process gates",
            )
        }
    }
}

async fn update_debt_management(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderDebtManagementRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    if body.status.is_none()
        && body.note.is_none()
        && body.owner_user_id.is_none()
        && body.next_review_at.is_none()
        && body.last_contact_at.is_none()
        && body.resolution_note.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No debt-management changes supplied",
        );
    }

    let status = body
        .status
        .as_ref()
        .map(|value| value.trim().to_lowercase());
    if let Some(ref value) = status
        && !crate::routes::debt_management::is_valid_debt_management_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid debt-management status",
        );
    }

    let note_supplied = body.note.is_some();
    let owner_user_id_supplied = body.owner_user_id.is_some();
    let owner_user_id = body.owner_user_id.flatten();
    let resolution_note_supplied = body.resolution_note.is_some();
    let next_review_supplied = body.next_review_at.is_some();
    let last_contact_supplied = body.last_contact_at.is_some();
    let next_review_at = match parse_optional_datetime(
        body.next_review_at
            .as_ref()
            .and_then(|value| value.as_deref()),
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let last_contact_at = match parse_optional_datetime(
        body.last_contact_at
            .as_ref()
            .and_then(|value| value.as_deref()),
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let note = body
        .note
        .as_ref()
        .and_then(|value| value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let resolution_note = body
        .resolution_note
        .as_ref()
        .and_then(|value| value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    if let Some(owner_user_id) = owner_user_id {
        let exists = match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)",
        )
        .bind(owner_user_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, user_id = %owner_user_id, "validate debt owner");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update debt-management state",
                );
            }
        };
        if !exists {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Debt owner not found");
        }
    }

    let patient_id = match ensure_order_access(&state, &auth, order_id, "Order not found").await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
        Err(resp) => return resp,
    };
    if let Err(resp) =
        crate::routes::debt_management::ensure_order_debt_management_state(&state, order_id).await
    {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE order_debt_management
           SET status = COALESCE($2, status),
               note = CASE WHEN $3::bool THEN $4 ELSE note END,
               owner_user_id = CASE WHEN $13::bool THEN $5 ELSE owner_user_id END,
               next_review_at = CASE WHEN $6::bool THEN $7 ELSE next_review_at END,
               last_contact_at = CASE WHEN $8::bool THEN $9 ELSE last_contact_at END,
               resolution_note = CASE WHEN $10::bool THEN $11 ELSE resolution_note END,
               resolved_at = CASE
                   WHEN $2 = 'cleared' THEN now()
                   WHEN $2 IS NOT NULL THEN NULL
                   ELSE resolved_at
               END,
               resolved_by = CASE
                   WHEN $2 = 'cleared' THEN $12
                   WHEN $2 IS NOT NULL THEN NULL
                   ELSE resolved_by
               END
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .bind(status.clone())
    .bind(note_supplied)
    .bind(note.clone())
    .bind(owner_user_id)
    .bind(next_review_supplied)
    .bind(next_review_at)
    .bind(last_contact_supplied)
    .bind(last_contact_at)
    .bind(resolution_note_supplied)
    .bind(resolution_note.clone())
    .bind(auth.user_id)
    .bind(owner_user_id_supplied)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let realtime_payload = serde_json::json!({
                "status": status,
                "note": note,
                "owner_user_id": owner_user_id,
                "next_review_at": next_review_at.map(|value| value.to_rfc3339()),
                "last_contact_at": last_contact_at.map(|value| value.to_rfc3339()),
                "resolution_note": resolution_note,
            });
            state.audit_sender.try_send(audit::domain_event(
                "update_order_debt_management",
                Some(auth.user_id),
                "order",
                Some(order_id),
                realtime_payload.clone(),
            ));
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.debt_management_updated",
                order_id,
                realtime_payload,
            )
            .await;

            match load_order_process_readiness(&state, order_id, Some(patient_id)).await {
                Ok(readiness) => Json(readiness.payload).into_response(),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update debt-management");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update debt-management state",
            )
        }
    }
}

async fn update_planning_preparation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderPlanningPreparationRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    if body.treatment_plan_status.is_none()
        && body.treatment_plan_note.is_none()
        && body.medical_required.is_none()
        && body.non_medical_required.is_none()
        && body.interpreter_required.is_none()
        && body.preparation_documents_status.is_none()
        && body.interpreter_briefing_status.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No planning/preparation changes supplied",
        );
    }

    let treatment_plan_status = body.treatment_plan_status.map(|value| value.to_lowercase());
    let preparation_documents_status = body
        .preparation_documents_status
        .map(|value| value.to_lowercase());
    let interpreter_briefing_status = body
        .interpreter_briefing_status
        .map(|value| value.to_lowercase());

    if let Some(ref value) = treatment_plan_status
        && !is_valid_treatment_plan_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid treatment_plan_status",
        );
    }
    if let Some(ref value) = preparation_documents_status
        && !is_valid_preparation_documents_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid preparation_documents_status",
        );
    }
    if let Some(ref value) = interpreter_briefing_status
        && !is_valid_interpreter_briefing_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid interpreter_briefing_status",
        );
    }

    if let Err(resp) = ensure_order_planning_preparation_state(&state, order_id).await {
        return resp;
    }

    let current = match sqlx::query(
        r#"SELECT non_medical_required, interpreter_required,
                  treatment_plan_status, preparation_documents_status, interpreter_briefing_status
           FROM order_planning_preparation
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "load planning state before update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order planning/preparation",
            );
        }
    };

    let effective_interpreter_required = body
        .interpreter_required
        .unwrap_or_else(|| current.try_get("interpreter_required").unwrap_or(false));
    let current_briefing_status: String = current
        .try_get("interpreter_briefing_status")
        .unwrap_or_else(|_| "pending".to_string());
    let effective_interpreter_briefing_status = resolve_interpreter_briefing_status(
        effective_interpreter_required,
        interpreter_briefing_status.as_deref(),
        &current_briefing_status,
    );

    match sqlx::query(
        r#"UPDATE order_planning_preparation
           SET treatment_plan_status = COALESCE($2, treatment_plan_status),
               -- Only a real change of the status moves its actor and time
               -- (a repeated click keeps the first one).
               treatment_plan_status_updated_at = CASE
                    WHEN $2 IS NOT NULL AND $2 IS DISTINCT FROM treatment_plan_status THEN now()
                    ELSE treatment_plan_status_updated_at
               END,
               treatment_plan_status_updated_by = CASE
                    WHEN $2 IS NOT NULL AND $2 IS DISTINCT FROM treatment_plan_status THEN $8
                    ELSE treatment_plan_status_updated_by
               END,
               treatment_plan_note = CASE WHEN $3::text IS NOT NULL THEN $3 ELSE treatment_plan_note END,
               medical_required = COALESCE($9, medical_required),
               non_medical_required = COALESCE($4, non_medical_required),
               interpreter_required = COALESCE($5, interpreter_required),
               preparation_documents_status = COALESCE($6, preparation_documents_status),
               interpreter_briefing_status = $7,
               plan_finalized_at = CASE
                    WHEN $2 = 'finalized' THEN COALESCE(plan_finalized_at, now())
                    WHEN $2 IS NOT NULL AND $2 <> 'finalized' THEN NULL
                    ELSE plan_finalized_at
               END,
               plan_finalized_by = CASE
                    WHEN $2 = 'finalized' THEN COALESCE(plan_finalized_by, $8)
                    WHEN $2 IS NOT NULL AND $2 <> 'finalized' THEN NULL
                    ELSE plan_finalized_by
               END,
               preparation_documents_sent_at = CASE
                    WHEN $6 = 'sent' THEN COALESCE(preparation_documents_sent_at, now())
                    WHEN $6 IS NOT NULL AND $6 <> 'sent' THEN NULL
                    ELSE preparation_documents_sent_at
               END,
               preparation_documents_sent_by = CASE
                    WHEN $6 = 'sent' THEN COALESCE(preparation_documents_sent_by, $8)
                    WHEN $6 IS NOT NULL AND $6 <> 'sent' THEN NULL
                    ELSE preparation_documents_sent_by
               END,
               interpreter_briefed_at = CASE
                    WHEN $7 = 'completed' THEN COALESCE(interpreter_briefed_at, now())
                    WHEN $7 <> 'completed' THEN NULL
                    ELSE interpreter_briefed_at
               END,
               interpreter_briefed_by = CASE
                    WHEN $7 = 'completed' THEN COALESCE(interpreter_briefed_by, $8)
                    WHEN $7 <> 'completed' THEN NULL
                    ELSE interpreter_briefed_by
               END
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .bind(treatment_plan_status.clone())
    .bind(body.treatment_plan_note.clone())
    .bind(body.non_medical_required)
    .bind(body.interpreter_required)
    .bind(preparation_documents_status.clone())
    .bind(effective_interpreter_briefing_status.clone())
    .bind(auth.user_id)
    .bind(body.medical_required)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let realtime_payload = serde_json::json!({
                "treatment_plan_status": treatment_plan_status,
                "treatment_plan_note": body.treatment_plan_note,
                "medical_required": body.medical_required,
                "non_medical_required": body.non_medical_required,
                "interpreter_required": body.interpreter_required,
                "preparation_documents_status": preparation_documents_status,
                "interpreter_briefing_status": effective_interpreter_briefing_status,
            });
            state.audit_sender.try_send(audit::domain_event(
                "update_order_planning_preparation",
                Some(auth.user_id),
                "order",
                Some(order_id),
                realtime_payload.clone(),
            ));
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.planning_preparation_updated",
                order_id,
                realtime_payload,
            )
            .await;

            match load_order_planning_readiness(&state, order_id).await {
                Ok(readiness) => Json(readiness.payload).into_response(),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update planning/preparation");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order planning/preparation",
            )
        }
    }
}

async fn update_execution_flow(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderExecutionFlowRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    if body.arrival_status.is_none()
        && body.medical_execution_status.is_none()
        && body.non_medical_execution_status.is_none()
        && body.interpreter_service_status.is_none()
        && body.issue_status.is_none()
        && body.deviation_note.is_none()
        && body.execution_summary.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No execution-flow changes supplied",
        );
    }

    let arrival_status = body.arrival_status.map(|value| value.to_lowercase());
    let medical_execution_status = body
        .medical_execution_status
        .map(|value| value.to_lowercase());
    let non_medical_execution_status = body
        .non_medical_execution_status
        .map(|value| value.to_lowercase());
    let interpreter_service_status = body
        .interpreter_service_status
        .map(|value| value.to_lowercase());
    let issue_status = body.issue_status.map(|value| value.to_lowercase());
    let deviation_note_supplied = body.deviation_note.is_some();
    let deviation_note = normalize_optional_text(body.deviation_note.flatten());
    let execution_summary_supplied = body.execution_summary.is_some();
    let execution_summary = normalize_optional_text(body.execution_summary.flatten());

    if let Some(ref value) = arrival_status
        && !is_valid_execution_arrival_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid arrival_status");
    }
    if let Some(ref value) = medical_execution_status
        && !is_valid_execution_step_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid medical_execution_status",
        );
    }
    if let Some(ref value) = non_medical_execution_status
        && !is_valid_execution_step_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid non_medical_execution_status",
        );
    }
    if let Some(ref value) = interpreter_service_status
        && !is_valid_execution_step_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid interpreter_service_status",
        );
    }
    if let Some(ref value) = issue_status
        && !is_valid_execution_issue_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid issue_status");
    }

    if let Err(resp) = ensure_order_execution_flow_state(&state, order_id).await {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE order_execution_flows
           SET arrival_status = COALESCE($2, arrival_status),
               medical_execution_status = COALESCE($3, medical_execution_status),
               non_medical_execution_status = COALESCE($4, non_medical_execution_status),
               interpreter_service_status = COALESCE($5, interpreter_service_status),
               issue_status = COALESCE($6, issue_status),
               deviation_note = CASE WHEN $7::bool THEN $8 ELSE deviation_note END,
               execution_summary = CASE WHEN $9::bool THEN $10 ELSE execution_summary END,
               arrival_recorded_at = CASE
                   WHEN $2 = 'arrived' THEN COALESCE(arrival_recorded_at, now())
                   WHEN $2 IS NOT NULL AND $2 <> 'arrived' THEN NULL
                   ELSE arrival_recorded_at
               END,
               arrival_recorded_by = CASE
                   WHEN $2 = 'arrived' THEN COALESCE(arrival_recorded_by, $11)
                   WHEN $2 IS NOT NULL AND $2 <> 'arrived' THEN NULL
                   ELSE arrival_recorded_by
               END,
               medical_completed_at = CASE
                   WHEN $3 = 'completed' THEN COALESCE(medical_completed_at, now())
                   WHEN $3 IS NOT NULL AND $3 <> 'completed' THEN NULL
                   ELSE medical_completed_at
               END,
               medical_completed_by = CASE
                   WHEN $3 = 'completed' THEN COALESCE(medical_completed_by, $11)
                   WHEN $3 IS NOT NULL AND $3 <> 'completed' THEN NULL
                   ELSE medical_completed_by
               END,
               non_medical_completed_at = CASE
                   WHEN $4 = 'completed' THEN COALESCE(non_medical_completed_at, now())
                   WHEN $4 IS NOT NULL AND $4 <> 'completed' THEN NULL
                   ELSE non_medical_completed_at
               END,
               non_medical_completed_by = CASE
                   WHEN $4 = 'completed' THEN COALESCE(non_medical_completed_by, $11)
                   WHEN $4 IS NOT NULL AND $4 <> 'completed' THEN NULL
                   ELSE non_medical_completed_by
               END,
               interpreter_completed_at = CASE
                   WHEN $5 = 'completed' THEN COALESCE(interpreter_completed_at, now())
                   WHEN $5 IS NOT NULL AND $5 <> 'completed' THEN NULL
                   ELSE interpreter_completed_at
               END,
               interpreter_completed_by = CASE
                   WHEN $5 = 'completed' THEN COALESCE(interpreter_completed_by, $11)
                   WHEN $5 IS NOT NULL AND $5 <> 'completed' THEN NULL
                   ELSE interpreter_completed_by
               END,
               issues_resolved_at = CASE
                   WHEN $6 = 'resolved' THEN COALESCE(issues_resolved_at, now())
                   WHEN $6 IS NOT NULL AND $6 <> 'resolved' THEN NULL
                   ELSE issues_resolved_at
               END,
               issues_resolved_by = CASE
                   WHEN $6 = 'resolved' THEN COALESCE(issues_resolved_by, $11)
                   WHEN $6 IS NOT NULL AND $6 <> 'resolved' THEN NULL
                   ELSE issues_resolved_by
               END
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .bind(arrival_status.clone())
    .bind(medical_execution_status.clone())
    .bind(non_medical_execution_status.clone())
    .bind(interpreter_service_status.clone())
    .bind(issue_status.clone())
    .bind(deviation_note_supplied)
    .bind(deviation_note.clone())
    .bind(execution_summary_supplied)
    .bind(execution_summary.clone())
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            let realtime_payload = serde_json::json!({
                "arrival_status": arrival_status,
                "medical_execution_status": medical_execution_status,
                "non_medical_execution_status": non_medical_execution_status,
                "interpreter_service_status": interpreter_service_status,
                "issue_status": issue_status,
                "deviation_note": deviation_note,
                "execution_summary": execution_summary,
            });
            state.audit_sender.try_send(audit::domain_event(
                "update_order_execution_flow",
                Some(auth.user_id),
                "order",
                Some(order_id),
                realtime_payload.clone(),
            ));
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.execution_flow_updated",
                order_id,
                realtime_payload,
            )
            .await;

            match load_order_execution_readiness(&state, order_id).await {
                Ok(readiness) => Json(readiness.payload).into_response(),
                Err(resp) => resp,
            }
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update execution flow");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order execution flow",
            )
        }
    }
}

async fn update_followup_flow(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderFollowupFlowRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    if body.doctor_followup_status.is_none()
        && body.followup_1w_status.is_none()
        && body.followup_1m_status.is_none()
        && body.followup_6m_status.is_none()
        && body.followup_1w_date.is_none()
        && body.followup_1m_date.is_none()
        && body.followup_6m_date.is_none()
        && body.package_end_date.is_none()
        && body.package_end_status.is_none()
        && body.results_handoff_status.is_none()
        && body.followup_summary.is_none()
        && body.cancel_open_visits_for.is_empty()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "No follow-up changes supplied",
        );
    }

    let doctor_followup_status = body
        .doctor_followup_status
        .map(|value| value.to_lowercase());
    let followup_1w_status = body.followup_1w_status.map(|value| value.to_lowercase());
    let followup_1m_status = body.followup_1m_status.map(|value| value.to_lowercase());
    let followup_6m_status = body.followup_6m_status.map(|value| value.to_lowercase());
    let package_end_status = body.package_end_status.map(|value| value.to_lowercase());
    let results_handoff_status = body
        .results_handoff_status
        .map(|value| value.to_lowercase());
    let followup_summary_supplied = body.followup_summary.is_some();
    let followup_summary = normalize_optional_text(body.followup_summary.flatten());

    if let Some(ref value) = doctor_followup_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid doctor_followup_status",
        );
    }
    if let Some(ref value) = followup_1w_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid followup_1w_status",
        );
    }
    if let Some(ref value) = followup_1m_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid followup_1m_status",
        );
    }
    if let Some(ref value) = followup_6m_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid followup_6m_status",
        );
    }
    if let Some(ref value) = package_end_status
        && !is_valid_followup_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid package_end_status",
        );
    }
    if let Some(ref value) = results_handoff_status
        && !is_valid_results_handoff_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid results_handoff_status",
        );
    }

    let package_end_date_supplied = body.package_end_date.is_some();
    let package_end_date = match body
        .package_end_date
        .as_ref()
        .and_then(|value| value.as_deref())
    {
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => match chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d") {
            Ok(value) => Some(value),
            Err(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid package_end_date (YYYY-MM-DD)",
                );
            }
        },
        None => None,
    };

    let followup_1w_date = match parse_optional_date_update(
        body.followup_1w_date.as_ref().map(|v| v.as_deref()),
        "followup_1w_date",
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let followup_1m_date = match parse_optional_date_update(
        body.followup_1m_date.as_ref().map(|v| v.as_deref()),
        "followup_1m_date",
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let followup_6m_date = match parse_optional_date_update(
        body.followup_6m_date.as_ref().map(|v| v.as_deref()),
        "followup_6m_date",
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut cancel_milestones: Vec<&'static str> = Vec::new();
    for requested in &body.cancel_open_visits_for {
        let requested = requested.trim().to_lowercase();
        let Some(spec) = FOLLOWUP_MILESTONE_SPECS
            .iter()
            .find(|spec| spec.key == requested)
        else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid cancel_open_visits_for milestone",
            );
        };
        if !cancel_milestones.contains(&spec.key) {
            cancel_milestones.push(spec.key);
        }
    }

    if let Err(resp) = ensure_order_followup_flow_state(&state, order_id).await {
        return resp;
    }

    let failed = |error: sqlx::Error, context: &'static str| {
        tracing::error!(error = %error, order_id = %order_id, "{context}");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update order follow-up flow",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return failed(error, "begin follow-up flow update"),
    };
    let current = match sqlx::query(
        r#"SELECT doctor_followup_status, followup_1w_status, followup_1m_status,
                  followup_6m_status, package_end_status,
                  followup_1w_date, followup_1m_date, followup_6m_date
           FROM order_followup_flows
           WHERE order_id = $1
           FOR UPDATE"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "lock follow-up flow"),
    };
    let visits = match load_followup_visits(&mut *tx, order_id).await {
        Ok(value) => value,
        Err(error) => return failed(error, "load follow-up visits"),
    };

    // A milestone becomes completed only after its visits (or, without a
    // visit, its planned date); its visits are cancelled only together with
    // marking it not required.
    let today = crate::app_time::today();
    let mut cancel_visit_ids = Vec::new();
    for spec in &FOLLOWUP_MILESTONE_SPECS {
        let (requested_status, requested_date) = match spec.key {
            "doctor" => (doctor_followup_status.as_deref(), None),
            "post_1w" => (followup_1w_status.as_deref(), followup_1w_date),
            "post_1m" => (followup_1m_status.as_deref(), followup_1m_date),
            "post_6m" => (followup_6m_status.as_deref(), followup_6m_date),
            _ => (package_end_status.as_deref(), None),
        };
        let stored_status: String = current.try_get(spec.status_column).unwrap_or_default();
        let stored_date: Option<chrono::NaiveDate> = spec
            .date_column
            .and_then(|column| current.try_get::<Option<chrono::NaiveDate>, _>(column).ok())
            .flatten();
        let status = requested_status.unwrap_or(stored_status.as_str());
        let planned_date = requested_date.unwrap_or(stored_date);
        // Clearing the date does not lift it: a contact planned for later is
        // completed early only by recording the day it took place.
        let due_date = requested_date.flatten().or(stored_date);

        if status == "completed"
            && (stored_status != "completed" || planned_date != stored_date)
            && let Some(block) = followup_completion_block(&visits, spec.key, due_date, today)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({
                    "error": StatusCode::UNPROCESSABLE_ENTITY
                        .canonical_reason()
                        .unwrap_or("error"),
                    "message": block.reason(spec.label),
                    "details": block.details(spec.key),
                })),
            )
                .into_response();
        }

        if cancel_milestones.contains(&spec.key) {
            if status != "not_required" {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Follow-up visits are cancelled only together with marking their milestone not required",
                );
            }
            cancel_visit_ids.extend(
                followup_milestone_visits(&visits, spec.key)
                    .filter(|visit| visit.is_open())
                    .map(|visit| visit.id),
            );
        }
    }

    match sqlx::query(
        r#"UPDATE order_followup_flows
           SET doctor_followup_status = COALESCE($2, doctor_followup_status),
               followup_1w_status = COALESCE($3, followup_1w_status),
               followup_1m_status = COALESCE($4, followup_1m_status),
               followup_6m_status = COALESCE($5, followup_6m_status),
               package_end_date = CASE WHEN $6::bool THEN $7 ELSE package_end_date END,
               package_end_status = COALESCE($8, package_end_status),
               results_handoff_status = COALESCE($9, results_handoff_status),
               followup_summary = CASE WHEN $10::bool THEN $11 ELSE followup_summary END,
               followup_1w_date = CASE WHEN $12::bool THEN $13 ELSE followup_1w_date END,
               followup_1m_date = CASE WHEN $14::bool THEN $15 ELSE followup_1m_date END,
               followup_6m_date = CASE WHEN $16::bool THEN $17 ELSE followup_6m_date END
           WHERE order_id = $1"#,
    )
    .bind(order_id)
    .bind(doctor_followup_status.clone())
    .bind(followup_1w_status.clone())
    .bind(followup_1m_status.clone())
    .bind(followup_6m_status.clone())
    .bind(package_end_date_supplied)
    .bind(package_end_date)
    .bind(package_end_status.clone())
    .bind(results_handoff_status.clone())
    .bind(followup_summary_supplied)
    .bind(followup_summary.clone())
    .bind(followup_1w_date.is_some())
    .bind(followup_1w_date.flatten())
    .bind(followup_1m_date.is_some())
    .bind(followup_1m_date.flatten())
    .bind(followup_6m_date.is_some())
    .bind(followup_6m_date.flatten())
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return failed(error, "update follow-up flow"),
    }

    let cancelled_appointment_ids =
        match crate::routes::appointments::cancel_open_appointments_in_tx(
            &mut tx,
            &cancel_visit_ids,
            auth.user_id,
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    if let Err(error) = tx.commit().await {
        return failed(error, "commit follow-up flow update");
    }

    let realtime_payload = serde_json::json!({
        "doctor_followup_status": doctor_followup_status,
        "followup_1w_status": followup_1w_status,
        "followup_1m_status": followup_1m_status,
        "followup_6m_status": followup_6m_status,
        "followup_1w_date": followup_1w_date.map(|value| value.map(|date| date.to_string())),
        "followup_1m_date": followup_1m_date.map(|value| value.map(|date| date.to_string())),
        "followup_6m_date": followup_6m_date.map(|value| value.map(|date| date.to_string())),
        "package_end_date": package_end_date.map(|value| value.to_string()),
        "package_end_status": package_end_status,
        "results_handoff_status": results_handoff_status,
        "followup_summary": followup_summary,
        "cancelled_appointment_ids": cancelled_appointment_ids,
    });
    state.audit_sender.try_send(audit::domain_event(
        "update_order_followup_flow",
        Some(auth.user_id),
        "order",
        Some(order_id),
        realtime_payload.clone(),
    ));
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.followup_flow_updated",
        order_id,
        realtime_payload,
    )
    .await;
    crate::routes::appointments::publish_cancelled_order_appointments(
        &state,
        auth.user_id,
        order_id,
        &cancelled_appointment_ids,
        "followup_not_required",
    )
    .await;

    match load_order_followup_readiness(&state, order_id).await {
        Ok(readiness) => Json(readiness.payload).into_response(),
        Err(resp) => resp,
    }
}

async fn list_my_followup_milestones(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Patient]) {
        return e;
    }

    let patient_id = match crate::routes::me::resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let rows = match sqlx::query(
        r#"SELECT id, order_number, phase, status
           FROM orders
           WHERE patient_id = $1
             AND status <> 'cancelled'
             AND phase IN ('closure', 'followup')
             AND portal_item_visible(patient_id, 'order', id::text)
           ORDER BY updated_at DESC
           LIMIT 50"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list my follow-up milestones");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load follow-up milestones",
            );
        }
    };

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let order_id: Uuid = row.try_get("id").unwrap_or_default();
        // The patient's own view: follow-up visits not yet released to the
        // portal are neither counted nor dated (owner decision 2026-11-02).
        let followup = match load_order_followup_readiness_scoped(
            &state,
            order_id,
            FollowupVisitScope::ReleasedToPortal,
        )
        .await
        {
            Ok(value) => value.payload,
            Err(resp) => return resp,
        };
        let mut item = followup.as_object().cloned().unwrap_or_default();
        item.insert("order_id".to_string(), serde_json::json!(order_id));
        item.insert(
            "order_number".to_string(),
            serde_json::json!(row.try_get::<String, _>("order_number").unwrap_or_default()),
        );
        item.insert(
            "phase".to_string(),
            serde_json::json!(row.try_get::<String, _>("phase").unwrap_or_default()),
        );
        item.insert(
            "status".to_string(),
            serde_json::json!(row.try_get::<String, _>("status").unwrap_or_default()),
        );
        items.push(serde_json::Value::Object(item));
    }

    Json(items).into_response()
}

async fn load_external_invoice_allocation_workspace(
    state: &AppState,
    order_id: Uuid,
    external_invoice_id: Uuid,
) -> Result<Option<serde_json::Value>, sqlx::Error> {
    let Some(external) = sqlx::query(
        r#"SELECT external.id, external.patient_id, external.external_invoice_number,
                  external.currency, external.status, balances.patient_receivable_gross,
                  balances.allocated_receivable_gross,
                  balances.remaining_receivable_gross, balances.order_service_billed
           FROM external_invoices external
           JOIN external_invoice_receivable_balances balances
             ON balances.external_invoice_id = external.id
           WHERE external.id = $1 AND external.order_id = $2"#,
    )
    .bind(external_invoice_id)
    .bind(order_id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(None);
    };

    let patient_id = external
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_default();
    let currency = external
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let allocation_rows = sqlx::query(
        r#"SELECT allocation.id, allocation.patient_invoice_id,
                  allocation.amount_gross, allocation.created_at,
                  allocation.reversed_at, allocation.reversal_note,
                  invoice.invoice_number, invoice.invoice_type, invoice.status AS invoice_status,
                  creator.name AS created_by_name,
                  reverser.name AS reversed_by_name,
                  (allocation.reversed_at IS NULL
                   AND source_external.status <> 'cancelled'
                   AND invoice.status NOT IN ('draft', 'cancelled')) AS is_effective
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
           JOIN external_invoices source_external
             ON source_external.id = allocation.external_invoice_id
           LEFT JOIN users creator ON creator.id = allocation.created_by
           LEFT JOIN users reverser ON reverser.id = allocation.reversed_by
           WHERE allocation.external_invoice_id = $1
           ORDER BY allocation.created_at DESC, allocation.id DESC"#,
    )
    .bind(external_invoice_id)
    .fetch_all(&state.db)
    .await?;
    let allocations = allocation_rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "patient_invoice_id": row.try_get::<Uuid, _>("patient_invoice_id").unwrap_or_default(),
                "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
                "invoice_status": row.try_get::<String, _>("invoice_status").unwrap_or_default(),
                "amount_gross": row.try_get::<rust_decimal::Decimal, _>("amount_gross").unwrap_or(rust_decimal::Decimal::ZERO).to_string(),
                "is_effective": row.try_get::<bool, _>("is_effective").unwrap_or(false),
                "created_by_name": row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339(),
                "reversed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("reversed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "reversed_by_name": row.try_get::<Option<String>, _>("reversed_by_name").unwrap_or_default(),
                "reversal_note": row.try_get::<Option<String>, _>("reversal_note").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    let candidate_rows = sqlx::query(
        r#"SELECT invoice.id, invoice.invoice_number, invoice.invoice_type,
                  invoice.status, invoice.total_gross, invoice.credited_amount, invoice.paid_amount,
                  invoice.prepayment_applied_amount,
                  COALESCE(SUM(allocation.amount_gross) FILTER (
                      WHERE allocation.reversed_at IS NULL
                        AND linked_external.status <> 'cancelled'
                  ), 0) AS allocated_source_receivable
           FROM invoices invoice
           JOIN orders ON orders.id = invoice.order_id
           LEFT JOIN external_invoice_patient_invoice_allocations allocation
                  ON allocation.patient_invoice_id = invoice.id
           LEFT JOIN external_invoices linked_external
                  ON linked_external.id = allocation.external_invoice_id
           WHERE invoice.order_id = $1
             AND invoice.patient_id = $2
             AND orders.currency = $3
             AND invoice.invoice_type <> 'advance'
             AND invoice.status NOT IN ('draft', 'cancelled')
             -- Only an invoice that bills pass-through or clinic costs
             -- re-bills a supplier invoice (QA3 C S3-6): an interpreter-only
             -- interim is no target for a clinic's costs.
             AND EXISTS (
                 SELECT 1
                 FROM jsonb_array_elements(
                     CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                          THEN invoice.line_items ELSE '[]'::jsonb END
                 ) AS item(value)
                 LEFT JOIN order_leistungen billed
                        ON billed.id::text = item.value ->> 'source_order_leistung_id'
                 WHERE item.value ->> 'is_cost_passthrough' = 'true'
                    OR item.value ->> 'vat_category' = 'pass_through'
                    OR billed.is_cost_passthrough
                    OR (billed.provider_id IS NOT NULL
                        AND billed.planned_partner_cost_gross > 0)
             )
           GROUP BY invoice.id
           HAVING invoice.total_gross - invoice.credited_amount - COALESCE(SUM(allocation.amount_gross) FILTER (
                      WHERE allocation.reversed_at IS NULL
                        AND linked_external.status <> 'cancelled'
                  ), 0) > 0
           ORDER BY invoice.issued_at DESC, invoice.created_at DESC"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(&currency)
    .fetch_all(&state.db)
    .await?;
    let candidates = candidate_rows
        .into_iter()
        .map(|row| {
            let total = row
                .try_get::<rust_decimal::Decimal, _>("total_gross")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let paid = row
                .try_get::<rust_decimal::Decimal, _>("paid_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let credited = row
                .try_get::<rust_decimal::Decimal, _>("credited_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let prepayment = row
                .try_get::<rust_decimal::Decimal, _>("prepayment_applied_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let allocated = row
                .try_get::<rust_decimal::Decimal, _>("allocated_source_receivable")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "total_gross": total.to_string(),
                "credited_amount": credited.to_string(),
                "balance_due": (total - credited - paid - prepayment).max(rust_decimal::Decimal::ZERO).to_string(),
                "allocated_source_receivable": allocated.to_string(),
                "allocatable_capacity": (total - credited - allocated).max(rust_decimal::Decimal::ZERO).to_string(),
            })
        })
        .collect::<Vec<_>>();

    Ok(Some(serde_json::json!({
        "external_invoice_id": external_invoice_id,
        "external_invoice_number": external.try_get::<String, _>("external_invoice_number").unwrap_or_default(),
        "status": external.try_get::<String, _>("status").unwrap_or_default(),
        "currency": currency,
        "patient_receivable_gross": external.try_get::<rust_decimal::Decimal, _>("patient_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO).to_string(),
        "allocated_receivable_gross": external.try_get::<rust_decimal::Decimal, _>("allocated_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO).to_string(),
        "remaining_receivable_gross": external.try_get::<rust_decimal::Decimal, _>("remaining_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO).to_string(),
        "order_service_billed": external.try_get::<bool, _>("order_service_billed").unwrap_or(false),
        "allocations": allocations,
        "candidate_invoices": candidates,
    })))
}

async fn get_external_invoice_allocations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, external_invoice_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    // Read: also the CEO Assistant (QA D2-07); allocating stays PM/Billing.
    if let Err(response) = auth.require_capability(Capability::InvoicesView) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    match load_external_invoice_allocation_workspace(&state, order_id, external_invoice_id).await {
        Ok(Some(workspace)) => Json(workspace).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "External invoice not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %external_invoice_id, "load external invoice allocations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice allocations",
            )
        }
    }
}

async fn create_external_invoice_allocation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, external_invoice_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreateExternalInvoiceAllocationRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEconomics) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let amount = match rust_decimal::Decimal::from_str(body.amount_gross.trim()) {
        Ok(value) if value > rust_decimal::Decimal::ZERO => value.round_cents(),
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Positive allocation amount is required",
            );
        }
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, "begin external invoice allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    // Bounded by the stored payer-based receivable less what GMED absorbs
    // (active re-billing waivers). For a cost that a billed order service
    // covers, the link stays possible but changes no patient figure: the
    // receivable view counts neither the cost nor its links.
    let external = match sqlx::query(
        r#"SELECT patient_id, currency, status,
                  patient_receivable_gross - COALESCE((
                      SELECT SUM(waiver.amount_gross)
                      FROM external_invoice_rebilling_waivers waiver
                      WHERE waiver.external_invoice_id = external_invoices.id
                        AND waiver.reversed_at IS NULL
                  ), 0) AS patient_receivable_gross
           FROM external_invoices
           WHERE id = $1 AND order_id = $2
           FOR UPDATE"#,
    )
    .bind(external_invoice_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "External invoice not found"),
        Err(error) => {
            tracing::error!(error = %error, "lock external invoice allocation source");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    let external_status = external.try_get::<String, _>("status").unwrap_or_default();
    let patient_receivable = external
        .try_get::<rust_decimal::Decimal, _>("patient_receivable_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let patient_id = external
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_default();
    let currency = external
        .try_get::<String, _>("currency")
        .unwrap_or_default();

    let existing_request = match sqlx::query(
        r#"SELECT id, patient_invoice_id, amount_gross
           FROM external_invoice_patient_invoice_allocations
           WHERE external_invoice_id = $1 AND request_id = $2"#,
    )
    .bind(external_invoice_id)
    .bind(body.request_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, request_id = %body.request_id, "load external allocation idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    if let Some(existing) = existing_request {
        let allocation_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        let same_request = existing
            .try_get::<Uuid, _>("patient_invoice_id")
            .map(|value| value == body.patient_invoice_id)
            .unwrap_or(false)
            && existing
                .try_get::<rust_decimal::Decimal, _>("amount_gross")
                .map(|value| value == amount)
                .unwrap_or(false);
        if !same_request {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used for another receivable allocation",
            );
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "commit external allocation replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
        return Json(serde_json::json!({
            "id": allocation_id,
            "idempotent_replay": true,
        }))
        .into_response();
    }
    if external_status == "cancelled" || patient_receivable <= rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::CONFLICT,
            "External invoice has no allocatable patient receivable",
        );
    }

    let patient_invoice = match sqlx::query(
        r#"SELECT invoice.patient_id, invoice.order_id, invoice.invoice_type,
                  invoice.status, invoice.total_gross, invoice.credited_amount, orders.currency
           FROM invoices invoice
           JOIN orders ON orders.id = invoice.order_id
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(body.patient_invoice_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Patient invoice not found"),
        Err(error) => {
            tracing::error!(error = %error, "lock patient invoice allocation target");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    let invoice_status = patient_invoice
        .try_get::<String, _>("status")
        .unwrap_or_default();
    let invoice_type = patient_invoice
        .try_get::<String, _>("invoice_type")
        .unwrap_or_default();
    if patient_invoice
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_default()
        != patient_id
        || patient_invoice
            .try_get::<Uuid, _>("order_id")
            .unwrap_or_default()
            != order_id
        || patient_invoice
            .try_get::<String, _>("currency")
            .unwrap_or_default()
            != currency
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoices must share order, patient and currency",
        );
    }
    if matches!(invoice_status.as_str(), "draft" | "cancelled") || invoice_type == "advance" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient invoice is not eligible for allocation",
        );
    }

    let external_allocated = match sqlx::query_scalar::<_, rust_decimal::Decimal>(
        r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices linked_invoice ON linked_invoice.id = allocation.patient_invoice_id
           WHERE allocation.external_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND linked_invoice.status NOT IN ('draft', 'cancelled')"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "sum external invoice allocations");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to allocate receivable",
            );
        }
    };
    if external_allocated + amount > patient_receivable {
        return err(
            StatusCode::CONFLICT,
            "Allocation exceeds remaining external receivable",
        );
    }
    let invoice_allocated = match sqlx::query_scalar::<_, rust_decimal::Decimal>(
        r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN external_invoices linked_external ON linked_external.id = allocation.external_invoice_id
           WHERE allocation.patient_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND linked_external.status <> 'cancelled'"#,
    )
    .bind(body.patient_invoice_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "sum patient invoice source allocations");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to allocate receivable");
        }
    };
    let invoice_total = patient_invoice
        .try_get::<rust_decimal::Decimal, _>("total_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO)
        - patient_invoice
            .try_get::<rust_decimal::Decimal, _>("credited_amount")
            .unwrap_or(rust_decimal::Decimal::ZERO);
    if invoice_allocated + amount > invoice_total {
        return err(
            StatusCode::CONFLICT,
            "Allocation exceeds adjusted patient invoice total",
        );
    }

    let allocation_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO external_invoice_patient_invoice_allocations (
               request_id, external_invoice_id, patient_invoice_id, amount_gross, created_by
           ) VALUES ($1, $2, $3, $4, $5)
           RETURNING id"#,
    )
    .bind(body.request_id)
    .bind(external_invoice_id)
    .bind(body.patient_invoice_id)
    .bind(amount)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(error) => {
            tracing::warn!(error = %error, "insert external invoice allocation rejected");
            return err(
                StatusCode::CONFLICT,
                "Allocation conflicts with current balances",
            );
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, "commit external invoice allocation");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to allocate receivable",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "allocate_external_invoice_receivable",
        Some(auth.user_id),
        "external_invoice",
        Some(external_invoice_id),
        serde_json::json!({
            "allocation_id": allocation_id,
            "request_id": body.request_id,
            "patient_invoice_id": body.patient_invoice_id,
            "amount_gross": amount.to_string(),
            "currency": currency,
        }),
    ));
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.external_invoice_allocation_created",
        order_id,
        serde_json::json!({
            "external_invoice_id": external_invoice_id,
            "allocation_id": allocation_id,
            "request_id": body.request_id,
            "patient_invoice_id": body.patient_invoice_id,
        }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(serde_json::json!({ "id": allocation_id })),
    )
        .into_response()
}

async fn reverse_external_invoice_allocation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, external_invoice_id, allocation_id)): Path<(Uuid, Uuid, Uuid)>,
    Json(body): Json<ReverseExternalInvoiceAllocationRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEconomics) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let note = body.note.trim();
    if note.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reversal note is required",
        );
    }

    let result = sqlx::query(
        r#"UPDATE external_invoice_patient_invoice_allocations allocation
           SET reversed_at = now(), reversed_by = $1, reversal_note = $2
           FROM external_invoices external
           WHERE allocation.id = $3
             AND allocation.external_invoice_id = $4
             AND external.id = allocation.external_invoice_id
             AND external.order_id = $5
             AND allocation.reversed_at IS NULL"#,
    )
    .bind(auth.user_id)
    .bind(note)
    .bind(allocation_id)
    .bind(external_invoice_id)
    .bind(order_id)
    .execute(&state.db)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::CONFLICT, "Active allocation not found"),
        Err(error) => {
            tracing::error!(error = %error, "reverse external invoice allocation");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse allocation",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "reverse_external_invoice_receivable_allocation",
        Some(auth.user_id),
        "external_invoice",
        Some(external_invoice_id),
        serde_json::json!({
            "allocation_id": allocation_id,
            "note": note,
        }),
    ));
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.external_invoice_allocation_reversed",
        order_id,
        serde_json::json!({
            "external_invoice_id": external_invoice_id,
            "allocation_id": allocation_id,
        }),
    )
    .await;

    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn list_external_invoices(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    // Read: also the CEO Assistant (QA D2-07); recording stays PM/Billing.
    if let Err(e) = auth.require_capability(Capability::InvoicesView) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    match sqlx::query(
        r#"SELECT ei.id, ei.source_document_id, ei.provider_id, ei.order_leistung_id, ei.external_invoice_number, ei.invoice_date,
                  ei.due_date, ei.amount_net, ei.amount_vat, ei.amount_gross, ei.currency,
                  ei.status, ei.paid_by, ei.service_delivered,
                  receivable.patient_receivable_gross,
                  -- «К выплате партнёру»: approved invoices only (QA T5-39).
                  CASE WHEN ei.status IN ('approved', 'overdue', 'paid')
                       THEN provider_settlement.remaining_provider_liability_gross
                       ELSE 0
                  END AS remaining_provider_liability_gross,
                  provider_settlement.company_paid_gross,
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
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(serde_json::json!({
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
                    "provider_liability_gross": row.try_get::<rust_decimal::Decimal, _>("remaining_provider_liability_gross").unwrap_or(rust_decimal::Decimal::ZERO),
                    "company_paid_gross": row.try_get::<rust_decimal::Decimal, _>("company_paid_gross").unwrap_or(rust_decimal::Decimal::ZERO),
                    "provider_settlement_status": row.try_get::<String, _>("settlement_status").unwrap_or_default(),
                    "received_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("received_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "paid_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339(),
                    "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339(),
                }));
            }
            Json(items).into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "list external invoices");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load external invoices",
            )
        }
    }
}

async fn create_company_external_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateExternalInvoiceRequest>,
) -> axum::response::Response {
    create_unassigned_external_invoice(state, auth, body, None).await
}

async fn create_patient_external_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<CreateExternalInvoiceRequest>,
) -> axum::response::Response {
    create_unassigned_external_invoice(state, auth, body, Some(patient_id)).await
}

async fn create_unassigned_external_invoice(
    state: AppState,
    auth: AuthUser,
    body: CreateExternalInvoiceRequest,
    patient_id: Option<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEconomics) {
        return response;
    }
    if body.patient_id.is_some() && body.patient_id != patient_id {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice patient must match the selected context",
        );
    }
    if body.order_leistung_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice service requires an order",
        );
    }
    if let Some(patient_id) = patient_id {
        if auth.role == Role::PatientManager
            && let Err(response) = ensure_patient_access(&state, &auth, patient_id).await
        {
            return response;
        }
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
        {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::NOT_FOUND, "Patient not found"),
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient",
                );
            }
        }
    }
    let invoice_scope = if patient_id.is_some() {
        "patient_order"
    } else {
        "company"
    };
    // Every supplier invoice starts «На проверке»; approval is the only way
    // to «К оплате», also for Billing and the CEO (owner 2026-12-09, QA T5-40).
    let status = "received";

    let Some(source_document_id) = body.source_document_id else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice source document is required",
        );
    };
    let external_invoice_number = body.external_invoice_number.trim();
    if external_invoice_number.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice number is required",
        );
    }
    let supplier_name = body
        .supplier_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(supplier_name) = supplier_name else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice supplier is required",
        );
    };
    if supplier_name.chars().count() > 500 || external_invoice_number.chars().count() > 250 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Company invoice supplier or number is too long",
        );
    }
    if let Err(response) = validate_provider_doctor_context(&state, body.provider_id, None).await {
        return response;
    }

    let invoice_date = match parse_optional_invoice_date(body.invoice_date.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let due_date = match parse_optional_order_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_due_not_before_invoice_date(invoice_date, due_date) {
        return response;
    }
    let amount_net = match money_decimal_from_f64(
        body.amount_net.unwrap_or(0.0),
        "Company invoice net amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let amount_vat = match money_decimal_from_f64(
        body.amount_vat.unwrap_or(0.0),
        "Company invoice VAT amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let amount_gross =
        match money_decimal_from_f64(body.amount_gross, "Company invoice gross amount") {
            Ok(value) => value,
            Err(response) => return response,
        };
    let (amount_net, amount_vat, amount_gross) =
        match validate_money_components(amount_net, amount_vat, amount_gross, "Company invoice") {
            Ok(values) => values,
            Err(response) => return response,
        };
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("EUR")
        .to_uppercase();
    if currency.len() != 3
        || !currency
            .chars()
            .all(|character| character.is_ascii_uppercase())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Company invoice currency must be a three-letter code",
        );
    }
    let notes = body
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if notes.is_some_and(|value| value.chars().count() > 10_000) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice notes are too long",
        );
    }

    let document_is_valid = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM documents
               WHERE id = $1
                 AND patient_id IS NOT DISTINCT FROM $2::uuid
                 AND order_id IS NULL
                 AND lead_id IS NULL
                 AND appointment_id IS NULL
                 AND is_medical = false
                 AND file_deleted_at IS NULL
           )"#,
    )
    .bind(source_document_id)
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, source_document_id = %source_document_id, "validate company invoice source document");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate company invoice document",
            );
        }
    };
    if !document_is_valid {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice source document must belong to the same patient context without an order",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, "begin create company external invoice transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create company invoice",
            );
        }
    };
    match sqlx::query(
        r#"INSERT INTO external_invoices (
               invoice_scope, source_document_id, supplier_name,
               external_invoice_number, invoice_date, due_date,
               amount_net, amount_vat, amount_gross, currency,
               status, paid_by, service_delivered, notes,
               received_at, created_by, provider_id, patient_id
           ) VALUES (
               $13, $1, $2, $3, $4, $5,
               $6, $7, $8, $9,
               $14, 'unpaid', false, $10,
               now(), $11, $12, $15
           )
           RETURNING id"#,
    )
    .bind(source_document_id)
    .bind(supplier_name)
    .bind(external_invoice_number)
    .bind(invoice_date)
    .bind(due_date)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(notes)
    .bind(auth.user_id)
    .bind(body.provider_id)
    .bind(invoice_scope)
    .bind(status)
    .bind(patient_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => {
            let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            if let Err(error) = audit::write_in_transaction(
                &mut transaction,
                &audit::domain_event(
                    if patient_id.is_some() {
                        "create_patient_external_invoice"
                    } else {
                        "create_company_external_invoice"
                    },
                    Some(auth.user_id),
                    "external_invoice",
                    Some(id),
                    serde_json::json!({
                        "patient_id": patient_id,
                        "invoice_scope": invoice_scope,
                        "source_document_id": source_document_id,
                        "supplier_name": supplier_name,
                        "provider_id": body.provider_id,
                        "external_invoice_number": external_invoice_number,
                        "amount_gross": amount_gross.to_string(),
                        "currency": currency,
                    }),
                ),
            )
            .await
            {
                tracing::error!(error = %error, external_invoice_id = %id, "audit company external invoice create");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create company invoice",
                );
            }
            if let Err(error) = transaction.commit().await {
                tracing::error!(error = %error, external_invoice_id = %id, "commit company external invoice create");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create company invoice",
                );
            }
            crate::realtime::publish_company_finance_event(
                &state,
                Some(auth.user_id),
                "provider_invoice.created",
                "external_invoice",
                id,
                serde_json::json!({
                    "invoice_scope": invoice_scope,
                    "patient_id": patient_id,
                    "supplier_name": supplier_name,
                    "provider_id": body.provider_id,
                    "external_invoice_number": external_invoice_number,
                }),
            )
            .await;
            (StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response()
        }
        Err(error) => {
            if error
                .as_database_error()
                .is_some_and(|database_error| database_error.is_unique_violation())
            {
                return err(
                    StatusCode::CONFLICT,
                    "This invoice has already been imported",
                );
            }
            tracing::error!(error = %error, "create company external invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create company invoice",
            )
        }
    }
}

/// Refusal of a supplier invoice of an order with pass-through lines that
/// names no order service (owner 2026-11-30).
pub(crate) const EXTERNAL_INVOICE_SERVICE_REQUIRED: &str = "external_invoice_service_required";

async fn create_external_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<CreateExternalInvoiceRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let external_invoice_number = body.external_invoice_number.trim();
    if external_invoice_number.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice number is required",
        );
    }
    let supplier_name = body
        .supplier_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if supplier_name.is_some_and(|value| value.chars().count() > 500) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice supplier is too long",
        );
    }
    let status = body.status.as_deref().unwrap_or("expected");
    if !is_valid_external_invoice_status(status) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid external invoice status",
        );
    }
    // A new supplier invoice is expected or in review; it reaches «К оплате»
    // only through approval (owner 2026-12-09, QA T5-40). A document the
    // patient already paid may still be recorded as paid.
    if !can_decide_external_invoice_payment(auth.role, status) {
        return external_invoice_payment_decision_forbidden();
    }
    if matches!(status, "approved" | "overdue") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Create the supplier invoice in review, then approve it",
        );
    }
    let paid_by = body
        .paid_by
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(if status == "paid" { "agency" } else { "unpaid" });
    if !is_valid_external_invoice_paid_by(paid_by) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid external invoice payer",
        );
    }
    if !external_invoice_payment_state_is_consistent(status, paid_by) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Paid external invoices require patient or agency as payer",
        );
    }
    if status == "paid" && paid_by == "agency" {
        return err(
            StatusCode::CONFLICT,
            "Create the provider invoice first, then record the company payment",
        );
    }
    let service_delivered = body.service_delivered.unwrap_or(status == "paid");
    if let Err(resp) = validate_provider_doctor_context(&state, body.provider_id, None).await {
        return resp;
    }
    let invoice_date = match parse_optional_invoice_date(body.invoice_date.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let due_date = match parse_optional_order_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(response) = ensure_due_not_before_invoice_date(invoice_date, due_date) {
        return response;
    }
    let amount_net = match money_decimal_from_f64(
        body.amount_net.unwrap_or(0.0),
        "External invoice net amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let amount_vat = match money_decimal_from_f64(
        body.amount_vat.unwrap_or(0.0),
        "External invoice VAT amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let amount_gross =
        match money_decimal_from_f64(body.amount_gross, "External invoice gross amount") {
            Ok(value) => value,
            Err(response) => return response,
        };
    let (amount_net, amount_vat, amount_gross) =
        match validate_money_components(amount_net, amount_vat, amount_gross, "External invoice") {
            Ok(values) => values,
            Err(response) => return response,
        };
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("EUR")
        .to_uppercase();
    let notes = body
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let patient_id = match ensure_order_access(&state, &auth, order_id, "Order not found").await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
        Err(resp) => return resp,
    };
    let economics_context = match sqlx::query(
        r#"SELECT UPPER(order_row.currency) AS order_currency,
                  service.id AS service_id,
                  service.order_id AS service_order_id,
                  UPPER(service.currency) AS service_currency,
                  service.provider_id AS service_provider_id,
                  EXISTS (
                      SELECT 1 FROM order_leistungen pass_through
                      WHERE pass_through.order_id = order_row.id
                        AND pass_through.is_cost_passthrough
                        AND pass_through.status <> 'cancelled'
                  ) AS has_pass_through
           FROM orders order_row
           LEFT JOIN order_leistungen service ON service.id = $2
           WHERE order_row.id = $1"#,
    )
    .bind(order_id)
    .bind(body.order_leistung_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "validate external invoice economics context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create external invoice",
            );
        }
    };
    let order_currency = economics_context
        .try_get::<String, _>("order_currency")
        .unwrap_or_else(|_| "EUR".to_string());
    if currency != order_currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice currency must match order currency",
        );
    }
    if body.order_leistung_id.is_some()
        && (economics_context
            .try_get::<Option<Uuid>, _>("service_id")
            .unwrap_or_default()
            .is_none()
            || economics_context
                .try_get::<Option<Uuid>, _>("service_order_id")
                .unwrap_or_default()
                != Some(order_id)
            || economics_context
                .try_get::<Option<String>, _>("service_currency")
                .unwrap_or_default()
                .as_deref()
                != Some(order_currency.as_str())
            || (body.provider_id.is_some()
                && economics_context
                    .try_get::<Option<Uuid>, _>("service_provider_id")
                    .unwrap_or_default()
                    .is_some()
                && economics_context
                    .try_get::<Option<Uuid>, _>("service_provider_id")
                    .unwrap_or_default()
                    != body.provider_id))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice service must belong to the same order and currency",
        );
    }
    // An order with pass-through lines: the supplier invoice names the
    // service it pays (owner 2026-11-30), so the cost never becomes a second
    // patient receivable next to the billed line.
    if body.order_leistung_id.is_none()
        && economics_context
            .try_get::<bool, _>("has_pass_through")
            .unwrap_or(false)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": EXTERNAL_INVOICE_SERVICE_REQUIRED,
                "code": EXTERNAL_INVOICE_SERVICE_REQUIRED,
                "field": "order_leistung_id",
                "message": "Choose the order service this supplier invoice belongs to",
            })),
        )
            .into_response();
    }

    if body
        .patient_id
        .is_some_and(|expected| expected != patient_id)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice patient must match the selected order",
        );
    }
    if let Some(document_id) = body.source_document_id {
        let valid = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE id = $1 AND patient_id = $2 AND order_id = $3 AND is_medical = false AND file_deleted_at IS NULL)",
        ).bind(document_id).bind(patient_id).bind(order_id).fetch_one(&state.db).await;
        match valid {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invoice source document must belong to the same patient and order",
                );
            }
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate invoice document",
                );
            }
        }
    }
    let mut transaction = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "begin create external invoice transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create external invoice",
            );
        }
    };
    match sqlx::query(
        r#"INSERT INTO external_invoices (
                order_id, patient_id, provider_id, order_leistung_id,
                external_invoice_number, invoice_date,
                due_date, amount_net, amount_vat, amount_gross, currency, status,
                paid_by, service_delivered, notes,
                received_at, paid_at, created_by, source_document_id, supplier_name
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $12, $13, $14, $15,
                CASE WHEN $12 IN ('received', 'approved', 'paid', 'overdue') THEN now() ELSE NULL END,
                CASE WHEN $12 = 'paid' THEN now() ELSE NULL END,
                $16, $17, $18
           )
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(body.provider_id)
    .bind(body.order_leistung_id)
    .bind(external_invoice_number)
    .bind(invoice_date)
    .bind(due_date)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(status)
    .bind(paid_by)
    .bind(service_delivered)
    .bind(notes)
    .bind(auth.user_id)
    .bind(body.source_document_id)
    .bind(supplier_name)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => {
            let id: Uuid = row.try_get("id").unwrap_or_default();
            match crate::routes::invoices::sync_external_invoice_accounting_entries_tx(
                &mut transaction,
                id,
                Some(auth.user_id),
            )
            .await
            {
                Ok(None) => {}
                Ok(Some(available)) => {
                    return crate::routes::company_financial_accounts::cash_account_insufficient_balance(available);
                }
                Err(error) => {
                    tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %id, "sync external invoice accounting entries on create");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to create external invoice accounting ledger",
                    );
                }
            }
            if let Err(error) = audit::write_in_transaction(
                &mut transaction,
                &audit::domain_event(
                    "create_external_invoice".to_string(),
                    Some(auth.user_id),
                    "order",
                    Some(order_id),
                    serde_json::json!({
                        "external_invoice_id": id,
                        "external_invoice_number": external_invoice_number,
                        "order_leistung_id": body.order_leistung_id,
                        "source_document_id": body.source_document_id,
                        "status": status,
                        "paid_by": paid_by,
                        "service_delivered": service_delivered,
                        "amount_gross": amount_gross.to_string(),
                    }),
                ),
            )
            .await
            {
                tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %id, "audit external invoice create");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create external invoice",
                );
            }
            if let Err(error) = transaction.commit().await {
                if let Some(response) =
                    crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                        &error,
                    )
                {
                    return response;
                }
                tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %id, "commit external invoice create");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create external invoice",
                );
            }
            if status != "paid" && paid_by == "unpaid" {
                create_incoming_invoice_work_center_task(
                    &state.db,
                    order_id,
                    Some(patient_id),
                    body.provider_id,
                    supplier_name,
                    Some(external_invoice_number),
                    &amount_gross.to_string(),
                    &currency,
                    due_date,
                    auth.user_id,
                )
                .await;
            }
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.external_invoice_created",
                order_id,
                serde_json::json!({
                    "external_invoice_id": id,
                    "external_invoice_number": external_invoice_number,
                    "status": status,
                    "paid_by": paid_by,
                    "service_delivered": service_delivered,
                    "amount_gross": amount_gross.to_string(),
                }),
            )
            .await;
            (StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response()
        }
        Err(error) => {
            if error.as_database_error().is_some_and(|error| error.is_unique_violation()) {
                return err(StatusCode::CONFLICT, "This invoice number or source document has already been imported");
            }
            let database_message = error.to_string();
            if database_message.contains("must match order currency")
                || database_message.contains("must belong to the same order")
                || database_message.contains("must match order service provider")
                || database_message.contains("external_invoices_amount")
                || database_message.contains("Invoice source document must belong")
            {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "External invoice economics data is inconsistent with the selected order service",
                );
            }
            tracing::error!(error = %error, order_id = %order_id, "create external invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create external invoice",
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn create_incoming_invoice_work_center_task(
    db: &sqlx::PgPool,
    order_id: Uuid,
    patient_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    supplier_name: Option<&str>,
    invoice_number: Option<&str>,
    amount_gross: &str,
    currency: &str,
    due_date: Option<chrono::NaiveDate>,
    actor_id: Uuid,
) {
    let assigned_to = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role IN ('billing', 'ceo')
           ORDER BY CASE role WHEN 'billing' THEN 0 ELSE 1 END, created_at ASC
           LIMIT 1"#,
    )
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .unwrap_or(actor_id);

    let label = match (
        supplier_name.map(str::trim).filter(|s| !s.is_empty()),
        invoice_number.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(supplier), Some(num)) => format!("{supplier} ({num})"),
        (Some(supplier), None) => supplier.to_string(),
        (None, Some(num)) => num.to_string(),
        (None, None) => "счёт клиники/партнёра".to_string(),
    };
    let title = format!("Входящий счёт: {label}");
    let description =
        format!("Проверить и оплатить входящий счёт на сумму {amount_gross} {currency}.");
    let due_at = due_date.and_then(|d| d.and_hms_opt(12, 0, 0).map(|dt| dt.and_utc()));

    let _ = sqlx::query(
        r#"INSERT INTO tasks (
               title, description, assigned_to, assigned_by, due_date, priority,
               task_scope, task_kind, task_audience, order_id, patient_id, provider_id
           ) VALUES ($1, $2, $3, $4, $5, 'normal', 'general', 'task', 'internal', $6, $7, $8)"#,
    )
    .bind(&title)
    .bind(&description)
    .bind(assigned_to)
    .bind(actor_id)
    .bind(due_at)
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .execute(db)
    .await;
}

async fn update_external_invoice(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, external_invoice_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateExternalInvoiceRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let status = body
        .status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(value) = status
        && !is_valid_external_invoice_status(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid external invoice status",
        );
    }

    let current = match sqlx::query(
        r#"SELECT status, paid_by, amount_net, amount_vat, amount_gross,
                  UPPER(currency) AS currency, order_leistung_id, provider_id, updated_at,
                  invoice_date, due_date
           FROM external_invoices
           WHERE id = $1 AND order_id = $2"#,
    )
    .bind(external_invoice_id)
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "External invoice not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %external_invoice_id, "load external invoice status");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
    };
    let current_status = current.try_get::<String, _>("status").unwrap_or_default();
    let current_paid_by = current
        .try_get::<String, _>("paid_by")
        .unwrap_or_else(|_| "unpaid".to_string());
    if let Some(next_status) = status
        && !is_valid_external_invoice_transition(&current_status, next_status)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!(
                "External invoice status cannot change from {current_status} to {next_status}"
            ),
        );
    }
    if let Some(next_status) = status
        && next_status != current_status
        && !can_decide_external_invoice_payment(auth.role, next_status)
    {
        return external_invoice_payment_decision_forbidden();
    }
    if status == Some("cancelled") && current_status != "cancelled" {
        match external_invoice_active_allocation_count(&state.db, external_invoice_id).await {
            Ok(0) => {}
            Ok(_) => return external_invoice_allocations_block_cancellation(),
            Err(error) => {
                tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "count external invoice allocations before cancellation");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice",
                );
            }
        }
    }
    let mut paid_by = body
        .paid_by
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if status == Some("paid") && paid_by.is_none() && current_paid_by == "unpaid" {
        // Backward-compatible default for older clients: historically every
        // paid external invoice was recorded as an agency provider expense.
        paid_by = Some("agency");
    }
    if let Some(value) = paid_by
        && !is_valid_external_invoice_paid_by(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid external invoice payer",
        );
    }
    let effective_status = status.unwrap_or(&current_status);
    let effective_paid_by = paid_by.unwrap_or(&current_paid_by);
    if !external_invoice_payment_state_is_consistent(effective_status, effective_paid_by) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Paid external invoices require patient or agency as payer",
        );
    }
    if effective_status == "paid"
        && effective_paid_by == "agency"
        && !(current_status == "paid" && current_paid_by == "agency")
    {
        return err(
            StatusCode::CONFLICT,
            "Record the provider payment in company settlements",
        );
    }
    if let Err(resp) = validate_provider_doctor_context(&state, body.provider_id, None).await {
        return resp;
    }
    let invoice_date = match parse_optional_invoice_date(body.invoice_date.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let due_date = match parse_optional_order_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let mut amount_net = match body
        .amount_net
        .map(|value| money_decimal_from_f64(value, "External invoice net amount"))
        .transpose()
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut amount_vat = match body
        .amount_vat
        .map(|value| money_decimal_from_f64(value, "External invoice VAT amount"))
        .transpose()
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut amount_gross = match body
        .amount_gross
        .map(|value| money_decimal_from_f64(value, "External invoice gross amount"))
        .transpose()
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_uppercase());
    let notes = body.notes.as_deref().map(str::trim).map(str::to_string);
    let effective_amount_net = amount_net.unwrap_or_else(|| {
        current
            .try_get::<rust_decimal::Decimal, _>("amount_net")
            .unwrap_or(rust_decimal::Decimal::ZERO)
    });
    // A changed date keeps the due date on or after the invoice date (QA
    // 2026-12-08, T5-36); an untouched stored pair is not re-judged.
    if invoice_date.is_some() || due_date.is_some() {
        let stored = |column: &str| {
            current
                .try_get::<Option<chrono::NaiveDate>, _>(column)
                .unwrap_or_default()
        };
        if let Err(response) = ensure_due_not_before_invoice_date(
            invoice_date.or_else(|| stored("invoice_date")),
            due_date.or_else(|| stored("due_date")),
        ) {
            return response;
        }
    }
    let effective_amount_vat = amount_vat.unwrap_or_else(|| {
        current
            .try_get::<rust_decimal::Decimal, _>("amount_vat")
            .unwrap_or(rust_decimal::Decimal::ZERO)
    });
    let effective_amount_gross = amount_gross.unwrap_or_else(|| {
        current
            .try_get::<rust_decimal::Decimal, _>("amount_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO)
    });
    let normalized_amounts = match validate_money_components(
        effective_amount_net,
        effective_amount_vat,
        effective_amount_gross,
        "External invoice",
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    if amount_net.is_some() {
        amount_net = Some(normalized_amounts.0);
    }
    if amount_vat.is_some() {
        amount_vat = Some(normalized_amounts.1);
    }
    if amount_gross.is_some() {
        amount_gross = Some(normalized_amounts.2);
    }
    if body.clear_order_leistung.unwrap_or(false) && body.order_leistung_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose either a service or clear the service assignment",
        );
    }
    let current_order_leistung_id = current
        .try_get::<Option<Uuid>, _>("order_leistung_id")
        .unwrap_or_default();
    let effective_order_leistung_id = if body.clear_order_leistung.unwrap_or(false) {
        None
    } else {
        body.order_leistung_id.or(current_order_leistung_id)
    };
    // The supplier invoice of a Kostenübernahme leaves its line neither while
    // a patient invoice bills the outlay nor, for a basket outlay, outside
    // the basket (QA 2026-12-08, T3-03).
    if let Some(line_id) = current_order_leistung_id
        && ((status == Some("cancelled") && current_status != "cancelled")
            || effective_order_leistung_id != current_order_leistung_id)
    {
        match basket::outlay_supplier_invoice_leave_refusal(&state.db, line_id).await {
            Ok(None) => {}
            Ok(Some(response)) => return response,
            Err(error) => {
                tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "check the outlay of a supplier invoice");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice",
                );
            }
        }
    }
    // An order with pass-through lines: the supplier invoice keeps naming the
    // service it pays, the link is neither removed nor skipped by a later
    // change (owner 2026-11-30); a cancellation needs none.
    if effective_order_leistung_id.is_none() && effective_status != "cancelled" {
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1 FROM order_leistungen
                   WHERE order_id = $1 AND is_cost_passthrough AND status <> 'cancelled'
               )"#,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(false) => {}
            Ok(true) => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(serde_json::json!({
                        "error": EXTERNAL_INVOICE_SERVICE_REQUIRED,
                        "code": EXTERNAL_INVOICE_SERVICE_REQUIRED,
                        "field": "order_leistung_id",
                        "message": "Choose the order service this supplier invoice belongs to",
                    })),
                )
                    .into_response();
            }
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "load pass-through lines for external invoice update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice",
                );
            }
        }
    }
    let order_currency = match sqlx::query_scalar::<_, String>(
        "SELECT UPPER(currency) FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order currency for external invoice update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
    };
    let effective_currency = currency.as_deref().unwrap_or_else(|| {
        current
            .try_get::<&str, _>("currency")
            .unwrap_or(order_currency.as_str())
    });
    if effective_currency != order_currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice currency must match order currency",
        );
    }
    if let Some(service_id) = effective_order_leistung_id {
        let effective_provider_id = body.provider_id.or_else(|| {
            current
                .try_get::<Option<Uuid>, _>("provider_id")
                .unwrap_or_default()
        });
        let valid_service = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1
                   FROM order_leistungen
                   WHERE id = $1 AND order_id = $2 AND UPPER(currency) = $3
                     AND (provider_id IS NULL OR $4::uuid IS NULL OR provider_id = $4)
               )"#,
        )
        .bind(service_id)
        .bind(order_id)
        .bind(&order_currency)
        .bind(effective_provider_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, service_id = %service_id, "validate external invoice service update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice",
                );
            }
        };
        if !valid_service {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "External invoice service must belong to the same order and currency",
            );
        }
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "begin external invoice update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
    };
    let update_result = sqlx::query(
        r#"UPDATE external_invoices
           SET provider_id = COALESCE($3, provider_id),
               order_leistung_id = CASE WHEN $16 THEN NULL ELSE COALESCE($17, order_leistung_id) END,
               invoice_date = COALESCE($4, invoice_date),
               due_date = COALESCE($5, due_date),
               amount_net = COALESCE($6, amount_net),
               amount_vat = COALESCE($7, amount_vat),
               amount_gross = COALESCE($8, amount_gross),
               currency = COALESCE($9, currency),
               -- An overdue invoice whose due date moves to today or later is
               -- approved (payable) again; the scheduler marks it overdue anew
               -- once the new date passes.
               status = CASE
                   WHEN COALESCE($10, status) = 'overdue'
                        AND COALESCE($5, due_date) >= $20 THEN 'approved'
                   ELSE COALESCE($10, status)
               END,
               paid_by = COALESCE($11, paid_by),
               service_delivered = COALESCE($12, service_delivered),
               notes = CASE
                   WHEN $13 IS NULL THEN notes
                   ELSE NULLIF($13, '')
               END,
               received_at = CASE
                   WHEN COALESCE($10, status) IN ('received', 'approved', 'paid', 'overdue')
                        AND received_at IS NULL THEN now()
                   ELSE received_at
               END,
               paid_at = CASE
                   WHEN COALESCE($10, status) = 'paid' AND paid_at IS NULL THEN now()
                   WHEN COALESCE($10, status) <> 'paid' THEN NULL
                   ELSE paid_at
               END
           WHERE id = $1
             AND order_id = $2
             AND status = $14
             AND paid_by = $15
             AND order_leistung_id IS NOT DISTINCT FROM $18
             AND updated_at = $19
           RETURNING id, status"#,
    )
    .bind(external_invoice_id)
    .bind(order_id)
    .bind(body.provider_id)
    .bind(invoice_date)
    .bind(due_date)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(status)
    .bind(paid_by)
    .bind(body.service_delivered)
    .bind(notes)
    .bind(&current_status)
    .bind(&current_paid_by)
    .bind(body.clear_order_leistung.unwrap_or(false))
    .bind(body.order_leistung_id)
    .bind(current_order_leistung_id)
    .bind(
        current
            .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")
            .unwrap_or_else(|_| chrono::Utc::now()),
    )
    .bind(crate::app_time::today())
    .fetch_optional(&mut *transaction)
    .await;
    // The change and its audit row commit together.
    if let Ok(Some(row)) = &update_result {
        let new_status = row.try_get::<String, _>("status").unwrap_or_default();
        match crate::routes::invoices::sync_external_invoice_accounting_entries_tx(
            &mut transaction,
            external_invoice_id,
            Some(auth.user_id),
        )
        .await
        {
            Ok(None) => {}
            Ok(Some(available)) => {
                return crate::routes::company_financial_accounts::cash_account_insufficient_balance(
                    available,
                );
            }
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %external_invoice_id, "sync external invoice accounting entries on update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update external invoice accounting ledger",
                );
            }
        }
        if let Err(error) = audit::write_in_transaction(
            &mut transaction,
            &audit::domain_event(
                "update_external_invoice".to_string(),
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "external_invoice_id": external_invoice_id,
                    "status": status,
                    "previous_status": current_status,
                    "new_status": new_status,
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "audit external invoice update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
        if let Err(error) = transaction.commit().await {
            if let Some(response) =
                crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                    &error,
                )
            {
                return response;
            }
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "commit external invoice update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            );
        }
    }
    match update_result {
        Ok(Some(_)) => {
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.external_invoice_updated",
                order_id,
                serde_json::json!({
                    "external_invoice_id": external_invoice_id,
                    "status": status,
                }),
            )
            .await;
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(None) => err(
            StatusCode::CONFLICT,
            "External invoice changed concurrently; reload and try again",
        ),
        Err(error) => {
            if let Some(response) = external_invoice_guard_response(&error) {
                return response;
            }
            tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %external_invoice_id, "update external invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update external invoice",
            )
        }
    }
}

/// A supplier-invoice change the database guards refused, as the reason the
/// user can act on (409/422) instead of a server error.
pub(crate) fn external_invoice_guard_response(
    error: &sqlx::Error,
) -> Option<axum::response::Response> {
    let database_message = error.to_string();
    if database_message.contains("reverse active patient-invoice allocations before cancelling") {
        return Some(external_invoice_allocations_block_cancellation());
    }
    if database_message.contains("locked by active allocations")
        || database_message.contains("cannot be lower than active allocations")
        || database_message.contains("cancelled external invoices cannot be reactivated")
    {
        return Some(err(
            StatusCode::CONFLICT,
            "Reverse or reassign active patient-invoice allocations first",
        ));
    }
    // Company payments and posted concierge receipts lock the invoice: the
    // user reverses them first instead of seeing a server error.
    if database_message.contains("locked by provider payments")
        || database_message.contains("locked once paid or settled")
        || database_message.contains("reverse provider payments before")
        || database_message.contains("record the full provider payment")
    {
        return Some(err(
            StatusCode::CONFLICT,
            "Reverse the company payments of this invoice first",
        ));
    }
    if database_message.contains("posted concierge expense")
        || database_message.contains("reverse the concierge expense review")
    {
        return Some(err(
            StatusCode::CONFLICT,
            "This invoice comes from a posted concierge receipt; reverse the receipt review first",
        ));
    }
    if database_message.contains("must match order currency")
        || database_message.contains("must belong to the same order")
        || database_message.contains("must match order service provider")
        || database_message.contains("external_invoices_amount")
    {
        return Some(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice economics data is inconsistent with the selected order service",
        ));
    }
    None
}

async fn list_leistungen(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }
    if let Err(e) = require_full_order_read(&auth) {
        return e;
    }
    match can_access_order_preparation(&state, &auth, order_id, None).await {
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

/// The order changed after the client signed and both signatures were reset
/// (owner 2026-11-19): the Einzelauftrag and the cost estimate are signed
/// again. Frontend: `SIGNATURE_RESET_REASON` in `blocking-reasons.ts`.
pub(crate) const SIGNATURE_RESET_REASON: &str =
    "Services changed after signing: the Einzelauftrag and the cost estimate must be signed again";

/// VAT source of a new order line (`tax_profile_id`, `vat_source`): a catalog
/// service takes its rate from the catalog (or the catalog's tax profile), any
/// other line was priced by hand. Without this every new line kept the column
/// default "legacy" and invoices explained its VAT as a historical snapshot.
fn order_line_vat_source(
    from_catalog: bool,
    catalog_tax_profile_id: Option<Uuid>,
) -> (Option<Uuid>, &'static str) {
    match (from_catalog, catalog_tax_profile_id) {
        (true, Some(profile_id)) => (Some(profile_id), "tax_profile"),
        (true, None) => (None, "catalog"),
        (false, _) => (None, "manual"),
    }
}

async fn add_leistung(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<AddLeistungRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order_preparation(&state, &auth, order_id, None).await {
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

    let service_patient_id = match ensure_order_service_patient_allowed(
        &state,
        &auth,
        order_id,
        body.patient_id,
    )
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
                    .unwrap_or_else(|_| crate::app_time::today()),
                row.try_get::<String, _>("status").unwrap_or_default(),
            ),
            Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
            Err(error) => {
                tracing::error!(%error, %order_id, "load order currency for service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
    // A completed or cancelled order is closed: it takes no new planned work.
    // Its delivered lines are still approved and billed through their own routes.
    if matches!(order_status.as_str(), "completed" | "cancelled") {
        return order_closed_for_new_services();
    }
    // A paused order takes no new planned services either (QA T2-34).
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
    // A catalogue service counted in rides, pieces or appointments takes a
    // whole number (QA T2-36: 0,5 «поездка»). Only new lines are checked:
    // stored lines, partial deliveries and the visit top-up keep theirs.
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
            Ok(Some(unit)) if crate::order_document_texts::is_whole_piece_unit(&unit) => {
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
    // Where the line's VAT rate comes from; invoices explain it per line. The
    // column default ("legacy") is for lines that predate VAT sources.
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
    // The position's tax profile (owner 2026-11-19): the one staff chose,
    // else the catalogue's, the pass-through profile for a pass-through cost
    // or the one profile of the typed rate. Its rate is the position's VAT.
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
        // Without the profile (not migrated yet) a pass-through still bills
        // 0 %: the patient is never charged its purchase VAT (S1-1).
        vat = rust_decimal::Decimal::ZERO;
    }
    let client_reference = normalize_optional_text(body.client_reference);
    if let Err(resp) =
        validate_provider_doctor_context(&state, body.provider_id, body.doctor_id).await
    {
        return resp;
    }
    // A new service (or a changed provider on an upserted line) needs an
    // active, not archived provider (owner decision 2026-09-28, Q11).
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
            match crate::services::assignment_eligibility::provider_accepts_new_work(
                &state.db,
                provider_id,
            )
            .await
            {
                Ok(Some(false)) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        crate::services::assignment_eligibility::INACTIVE_PROVIDER_MESSAGE,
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

    // The order row is locked for the whole edit: the terms the client signed
    // are compared before and after it (QA C3-01, `client_terms.rs`).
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
            // `keep_signature` is only valid for newly inserted operational
            // lines on signed orders already in execution or closure; unsigned
            // orders, earlier phases, and updates to existing lines always go
            // through `client_terms::settle` so `client_terms_changed_at` and
            // signed-terms protection stay accurate.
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
                    // Kept signatures are refused before execution: the
                    // refusal names that rule instead of asking for the reset
                    // again (QA 2026-12-08, T1-06).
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
                crate::realtime::publish_order_event(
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

async fn sync_lead_wizard_leistungen(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<SyncLeadWizardLeistungenRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::OrdersEdit) {
        return resp;
    }
    match can_access_order_preparation(&state, &auth, order_id, None).await {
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

async fn update_leistung_planned_cost(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateLeistungPlannedCostRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::InvoicesFinance) {
        return response;
    }
    match can_access_order(&state, &auth, order_id, None).await {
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
    crate::realtime::publish_order_event(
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

/// Maximum number of dated chunks accepted in a single delivery request.
const MAX_DELIVERY_CHUNKS: usize = 50;
/// Error code when multi-date/partial/excess delivery is requested on a line
/// that is already invoiced, billed, or belongs to a service group.
const LEISTUNG_SPLIT_NOT_ALLOWED: &str = "leistung_split_not_allowed";

/// One dated delivery chunk in «Отметить как оказанную».
#[derive(Deserialize)]
struct DeliveryChunkRequest {
    service_date: String,
    quantity: serde_json::Value,
}

/// Staff records that a service was actually provided. A service may already be
/// invoiced (approval is no longer a step), so only the delivery timestamp gates
/// this; a planned service also moves to delivered. The concierge records only
/// the service and logistics lines of its order part, never a medical line.
/// Body of «Отметить как оказанную»; an empty body means "today".
#[derive(Deserialize, Default)]
struct DeliverLeistungRequest {
    /// The day the service was rendered (`YYYY-MM-DD`, Europe/Berlin).
    #[serde(default)]
    service_date: Option<String>,
    /// Optional dated chunks for partial, excess, or multi-date delivery of a
    /// planned service. When omitted, the full line is marked delivered on
    /// `service_date` (default: today).
    #[serde(default)]
    deliveries: Option<Vec<DeliveryChunkRequest>>,
    /// When `deliveries` sums to less than the planned quantity: `false`
    /// (default) keeps the undelivered remainder in `planned` status; `true`
    /// closes the remainder without leaving an open planned row.
    #[serde(default)]
    close_remainder: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedDeliveryChunk {
    service_date: chrono::NaiveDate,
    quantity: rust_decimal::Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DeliveryExecutionPlan {
    SingleInPlace {
        service_date: chrono::NaiveDate,
    },
    PartialKeepRemainder {
        remaining_quantity: rust_decimal::Decimal,
        chunks: Vec<PlannedDeliveryChunk>,
    },
    DeliverInPlaceAndSplit {
        first: PlannedDeliveryChunk,
        extra: Vec<PlannedDeliveryChunk>,
        closed_remainder_quantity: rust_decimal::Decimal,
        excess_quantity: rust_decimal::Decimal,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DeliveryPlanError {
    Unprocessable(String),
    SplitNotAllowed(&'static str),
}

fn delivery_quantity_string(value: rust_decimal::Decimal) -> String {
    value.round_commercial(4).normalize().to_string()
}

fn parse_delivery_chunks(
    raw: &[DeliveryChunkRequest],
    today: chrono::NaiveDate,
) -> Result<Vec<PlannedDeliveryChunk>, DeliveryPlanError> {
    if raw.is_empty() {
        return Err(DeliveryPlanError::Unprocessable(
            "deliveries must contain at least one entry".to_string(),
        ));
    }
    if raw.len() > MAX_DELIVERY_CHUNKS {
        return Err(DeliveryPlanError::Unprocessable(format!(
            "At most {MAX_DELIVERY_CHUNKS} delivery dates can be submitted at once"
        )));
    }
    let max_quantity = rust_decimal::Decimal::from(1_000_000);
    let mut chunks = Vec::with_capacity(raw.len());
    let mut total = rust_decimal::Decimal::ZERO;
    for entry in raw {
        let day_raw = entry.service_date.trim();
        let service_date = match chrono::NaiveDate::parse_from_str(day_raw, "%Y-%m-%d") {
            Ok(day) if day <= today => day,
            Ok(_) => {
                return Err(DeliveryPlanError::Unprocessable(
                    "The service date cannot lie in the future".to_string(),
                ));
            }
            Err(_) => {
                return Err(DeliveryPlanError::Unprocessable(
                    "Invalid service_date (YYYY-MM-DD)".to_string(),
                ));
            }
        };
        let quantity = match basket::quantity_input(Some(&entry.quantity), "quantity") {
            Ok(Some(value)) if value > rust_decimal::Decimal::ZERO => value.round_commercial(4),
            Ok(_) => {
                return Err(DeliveryPlanError::Unprocessable(
                    "Each delivery quantity must be greater than zero".to_string(),
                ));
            }
            Err(message) => return Err(DeliveryPlanError::Unprocessable(message)),
        };
        if quantity > max_quantity {
            return Err(DeliveryPlanError::Unprocessable(
                "Delivery quantity exceeds maximum allowed value".to_string(),
            ));
        }
        total += quantity;
        if total > max_quantity {
            return Err(DeliveryPlanError::Unprocessable(
                "Total delivered quantity exceeds maximum allowed value".to_string(),
            ));
        }
        chunks.push(PlannedDeliveryChunk {
            service_date,
            quantity,
        });
    }
    Ok(chunks)
}

fn plan_service_delivery(
    planned_quantity: rust_decimal::Decimal,
    unit_price_snapshot: rust_decimal::Decimal,
    can_split: bool,
    fallback_service_date: chrono::NaiveDate,
    chunks: Option<Vec<PlannedDeliveryChunk>>,
    close_remainder: bool,
) -> Result<DeliveryExecutionPlan, DeliveryPlanError> {
    let Some(chunks) = chunks else {
        return Ok(DeliveryExecutionPlan::SingleInPlace {
            service_date: fallback_service_date,
        });
    };
    let total = chunks
        .iter()
        .map(|chunk| chunk.quantity)
        .sum::<rust_decimal::Decimal>();
    let max_line_total = rust_decimal::Decimal::new(999_999_999_999, 2);
    if total * unit_price_snapshot > max_line_total {
        return Err(DeliveryPlanError::Unprocessable(
            "Total delivered amount exceeds maximum allowed value".to_string(),
        ));
    }
    let modifies_or_splits = chunks.len() > 1 || total != planned_quantity || close_remainder;
    if modifies_or_splits && !can_split {
        return Err(DeliveryPlanError::SplitNotAllowed(
            "Partial, excess, or multi-date delivery is only allowed for unbilled planned services outside a service group",
        ));
    }
    if chunks.len() == 1 && total == planned_quantity {
        return Ok(DeliveryExecutionPlan::SingleInPlace {
            service_date: chunks[0].service_date,
        });
    }
    if total < planned_quantity && !close_remainder {
        return Ok(DeliveryExecutionPlan::PartialKeepRemainder {
            remaining_quantity: (planned_quantity - total).round_commercial(4),
            chunks,
        });
    }
    let closed_remainder_quantity = if total < planned_quantity {
        (planned_quantity - total).round_commercial(4)
    } else {
        rust_decimal::Decimal::ZERO
    };
    let excess_quantity = if total > planned_quantity {
        (total - planned_quantity).round_commercial(4)
    } else {
        rust_decimal::Decimal::ZERO
    };
    let mut iter = chunks.into_iter();
    let first = iter.next().ok_or_else(|| {
        DeliveryPlanError::Unprocessable("deliveries must contain at least one entry".to_string())
    })?;
    Ok(DeliveryExecutionPlan::DeliverInPlaceAndSplit {
        first,
        extra: iter.collect(),
        closed_remainder_quantity,
        excess_quantity,
    })
}

/// Inserts a delivered child row split from a planned order service line,
/// preserving its exact commercial terms and catalog wording snapshot while
/// leaving planned partner costs on the original row.
async fn insert_delivered_split_line(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent_id: Uuid,
    chunk: &PlannedDeliveryChunk,
) -> Result<Uuid, sqlx::Error> {
    let delivered_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, agency_service_id, agency_service_price_version_id,
               description, quantity, unit_price, currency, vat_rate, discount_percent,
               is_cost_passthrough, tax_profile_id, vat_source, provider_id, doctor_id,
               notes, external_document_id, status, delivered_at, service_date,
               invoice_note, performed_by, patient_billable, not_billable_reason,
               split_from_leistung_id, added_keeping_signature_at
           )
           SELECT parent.order_id, parent.patient_id, parent.agency_service_id,
                  parent.agency_service_price_version_id, parent.description, $2,
                  parent.unit_price_snapshot, parent.currency_snapshot, parent.vat_rate_snapshot,
                  parent.discount_percent, parent.is_cost_passthrough, parent.tax_profile_id,
                  parent.vat_source, parent.provider_id, parent.doctor_id,
                  parent.notes, parent.external_document_id, 'delivered', now(), $3,
                  parent.invoice_note, parent.performed_by, parent.patient_billable,
                  parent.not_billable_reason,
                  COALESCE(parent.split_from_leistung_id, parent.id),
                  parent.added_keeping_signature_at
           FROM order_leistungen parent
           WHERE parent.id = $1
           RETURNING id"#,
    )
    .bind(parent_id)
    .bind(chunk.quantity)
    .bind(chunk.service_date)
    .fetch_one(&mut **tx)
    .await?;
    // Inserting refreshes catalog wording; keep the wording snapshot the order
    // was originally planned with (same invariant as appointments.rs).
    sqlx::query(
        r#"UPDATE order_leistungen delivered
           SET agency_service_key_snapshot = planned.agency_service_key_snapshot,
               agency_service_name_snapshot = planned.agency_service_name_snapshot,
               agency_service_description_snapshot = planned.agency_service_description_snapshot,
               agency_service_unit_label_snapshot = planned.agency_service_unit_label_snapshot,
               agency_service_description_items_snapshot = planned.agency_service_description_items_snapshot
           FROM order_leistungen planned
           WHERE delivered.id = $1 AND planned.id = $2"#,
    )
    .bind(delivered_id)
    .bind(parent_id)
    .execute(&mut **tx)
    .await?;
    Ok(delivered_id)
}

async fn deliver_leistung(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::PatientManager, Role::Concierge]) {
        return e;
    }
    // The day the service was rendered (owner 2026-11-28): the invoice dates
    // its position by it. Never a day still ahead.
    let request = if body.iter().all(u8::is_ascii_whitespace) {
        DeliverLeistungRequest::default()
    } else {
        match serde_json::from_slice::<DeliverLeistungRequest>(&body) {
            Ok(request) => request,
            Err(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid request body"),
        }
    };
    let today = crate::app_time::today();
    let parsed_chunks = match request.deliveries.as_deref() {
        Some(raw) => match parse_delivery_chunks(raw, today) {
            Ok(chunks) => Some(chunks),
            Err(DeliveryPlanError::Unprocessable(message)) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
            }
            Err(DeliveryPlanError::SplitNotAllowed(message)) => {
                return coded_err(StatusCode::CONFLICT, LEISTUNG_SPLIT_NOT_ALLOWED, message);
            }
        },
        None => None,
    };
    let fallback_service_date = if parsed_chunks.is_some() {
        today
    } else {
        match stated_service_date(request.service_date.as_deref(), today) {
            Ok(day) => day.unwrap_or(today),
            Err(response) => return response,
        }
    };
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if auth.role == Role::Concierge {
        let sql = format!(
            r#"SELECT {CONCIERGE_SERVICE_LINE_SQL}
               FROM order_leistungen ol
               LEFT JOIN providers pr ON pr.id = ol.provider_id
               LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
               WHERE ol.id = $1 AND ol.order_id = $2"#
        );
        match sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(leistung_id)
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(true)) => {}
            Ok(Some(false)) => {
                return err(
                    StatusCode::FORBIDDEN,
                    "A concierge can mark only service and logistics lines as delivered, not medical services",
                );
            }
            Ok(None) => {
                return err(
                    StatusCode::NOT_FOUND,
                    "Leistung not found or already delivered",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, %order_id, %leistung_id, "classify leistung for concierge delivery");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, "begin deliver leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    // Lock order before order_leistungen (same order as cancel_leistung and
    // basket mutations to prevent lock inversion).
    let terms_before = match client_terms::lock_before(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, %order_id, %leistung_id, "lock order terms for deliver leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let select_sql = format!(
        r#"SELECT line.status,
                  line.quantity,
                  line.unit_price_snapshot,
                  line.source_service_group_id,
                  {billed} AS billed,
                  {billed_quantity} AS billed_quantity
           FROM order_leistungen line
           WHERE line.id = $2
             AND line.order_id = $1
             AND line.delivered_at IS NULL
             AND line.status <> 'cancelled'
             -- Estimated outlays an invoice billed are a placeholder, never a
             -- delivered cost (QA3 C S1-1).
             AND NOT (line.status = 'invoiced' AND line.is_cost_passthrough
                      AND btrim(line.description) = 'Voraussichtliche Auslagen')
             -- Pre-invoiced interpreter hour pools are settled from approved
             -- interpreter reports (`order_prepaid_interpreter_hours`); manually
             -- marking the pool delivered breaks unused-hours credit and causes
             -- duplicate billing on subsequent reports.
             AND NOT (
                 line.status = 'invoiced'
                 AND line.delivered_at IS NULL
                 AND line.approved_at IS NULL
                 AND line.source_medical_appointment_id IS NULL
                 -- '' for a line without a service key: a NULL here would
                 -- turn the whole NOT (...) into NULL and hide the line.
                 AND (
                     COALESCE(
                         line.agency_service_key_snapshot,
                         (SELECT c.service_key FROM agency_service_catalog c WHERE c.id = line.agency_service_id),
                         ''
                     ) = 'interpreter_hours'
                     OR EXISTS (
                         SELECT 1 FROM agency_service_catalog c
                         WHERE c.id = line.agency_service_id AND c.service_key = 'interpreter_hours'
                     )
                 )
             )
           FOR UPDATE OF line"#,
        billed = basket::LINE_BILLED_SQL,
        billed_quantity = basket::LINE_BILLED_QUANTITY_SQL,
    );
    let target = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&select_sql))
        .bind(order_id)
        .bind(leistung_id)
        .fetch_optional(&mut *transaction)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::NOT_FOUND,
                "Leistung not found or already delivered",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, %order_id, %leistung_id, "load leistung for delivery");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let previous_status = target.try_get::<String, _>("status").unwrap_or_default();
    let planned_quantity = target
        .try_get::<rust_decimal::Decimal, _>("quantity")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let unit_price_snapshot = target
        .try_get::<rust_decimal::Decimal, _>("unit_price_snapshot")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let has_service_group = target
        .try_get::<Option<Uuid>, _>("source_service_group_id")
        .unwrap_or_default()
        .is_some();
    let billed = target.try_get::<bool, _>("billed").unwrap_or(false);
    let billed_quantity = target
        .try_get::<rust_decimal::Decimal, _>("billed_quantity")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let can_split = previous_status == "planned"
        && !billed
        && billed_quantity <= rust_decimal::Decimal::ZERO
        && !has_service_group;

    let plan = match plan_service_delivery(
        planned_quantity,
        unit_price_snapshot,
        can_split,
        fallback_service_date,
        parsed_chunks,
        request.close_remainder,
    ) {
        Ok(plan) => plan,
        Err(DeliveryPlanError::Unprocessable(message)) => {
            return err(StatusCode::UNPROCESSABLE_ENTITY, &message);
        }
        Err(DeliveryPlanError::SplitNotAllowed(message)) => {
            return coded_err(StatusCode::CONFLICT, LEISTUNG_SPLIT_NOT_ALLOWED, message);
        }
    };

    let mut delivered_entries: Vec<(Uuid, chrono::NaiveDate, rust_decimal::Decimal)> = Vec::new();
    let mut remaining_id: Option<Uuid> = None;
    let mut remaining_quantity = rust_decimal::Decimal::ZERO;
    let mut closed_remainder_quantity = rust_decimal::Decimal::ZERO;
    let mut excess_quantity = rust_decimal::Decimal::ZERO;
    let mut line_modified_or_split = false;
    let final_status: String;

    match plan {
        DeliveryExecutionPlan::SingleInPlace { service_date } => {
            final_status = if previous_status == "planned" {
                "delivered".to_string()
            } else {
                previous_status.clone()
            };
            if let Err(e) = sqlx::query(
                "UPDATE order_leistungen
                 SET status = $2,
                     delivered_at = now(),
                     service_date = $3
                 WHERE id = $1",
            )
            .bind(leistung_id)
            .bind(&final_status)
            .bind(service_date)
            .execute(&mut *transaction)
            .await
            {
                tracing::error!(error = %e, %order_id, %leistung_id, "deliver leistung in place");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            delivered_entries.push((leistung_id, service_date, planned_quantity));
        }
        DeliveryExecutionPlan::PartialKeepRemainder {
            remaining_quantity: rem_qty,
            chunks,
        } => {
            line_modified_or_split = true;
            final_status = "planned".to_string();
            remaining_id = Some(leistung_id);
            remaining_quantity = rem_qty;
            if let Err(e) = sqlx::query(
                "UPDATE order_leistungen SET quantity = $2 WHERE id = $1 AND status = 'planned'",
            )
            .bind(leistung_id)
            .bind(rem_qty)
            .execute(&mut *transaction)
            .await
            {
                tracing::error!(error = %e, %order_id, %leistung_id, "update remaining planned quantity");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            for chunk in &chunks {
                match insert_delivered_split_line(&mut transaction, leistung_id, chunk).await {
                    Ok(delivered_id) => {
                        delivered_entries.push((delivered_id, chunk.service_date, chunk.quantity));
                    }
                    Err(e) => {
                        tracing::error!(error = %e, %order_id, %leistung_id, "insert partial delivery split line");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            }
        }
        DeliveryExecutionPlan::DeliverInPlaceAndSplit {
            first,
            extra,
            closed_remainder_quantity: closed_qty,
            excess_quantity: over_qty,
        } => {
            line_modified_or_split = true;
            final_status = "delivered".to_string();
            closed_remainder_quantity = closed_qty;
            excess_quantity = over_qty;
            if let Err(e) = sqlx::query(
                "UPDATE order_leistungen
                 SET status = 'delivered',
                     delivered_at = now(),
                     service_date = $2,
                     quantity = $3
                 WHERE id = $1 AND status = 'planned'",
            )
            .bind(leistung_id)
            .bind(first.service_date)
            .bind(first.quantity)
            .execute(&mut *transaction)
            .await
            {
                tracing::error!(error = %e, %order_id, %leistung_id, "deliver first split chunk");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            delivered_entries.push((leistung_id, first.service_date, first.quantity));
            for chunk in &extra {
                match insert_delivered_split_line(&mut transaction, leistung_id, chunk).await {
                    Ok(delivered_id) => {
                        delivered_entries.push((delivered_id, chunk.service_date, chunk.quantity));
                    }
                    Err(e) => {
                        tracing::error!(error = %e, %order_id, %leistung_id, "insert extra delivery split line");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            }
        }
    }

    if line_modified_or_split {
        if let Err(e) = sync_order_total_estimated(&mut transaction, order_id).await {
            tracing::error!(error = %e, %order_id, %leistung_id, "sync order total after delivery");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(e) = client_terms::keep_signature_for_actual(
            &mut transaction,
            order_id,
            &terms_before,
            Some(auth.user_id),
            leistung_id,
            "keep_order_client_signature_on_service_delivery",
        )
        .await
        {
            tracing::error!(error = %e, %order_id, %leistung_id, "keep order signature after delivery");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    let delivered_quantity = delivered_entries
        .iter()
        .map(|(_, _, quantity)| *quantity)
        .sum::<rust_decimal::Decimal>();
    let closed_remainder = closed_remainder_quantity > rust_decimal::Decimal::ZERO;
    let first_service_date = delivered_entries
        .first()
        .map(|(_, day, _)| day.to_string())
        .unwrap_or_default();
    let delivered_ids: Vec<Uuid> = delivered_entries.iter().map(|(id, _, _)| *id).collect();
    let audit_deliveries: Vec<serde_json::Value> = delivered_entries
        .iter()
        .map(|(id, day, quantity)| {
            serde_json::json!({
                "id": id,
                "service_date": day.to_string(),
                "quantity": delivery_quantity_string(*quantity),
            })
        })
        .collect();

    // The delivery mutation and its audit row commit together.
    if let Err(e) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "deliver_order_service",
            Some(auth.user_id),
            "order_leistung",
            Some(leistung_id),
            serde_json::json!({
                "order_id": order_id,
                "previous_status": previous_status,
                "status": final_status,
                "service_date": first_service_date,
                "planned_quantity": delivery_quantity_string(planned_quantity),
                "delivered_quantity": delivery_quantity_string(delivered_quantity),
                "remaining_quantity": delivery_quantity_string(remaining_quantity),
                "closed_remainder_quantity": delivery_quantity_string(closed_remainder_quantity),
                "excess_quantity": delivery_quantity_string(excess_quantity),
                "close_remainder": closed_remainder,
                "remaining_id": remaining_id,
                "deliveries": audit_deliveries,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, %order_id, %leistung_id, "audit deliver leistung");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, %order_id, %leistung_id, "commit deliver leistung");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_delivered",
        order_id,
        serde_json::json!({
            "leistung_id": leistung_id,
            "delivered_ids": delivered_ids,
            "remaining_id": remaining_id,
        }),
    )
    .await;
    Json(serde_json::json!({
        "ok": true,
        "planned_quantity": delivery_quantity_string(planned_quantity),
        "delivered_quantity": delivery_quantity_string(delivered_quantity),
        "remaining_quantity": delivery_quantity_string(remaining_quantity),
        "excess_quantity": delivery_quantity_string(excess_quantity),
        "closed_remainder": closed_remainder,
        "remaining_id": remaining_id,
        "delivered_ids": delivered_ids,
    }))
    .into_response()
}

/// The day a service was rendered as staff state it: `None` when nothing was
/// given, never a day still ahead.
fn stated_service_date(
    raw: Option<&str>,
    today: chrono::NaiveDate,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    match chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        Ok(day) if day <= today => Ok(Some(day)),
        Ok(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The service date cannot lie in the future",
        )),
        Err(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid service_date (YYYY-MM-DD)",
        )),
    }
}

/// `POST /orders/{id}/leistungen/{id}/service-date`: corrects (or states for
/// the first time) the day a service marked delivered by hand was rendered
/// (owner 2026-11-29). Only while the service is on no issued invoice — an
/// issued invoice keeps the day it was printed with — and only for a service
/// without a visit or an interpreter report, which is dated by that visit.
async fn set_leistung_service_date(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DeliverLeistungRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let today = crate::app_time::today();
    let service_date = match stated_service_date(body.service_date.as_deref(), today) {
        Ok(Some(day)) => day,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "service_date is required"),
        Err(response) => return response,
    };
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, "begin set service date");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let updated = sqlx::query(
        "UPDATE order_leistungen line
         SET service_date = $3
         FROM order_leistungen previous
         WHERE previous.id = line.id
           AND line.id = $2 AND line.order_id = $1
           AND line.delivered_at IS NOT NULL
           AND line.status IN ('delivered', 'approved')
           AND line.source_interpreter_report_id IS NULL
           AND line.source_medical_appointment_id IS NULL
           AND line.source_service_group_id IS NULL
           AND (line.service_date_to IS NULL OR line.service_date_to >= $3)
           AND NOT EXISTS (
               SELECT 1
               FROM invoice_order_line_allocations allocation
               JOIN invoices invoice ON invoice.id = allocation.invoice_id
               WHERE allocation.order_leistung_id = line.id
                 AND invoice.released_at IS NOT NULL
           )
         RETURNING previous.service_date AS previous_service_date",
    )
    .bind(order_id)
    .bind(leistung_id)
    .bind(service_date)
    .fetch_optional(&mut *transaction)
    .await;
    let previous = match updated {
        Ok(Some(row)) => row
            .try_get::<Option<chrono::NaiveDate>, _>("previous_service_date")
            .unwrap_or_default(),
        Ok(None) => {
            // A service over a period (order basket) keeps its last day: the
            // first day cannot pass it (it failed on the period constraint).
            let after_period = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM order_leistungen
                                WHERE id = $2 AND order_id = $1 AND service_date_to < $3)",
            )
            .bind(order_id)
            .bind(leistung_id)
            .bind(service_date)
            .fetch_one(&mut *transaction)
            .await
            .unwrap_or(false);
            if after_period {
                return coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "service_date_after_period",
                    "The day lies after the last day of the service period: change the period in the basket",
                );
            }
            return err(
                StatusCode::CONFLICT,
                "The service date can be set only for a service delivered by hand that is on no issued invoice",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, %order_id, %leistung_id, "set service date");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "set_order_service_date",
            Some(auth.user_id),
            "order_leistung",
            Some(leistung_id),
            serde_json::json!({
                "order_id": order_id,
                "previous_service_date": previous.map(|day| day.to_string()),
                "service_date": service_date.to_string(),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, %order_id, %leistung_id, "audit set service date");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, %order_id, %leistung_id, "commit set service date");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_delivered",
        order_id,
        serde_json::json!({ "leistung_id": leistung_id }),
    )
    .await;
    Json(serde_json::json!({ "ok": true, "service_date": service_date.to_string() }))
        .into_response()
}

async fn approve_leistung(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, "begin approve leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let approved = sqlx::query(
        "UPDATE order_leistungen SET status = 'approved', approved_by = $3, approved_at = now()
         WHERE id = $2 AND order_id = $1 AND status = 'delivered'",
    )
    .bind(order_id)
    .bind(leistung_id)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await;
    // The status change and its audit row commit together.
    if let Ok(result) = &approved
        && result.rows_affected() > 0
    {
        if let Err(e) = audit::write_in_transaction(
            &mut transaction,
            &audit::domain_event(
                "approve_order_service",
                Some(auth.user_id),
                "order_leistung",
                Some(leistung_id),
                serde_json::json!({
                    "order_id": order_id,
                    "previous_status": "delivered",
                    "status": "approved",
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %e, %order_id, %leistung_id, "audit approve leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, %order_id, %leistung_id, "commit approve leistung");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    match approved {
        Ok(r) if r.rows_affected() > 0 => {
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.leistung_approved",
                order_id,
                serde_json::json!({
                    "leistung_id": leistung_id,
                }),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => err(
            StatusCode::NOT_FOUND,
            "Leistung not found or not in delivered status",
        ),
        Err(e) => {
            tracing::error!(error = %e, "approve leistung");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

/// Who may cancel order services: `orders.edit` (CEO, PM) and billing
/// (`invoices.finance`); a service a released invoice bills needs the finance
/// role, because its cancellation issues a credit note (decision 2026-09-29).
fn can_cancel_order_services(auth: &AuthUser) -> bool {
    auth.role.can(Capability::OrdersEdit) || auth.role.can(Capability::InvoicesFinance)
}

/// What cancelling a service involves: its status, the draft invoices that
/// reserve it and the credit notes it would issue (confirm dialog).
async fn leistung_cancellation_preview(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !can_cancel_order_services(&auth) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "acquire cancellation preview");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    match service_reversal::preview_order_service_reversal(&mut conn, leistung_id).await {
        Ok(Some(preview)) if preview.order_id == order_id => {
            let mut body = preview.to_json();
            if let Some(map) = body.as_object_mut() {
                map.insert(
                    "can_issue_credit_note".to_string(),
                    serde_json::json!(service_reversal::can_issue_credit_notes(&auth)),
                );
                // The prepayment stays when a service goes; the dialog says
                // that it would then exceed the order total (R3-12).
                match sqlx::query(
                    r#"SELECT prepayment_amount,
                              COALESCE(order_service_total_gross(id), 0) AS total
                       FROM orders
                       WHERE id = $1 AND prepayment_required"#,
                )
                .bind(order_id)
                .fetch_optional(&mut *conn)
                .await
                {
                    Ok(Some(row)) => {
                        let prepayment = row
                            .try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount")
                            .unwrap_or_default();
                        let total = row
                            .try_get::<rust_decimal::Decimal, _>("total")
                            .unwrap_or_default();
                        let new_total = if preview.status == "cancelled" {
                            total
                        } else {
                            total - preview.line_gross
                        };
                        if let Some(prepayment) = prepayment.filter(|amount| *amount > new_total) {
                            map.insert(
                                "prepayment_above_total".to_string(),
                                serde_json::json!({
                                    "prepayment": money::money_string(prepayment),
                                    "new_total": money::money_string(new_total),
                                }),
                            );
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        tracing::error!(%error, %order_id, "load prepayment for cancellation preview");
                    }
                }
            }
            Json(body).into_response()
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Order service not found"),
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "order service cancellation preview");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

/// Staff cancel a service line with a reason. A planned, delivered or
/// approved line that no released invoice bills is simply cancelled; a line
/// a released invoice bills is cancelled together with a credit note for it
/// (finance roles, `issue_credit_note: true`); a line on a draft invoice is
/// refused until the draft is cancelled (owner decision 2026-09-29). The line
/// is kept with who, when and why; it no longer counts for quotes, invoices
/// or the order completion gate. On an order the client signed the line
/// leaves the signed terms: it needs `confirm_signature_reset`, which resets
/// the order signatures (QA 2026-10-31, `client_terms.rs`). Cancellations that
/// follow an appointment or a concierge service keep the signature, and so
/// does the storno of a billing actual (delivered, approved or invoiced, an
/// interpreter report's or amendment's line, a basket item: PROD 2026-12-10).
async fn cancel_leistung(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, leistung_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CancelLeistungRequest>,
) -> axum::response::Response {
    if !can_cancel_order_services(&auth) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let reason = body.reason.as_deref().map(str::trim).unwrap_or_default();
    if !service_reversal::is_valid_reason(reason) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancellation reason of 3 to 1000 characters is required",
        );
    }
    match can_access_order(&state, &auth, order_id, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "begin cancel order service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel order service",
            );
        }
    };
    let terms_before = match client_terms::lock_before(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "lock order terms to cancel a service");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel order service",
            );
        }
    };
    let leistung_sql = format!(
        "SELECT line.order_id, line.status,
                (line.basket_added_at IS NOT NULL AND line.is_cost_passthrough) AS basket_outlay,
                {billing_actual} AS billing_actual
         FROM order_leistungen line WHERE line.id = $1",
        billing_actual = client_terms::BILLING_ACTUAL_LINE_SQL,
    );
    let leistung_row = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&leistung_sql))
        .bind(leistung_id)
        .fetch_optional(&mut *transaction)
        .await
    {
        Ok(Some(row)) if row.try_get::<Uuid, _>("order_id").ok() == Some(order_id) => row,
        Ok(_) => return err(StatusCode::NOT_FOUND, "Order service not found"),
        Err(error) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "load order service to cancel");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel order service",
            );
        }
    };
    let leistung_status = leistung_row
        .try_get::<String, _>("status")
        .unwrap_or_default();
    // A Kostenübernahme of the basket filed a supplier invoice: only the
    // basket removes both together. Cancelled here, the supplier invoice
    // stayed active and came back as a cost to re-bill.
    if matches!(leistung_status.as_str(), "delivered" | "approved")
        && leistung_row
            .try_get::<bool, _>("basket_outlay")
            .unwrap_or(false)
    {
        return coded_err(
            StatusCode::CONFLICT,
            "basket_outlay_cancel_in_basket",
            "A Kostenübernahme is removed in the order basket, together with its supplier invoice",
        );
    }
    let allows_closed_order_credit_reversal =
        leistung_status == "invoiced" && body.issue_credit_note.unwrap_or(false);
    if !allows_closed_order_credit_reversal
        && let Err(resp) = ensure_order_steps_open(&state, order_id).await
    {
        return resp;
    }
    let mut reversal = match service_reversal::reverse_order_service_in_tx(
        &mut transaction,
        &service_reversal::ReverseServiceRequest {
            leistung_id,
            reason,
            allow_credit_note: body.issue_credit_note.unwrap_or(false),
            actor: &auth,
            origin: "order_service",
            origin_id: None,
        },
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(error) = sync_order_total_estimated(&mut transaction, order_id).await {
        tracing::error!(error = %error, %order_id, %leistung_id, "sync order total after a cancelled service");
        drop(transaction);
        reversal.discard_documents().await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to cancel order service",
        );
    }
    // The storno of a billing actual (a delivered, approved or invoiced line,
    // an interpreter report's or amendment's line, a basket item) corrects
    // the billing, not the terms the client signed: the signature and the
    // order documents stay (PROD 2026-12-10, `client_terms.rs`).
    let terms_result = if leistung_row
        .try_get::<bool, _>("billing_actual")
        .unwrap_or(false)
    {
        client_terms::keep_signature_for_actual(
            &mut transaction,
            order_id,
            &terms_before,
            Some(auth.user_id),
            leistung_id,
            "keep_order_client_signature_on_service_cancellation",
        )
        .await
        .map(|()| client_terms::TermsChange::Unchanged)
        .map_err(client_terms::TermsError::Database)
    } else {
        client_terms::settle(
            &mut transaction,
            order_id,
            &terms_before,
            body.confirm_signature_reset,
            Some(auth.user_id),
            "order_service_cancellation",
        )
        .await
    };
    let terms_change = match terms_result {
        Ok(change) => change,
        // The refused cancellation rolls back, with any credit note it issued.
        Err(client_terms::TermsError::Refused(response)) => {
            drop(transaction);
            reversal.discard_documents().await;
            return response;
        }
        Err(client_terms::TermsError::Database(error)) => {
            tracing::error!(error = %error, %order_id, %leistung_id, "check signed order terms to cancel a service");
            drop(transaction);
            reversal.discard_documents().await;
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel order service",
            );
        }
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, %order_id, %leistung_id, "commit cancel order service");
        reversal.discard_documents().await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to cancel order service",
        );
    }
    reversal.publish(&state, auth.user_id).await;

    let mut response = reversal.to_json();
    if let Some(map) = response.as_object_mut() {
        map.insert("cancelled_by".to_string(), serde_json::json!(auth.user_id));
        map.insert(
            "signature_reset".to_string(),
            serde_json::json!(terms_change.signature_reset()),
        );
    }
    Json(response).into_response()
}

async fn validate_provider_doctor_context(
    state: &AppState,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    match (provider_id, doctor_id) {
        (None, Some(_)) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "doctor_id requires provider_id",
        )),
        (Some(provider_id), Some(doctor_id)) => {
            let row = sqlx::query(
                r#"SELECT doctor_id
                   FROM provider_doctor_links
                   WHERE provider_id = $1 AND doctor_id = $2"#,
            )
                .bind(provider_id)
                .bind(doctor_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to validate provider doctor");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate provider doctor")
                })?;

            if row.is_some() {
                Ok(())
            } else {
                Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Doctor does not belong to provider",
                ))
            }
        }
        (Some(provider_id), None) => {
            let row = sqlx::query("SELECT id FROM providers WHERE id = $1")
                .bind(provider_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, provider_id = %provider_id, "Failed to validate provider");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate provider")
                })?;

            if row.is_some() {
                Ok(())
            } else {
                Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found"))
            }
        }
        (None, None) => Ok(()),
    }
}

async fn resolve_external_document_id_for_leistung(
    state: &AppState,
    order_id: Uuid,
    is_cost_passthrough: bool,
    requested_document_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    if let Some(document_id) = requested_document_id {
        let exists = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                    SELECT 1
                    FROM documents
                    WHERE id = $1
                      AND order_id = $2
                      AND status <> 'archived'
                      AND file_deleted_at IS NULL
               )"#,
        )
        .bind(document_id)
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, order_id = %order_id, document_id = %document_id, "validate order supporting document");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate supporting document",
            )
        })?;

        if !exists {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Supporting document must belong to the same order and stay active",
            ));
        }

        return Ok(Some(document_id));
    }

    if !is_cost_passthrough {
        return Ok(None);
    }

    let candidates = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT d.id
           FROM documents d
           WHERE d.order_id = $1
             AND d.status <> 'archived'
             AND d.file_deleted_at IS NULL
             AND (
                    lower(COALESCE(d.art, '')) IN ('receipt', 'payment_proof', 'invoice')
                 OR lower(COALESCE(d.category, '')) IN ('receipt', 'payment', 'invoice')
                 OR lower(COALESCE(d.auto_name, '')) LIKE ANY($2)
                 OR lower(COALESCE(d.original_filename, '')) LIKE ANY($2)
             )
           ORDER BY d.created_at DESC
           LIMIT 2"#,
    )
    .bind(order_id)
    .bind(vec![
        "%receipt%".to_string(),
        "%payment proof%".to_string(),
        "%invoice%".to_string(),
        "%beleg%".to_string(),
        "%rechnung%".to_string(),
        "%quittung%".to_string(),
    ])
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_id = %order_id, "load supporting document candidates");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve supporting document",
        )
    })?;

    if candidates.len() == 1 {
        Ok(candidates.into_iter().next())
    } else {
        Ok(None)
    }
}

async fn resolve_external_invoice_notification_recipients(
    state: &AppState,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let billing_users = sqlx::query_scalar(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role = 'billing'
           ORDER BY created_at"#,
    )
    .fetch_all(&state.db)
    .await?;

    if !billing_users.is_empty() {
        return Ok(billing_users);
    }

    let fallback = sqlx::query_scalar(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role IN ('ceo', 'ceo_assistant')
           ORDER BY CASE role
               WHEN 'ceo' THEN 0
               ELSE 1
           END,
           created_at
           LIMIT 1"#,
    )
    .fetch_optional(&state.db)
    .await?;

    Ok(fallback.into_iter().collect())
}

pub async fn run_external_invoice_deadline_scheduler_once(
    state: &AppState,
) -> Result<ExternalInvoiceDeadlineRunSummary, sqlx::Error> {
    let today = crate::app_time::today();
    let mut summary = ExternalInvoiceDeadlineRunSummary::default();
    let recipients = resolve_external_invoice_notification_recipients(state).await?;

    let candidates = sqlx::query(
        r#"SELECT ei.id, ei.order_id, ei.patient_id, ei.external_invoice_number, ei.due_date,
                  ei.amount_gross, ei.currency, o.order_number,
                  COALESCE(provider.name, ei.supplier_name) AS supplier_name
           FROM external_invoices ei
           -- Company invoices carry no order; they are tracked in company finance.
           LEFT JOIN orders o ON o.id = ei.order_id
           LEFT JOIN providers provider ON provider.id = ei.provider_id
           WHERE ei.due_date IS NOT NULL
             AND ei.due_date < $1
             AND ei.status = 'approved'
           ORDER BY ei.due_date, ei.created_at"#,
    )
    .bind(today)
    .fetch_all(&state.db)
    .await?;

    for row in candidates {
        let external_invoice_id: Uuid = row.try_get("id").unwrap_or_default();
        let order_id: Option<Uuid> = row.try_get("order_id").unwrap_or_default();
        let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
        let external_invoice_number: String =
            row.try_get("external_invoice_number").unwrap_or_default();
        // The notification opens the order, or the invoice in company finance.
        let (entity_type, entity_id) = match order_id {
            Some(order_id) => ("order", order_id),
            None => ("external_invoice", external_invoice_id),
        };
        let due_date: chrono::NaiveDate = row.try_get("due_date").unwrap_or(today);
        let amount_gross: rust_decimal::Decimal = row
            .try_get("amount_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO);
        let currency: String = row
            .try_get("currency")
            .unwrap_or_else(|_| "EUR".to_string());
        let subject = row
            .try_get::<Option<String>, _>("order_number")
            .unwrap_or_default()
            .or(row.try_get("supplier_name").unwrap_or_default())
            .unwrap_or_else(|| external_invoice_number.clone());

        // The status change and its audit row commit together.
        let mut transaction = state.db.begin().await?;
        let result = sqlx::query(
            r#"UPDATE external_invoices
               SET status = 'overdue'
               WHERE id = $1
                 AND status = 'approved'"#,
        )
        .bind(external_invoice_id)
        .execute(&mut *transaction)
        .await?;

        if result.rows_affected() == 0 {
            continue;
        }
        audit::write_in_transaction(
            &mut transaction,
            &audit::domain_event(
                "auto_mark_external_invoice_overdue".to_string(),
                None,
                entity_type,
                Some(entity_id),
                serde_json::json!({
                    "external_invoice_id": external_invoice_id,
                    "external_invoice_number": external_invoice_number,
                    "patient_id": patient_id,
                    "due_date": due_date.to_string(),
                    "previous_status": "approved",
                    "status": "overdue",
                }),
            ),
        )
        .await?;
        transaction.commit().await?;

        summary.overdue_marked += result.rows_affected();

        for recipient_id in &recipients {
            let notification_row = sqlx::query(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   VALUES ($1, $2, $3, $4, $5, $6)
                   RETURNING id, user_id"#,
            )
            .bind(recipient_id)
            .bind("external_invoice_overdue")
            .bind(format!("External invoice overdue for {subject}"))
            .bind(format!(
                "External invoice {} became overdue on {} ({} {}).",
                external_invoice_number,
                due_date,
                amount_gross,
                currency
            ))
            .bind(entity_type)
            .bind(entity_id)
            .fetch_one(&state.db)
            .await?;
            let notification_id: Uuid = notification_row.try_get("id").unwrap_or_default();
            let user_id: Uuid = notification_row.try_get("user_id").unwrap_or_default();
            if !notification_id.is_nil() && !user_id.is_nil() {
                crate::realtime::publish_notification_event(
                    state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": entity_type,
                        "entity_id": entity_id,
                    }),
                )
                .await;
            }
            summary.notifications_created += 1;
        }

        let Some(order_id) = order_id else {
            continue;
        };
        crate::realtime::publish_order_event(
            state,
            None,
            "order.external_invoice_overdue",
            order_id,
            serde_json::json!({
                "external_invoice_id": external_invoice_id,
                "external_invoice_number": external_invoice_number,
                "patient_id": patient_id,
                "due_date": due_date.to_string(),
            }),
        )
        .await;
    }

    Ok(summary)
}

pub fn spawn_external_invoice_deadline_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            EXTERNAL_INVOICE_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;

        loop {
            interval.tick().await;
            match run_external_invoice_deadline_scheduler_once(&state).await {
                Ok(summary) => {
                    if summary.overdue_marked > 0 || summary.notifications_created > 0 {
                        tracing::info!(
                            overdue_marked = summary.overdue_marked,
                            notifications_created = summary.notifications_created,
                            "External invoice deadline scheduler applied updates"
                        );
                    }
                }
                Err(error) => {
                    tracing::error!(error = %error, "External invoice deadline scheduler failed");
                }
            }
        }
    });
}

#[derive(Deserialize)]
struct CreateOrderAmendmentRequest {
    delta_amount: String,
    agreed_note: String,
    currency: Option<String>,
    vat_treatment: Option<String>,
}

#[derive(Deserialize)]
struct DecideOrderAmendmentRequest {
    decision: String,
    note: Option<String>,
    /// VAT treatment of a pending amendment proposed before it was recorded.
    vat_treatment: Option<String>,
}

#[derive(Deserialize)]
struct BillOrderAmendmentRequest {
    vat_treatment: Option<String>,
}

const ORDER_AMENDMENT_SELECT: &str =
    "SELECT a.id, a.order_id, a.delta_amount, a.currency, a.agreed_note, a.status,
            a.requested_by, a.decided_by, a.decided_at, a.decision_note, a.created_at,
            a.vat_treatment, a.vat_rate, a.is_cost_passthrough,
            line.id AS order_leistung_id, line.status AS order_leistung_status
     FROM order_amendments a
     LEFT JOIN order_leistungen line ON line.source_order_amendment_id = a.id";

/// How an amended amount is taxed. Tax profile keys resolve to the active
/// profile's rate; a pass-through cost carries no VAT.
const ORDER_AMENDMENT_VAT_TREATMENTS: [&str; 4] = [
    "standard_vat",
    "termin_fee_0",
    "vat_exempt_0",
    "cost_passthrough",
];

fn normalize_amendment_vat_treatment(
    value: Option<&str>,
) -> Result<Option<&'static str>, axum::response::Response> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    ORDER_AMENDMENT_VAT_TREATMENTS
        .into_iter()
        .find(|treatment| *treatment == value)
        .map(Some)
        .ok_or_else(|| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid vat_treatment"))
}

/// VAT of an amendment's billing line, fixed when the amendment is proposed.
struct AmendmentVat {
    treatment: &'static str,
    vat_rate: rust_decimal::Decimal,
    is_cost_passthrough: bool,
    tax_profile_id: Option<Uuid>,
}

async fn resolve_amendment_vat(
    conn: &mut sqlx::PgConnection,
    treatment: &'static str,
) -> Result<AmendmentVat, sqlx::Error> {
    if treatment == "cost_passthrough" {
        // «Durchlaufender Posten 0 %» (owner 2026-11-19).
        let profile = line_tax::pass_through_profile(&mut *conn).await?;
        return Ok(AmendmentVat {
            treatment,
            vat_rate: rust_decimal::Decimal::ZERO,
            is_cost_passthrough: true,
            tax_profile_id: profile.map(|profile| profile.id),
        });
    }
    let profile = sqlx::query(
        r#"SELECT id, vat_rate
           FROM tax_profiles
           WHERE profile_key = $1
             AND is_active
             AND valid_from <= CURRENT_DATE
             AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)
           LIMIT 1"#,
    )
    .bind(treatment)
    .fetch_optional(&mut *conn)
    .await?;
    let fallback_rate = if treatment == "standard_vat" {
        rust_decimal::Decimal::new(19, 0)
    } else {
        rust_decimal::Decimal::ZERO
    };
    Ok(match profile {
        Some(row) => AmendmentVat {
            treatment,
            vat_rate: row
                .try_get::<rust_decimal::Decimal, _>("vat_rate")
                .unwrap_or(fallback_rate)
                .round_commercial(2),
            is_cost_passthrough: false,
            tax_profile_id: row.try_get::<Uuid, _>("id").ok(),
        },
        None => AmendmentVat {
            treatment,
            vat_rate: fallback_rate,
            is_cost_passthrough: false,
            tax_profile_id: None,
        },
    })
}

/// The VAT already recorded on an amendment row, if any.
fn stored_amendment_vat(row: &sqlx::postgres::PgRow) -> Option<AmendmentVat> {
    let treatment = row
        .try_get::<Option<String>, _>("vat_treatment")
        .ok()
        .flatten()?;
    let treatment = ORDER_AMENDMENT_VAT_TREATMENTS
        .into_iter()
        .find(|known| *known == treatment)?;
    Some(AmendmentVat {
        treatment,
        vat_rate: row
            .try_get::<Option<rust_decimal::Decimal>, _>("vat_rate")
            .ok()
            .flatten()
            .unwrap_or(rust_decimal::Decimal::ZERO),
        is_cost_passthrough: row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false),
        tax_profile_id: row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .ok()
            .flatten(),
    })
}

fn order_amendment_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    let delta = row
        .try_get::<rust_decimal::Decimal, _>("delta_amount")
        .unwrap_or_default();
    let order_leistung_id = row
        .try_get::<Option<Uuid>, _>("order_leistung_id")
        .unwrap_or_default();
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_else(|_| Uuid::nil()),
        "delta_amount": delta.to_string(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
        "agreed_note": row.try_get::<String, _>("agreed_note").unwrap_or_default(),
        "status": status,
        "requested_by": row.try_get::<Uuid, _>("requested_by").unwrap_or_else(|_| Uuid::nil()),
        "decided_by": row.try_get::<Option<Uuid>, _>("decided_by").unwrap_or_default(),
        "decided_at": row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("decided_at")
            .unwrap_or_default()
            .map(|value| value.to_rfc3339()),
        "decision_note": row.try_get::<Option<String>, _>("decision_note").unwrap_or_default(),
        "created_at": row
            .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            .ok()
            .map(|value| value.to_rfc3339()),
        "vat_treatment": row.try_get::<Option<String>, _>("vat_treatment").unwrap_or_default(),
        "vat_rate": row
            .try_get::<Option<rust_decimal::Decimal>, _>("vat_rate")
            .unwrap_or_default()
            .map(|value| value.normalize().to_string()),
        "is_cost_passthrough": row.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
        "order_leistung_id": order_leistung_id,
        "order_leistung_status": row.try_get::<Option<String>, _>("order_leistung_status").unwrap_or_default(),
        // Approved before approvals created billing lines: can still be billed.
        "billable": status == "approved"
            && order_leistung_id.is_none()
            && delta > rust_decimal::Decimal::ZERO,
    })
}

async fn load_order_amendment_json(state: &AppState, amendment_id: Uuid) -> serde_json::Value {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "{ORDER_AMENDMENT_SELECT} WHERE a.id = $1"
    )))
    .bind(amendment_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|row| order_amendment_json(&row))
    .unwrap_or(serde_json::Value::Null)
}

/// The order total shown everywhere: gross of the services that are not
/// cancelled, or the stored estimate while the order has no services.
async fn load_order_total_estimated(state: &AppState, order_id: Uuid) -> Option<String> {
    sqlx::query_scalar::<_, Option<rust_decimal::Decimal>>(
        "SELECT COALESCE(order_service_total_gross(id), total_estimated) FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .ok()
    .flatten()
    .map(money::money_string)
}

/// Keeps the stored order estimate equal to the gross of its services after
/// a service line was added or cancelled outside a quote.
pub(crate) async fn sync_order_total_estimated(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE orders
           SET total_estimated = COALESCE(order_service_total_gross(id), total_estimated),
               updated_at = now()
           WHERE id = $1
             AND total_estimated IS DISTINCT FROM COALESCE(order_service_total_gross(id), total_estimated)"#,
    )
    .bind(order_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Why an order cannot take a billable amendment right now, if so. Locks the
/// order row for the rest of the caller's transaction.
async fn lock_order_for_amendment(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
) -> Result<Result<(Uuid, String), &'static str>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT o.status, o.intake_state, UPPER(o.currency) AS currency,
                  COALESCE(o.patient_id, l.converted_patient_id) AS patient_id
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1
           FOR UPDATE OF o"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Err("Order not found"));
    };
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    if matches!(status.as_str(), "cancelled" | "completed") {
        return Ok(Err(
            "Amount amendments are closed for a cancelled or completed order",
        ));
    }
    if row.try_get::<String, _>("intake_state").unwrap_or_default() == "draft" {
        return Ok(Err(
            "Complete the order preparation before amending the order amount",
        ));
    }
    let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return Ok(Err(
            "Order must be linked to a patient before an amendment is billed",
        ));
    };
    Ok(Ok((
        patient_id,
        row.try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
    )))
}

/// Adds the billable service line of an approved amendment: one unit whose
/// gross is the approved delta, taxed as recorded on the amendment, already
/// approved (the second person's approval is the approval). The next quote of
/// the order, and every invoice from it, includes the line.
#[allow(clippy::too_many_arguments)]
async fn insert_amendment_billing_line(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
    patient_id: Uuid,
    amendment_id: Uuid,
    approver_id: Uuid,
    delta: rust_decimal::Decimal,
    currency: &str,
    agreed_note: &str,
    vat: &AmendmentVat,
    note: &str,
) -> Result<Uuid, sqlx::Error> {
    let unit_price = money::net_for_gross(delta, vat.vat_rate);
    let agreed: String = agreed_note.trim().chars().take(300).collect();
    let description = format!("Anpassung: {agreed}");
    sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, status, delivered_at, approved_by, approved_at, notes,
                tax_profile_id, vat_source, source_order_amendment_id
           ) VALUES (
                $1, $2, $3, 1, $4, $5, $6,
                $7, 'approved', now(), $8, now(), $9,
                $10, $11, $12
           )
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(description)
    .bind(unit_price)
    .bind(currency)
    .bind(vat.vat_rate)
    .bind(vat.is_cost_passthrough)
    .bind(approver_id)
    .bind(note)
    .bind(vat.tax_profile_id)
    .bind(if vat.tax_profile_id.is_some() {
        "tax_profile"
    } else {
        "manual"
    })
    .bind(amendment_id)
    .fetch_one(&mut *conn)
    .await
}

/// List an order's amount amendments, newest first (#10).
async fn list_order_amendments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }
    if let Err(e) = require_full_order_read(&auth) {
        return e;
    }
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found").await {
        return resp;
    }
    match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{ORDER_AMENDMENT_SELECT} WHERE a.order_id = $1 ORDER BY a.created_at DESC"
    )))
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(rows.iter().map(order_amendment_json).collect::<Vec<_>>()).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "list order amendments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list amendments",
            )
        }
    }
}

/// Propose an amount increase for an order, recording WHAT was agreed with
/// the patient and how the amount is taxed. It stays `pending` (not billed,
/// not part of the order total) until another person approves it — see
/// [`decide_order_amendment`] (#10). A reduction is not an amendment: the
/// service line is changed or cancelled, or an issued invoice is credited.
async fn create_order_amendment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<CreateOrderAmendmentRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }

    let Ok(delta) = body.delta_amount.trim().parse::<rust_decimal::Decimal>() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid delta_amount");
    };
    if delta == rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "delta_amount must be non-zero",
        );
    }
    if delta < rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "An amendment raises the order amount; reduce or cancel the service line, or credit the invoice instead",
        );
    }
    if delta.round_cents() != delta {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "delta_amount must have at most two decimal places",
        );
    }
    let agreed_note = body.agreed_note.trim();
    if agreed_note.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "agreed_note is required (what was agreed with the patient)",
        );
    }
    let treatment = match normalize_amendment_vat_treatment(body.vat_treatment.as_deref()) {
        Ok(Some(value)) => value,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "vat_treatment is required (how the amended amount is taxed)",
            );
        }
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found").await {
        return resp;
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %order_id, "create order amendment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create amendment",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };
    let order_currency = match lock_order_for_amendment(&mut tx, order_id).await {
        Ok(Ok((_, currency))) => currency,
        Ok(Err("Order not found")) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Ok(Err(message)) => return err(StatusCode::CONFLICT, message),
        Err(e) => return failed(e),
    };
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_uppercase)
        .unwrap_or_else(|| order_currency.clone());
    if currency != order_currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Amendment currency must match the order currency",
        );
    }
    let vat = match resolve_amendment_vat(&mut tx, treatment).await {
        Ok(value) => value,
        Err(e) => return failed(e),
    };

    let amendment_id = match sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO order_amendments (
             order_id, delta_amount, currency, agreed_note, requested_by,
             vat_treatment, vat_rate, is_cost_passthrough, tax_profile_id
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(order_id)
    .bind(delta)
    .bind(&currency)
    .bind(agreed_note)
    .bind(auth.user_id)
    .bind(vat.treatment)
    .bind(vat.vat_rate)
    .bind(vat.is_cost_passthrough)
    .bind(vat.tax_profile_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(e) => return failed(e),
    };
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "create_order_amendment",
            Some(auth.user_id),
            "order",
            Some(order_id),
            serde_json::json!({
                "amendment_id": amendment_id,
                "status": "pending",
                "delta_amount": delta.to_string(),
                "currency": currency,
                "vat_treatment": vat.treatment,
                "vat_rate": vat.vat_rate.normalize().to_string(),
            }),
        ),
    )
    .await
    {
        return failed(e);
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }

    (
        StatusCode::CREATED,
        Json(load_order_amendment_json(&state, amendment_id).await),
    )
        .into_response()
}

/// Approve or reject a pending amendment. Approval must come from someone
/// other than the requester (the "under approval" rule) and adds the approved
/// delta as a billable service line, so the order total, the next quote and
/// its invoices include it; rejection leaves the order untouched (#10).
async fn decide_order_amendment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, amendment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DecideOrderAmendmentRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }

    let decision = match body.decision.trim() {
        "approve" => "approved",
        "reject" => "rejected",
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "decision must be 'approve' or 'reject'",
            );
        }
    };
    let requested_treatment = match normalize_amendment_vat_treatment(body.vat_treatment.as_deref())
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found").await {
        return resp;
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %order_id, %amendment_id, "decide order amendment");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };

    // The order first, then the amendment: the same lock order as a billing
    // line created later for an already approved amendment.
    let order_lock = if decision == "approved" {
        match lock_order_for_amendment(&mut tx, order_id).await {
            Ok(value) => Some(value),
            Err(e) => return failed(e),
        }
    } else {
        None
    };

    let existing = match sqlx::query(
        "SELECT status, delta_amount, requested_by, currency, agreed_note,
                vat_treatment, vat_rate, is_cost_passthrough, tax_profile_id
         FROM order_amendments WHERE id = $1 AND order_id = $2 FOR UPDATE",
    )
    .bind(amendment_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Amendment not found"),
        Err(e) => return failed(e),
    };

    let status: String = existing.try_get("status").unwrap_or_default();
    if status != "pending" {
        return err(StatusCode::CONFLICT, "Amendment has already been decided");
    }
    let requested_by: Uuid = existing
        .try_get("requested_by")
        .unwrap_or_else(|_| Uuid::nil());
    if decision == "approved" && requested_by == auth.user_id {
        return err(
            StatusCode::FORBIDDEN,
            "An amendment must be approved by someone other than its requester",
        );
    }
    let delta: rust_decimal::Decimal = existing.try_get("delta_amount").unwrap_or_default();

    let mut billing_line: Option<(Uuid, AmendmentVat)> = None;
    if decision == "approved" {
        let (patient_id, order_currency) = match order_lock {
            Some(Ok(value)) => value,
            Some(Err("Order not found")) => {
                return err(StatusCode::NOT_FOUND, "Order not found");
            }
            Some(Err(message)) => return err(StatusCode::CONFLICT, message),
            None => return failed(sqlx::Error::RowNotFound),
        };
        if delta <= rust_decimal::Decimal::ZERO {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "An amendment raises the order amount; reduce or cancel the service line, or credit the invoice instead",
            );
        }
        let currency = existing
            .try_get::<String, _>("currency")
            .unwrap_or_default()
            .to_uppercase();
        if currency != order_currency {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Amendment currency must match the order currency",
            );
        }
        let vat = match stored_amendment_vat(&existing) {
            Some(value) => value,
            None => {
                let Some(treatment) = requested_treatment else {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "vat_treatment is required (how the amended amount is taxed)",
                    );
                };
                let vat = match resolve_amendment_vat(&mut tx, treatment).await {
                    Ok(value) => value,
                    Err(e) => return failed(e),
                };
                if let Err(e) = sqlx::query(
                    "UPDATE order_amendments
                     SET vat_treatment = $2, vat_rate = $3, is_cost_passthrough = $4, tax_profile_id = $5
                     WHERE id = $1",
                )
                .bind(amendment_id)
                .bind(vat.treatment)
                .bind(vat.vat_rate)
                .bind(vat.is_cost_passthrough)
                .bind(vat.tax_profile_id)
                .execute(&mut *tx)
                .await
                {
                    return failed(e);
                }
                vat
            }
        };
        let agreed_note: String = existing.try_get("agreed_note").unwrap_or_default();
        let line_id = match insert_amendment_billing_line(
            &mut tx,
            order_id,
            patient_id,
            amendment_id,
            auth.user_id,
            delta,
            &currency,
            &agreed_note,
            &vat,
            "Genehmigte Betragsänderung",
        )
        .await
        {
            Ok(id) => id,
            Err(e) => return failed(e),
        };
        billing_line = Some((line_id, vat));
    }

    let decision_result = match sqlx::query(
        "UPDATE order_amendments
         SET status = $3, decided_by = $4, decided_at = now(), decision_note = $5
         WHERE id = $1 AND order_id = $2 AND status = 'pending'",
    )
    .bind(amendment_id)
    .bind(order_id)
    .bind(decision)
    .bind(auth.user_id)
    .bind(
        body.note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
    )
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result,
        Err(e) => return failed(e),
    };
    if decision_result.rows_affected() != 1 {
        return err(StatusCode::CONFLICT, "Amendment has already been decided");
    }

    if billing_line.is_some()
        && let Err(e) = sync_order_total_estimated(&mut tx, order_id).await
    {
        return failed(e);
    }

    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "decide_order_amendment",
            Some(auth.user_id),
            "order",
            Some(order_id),
            serde_json::json!({
                "amendment_id": amendment_id,
                "decision": decision,
                "previous_status": status,
                "delta_amount": delta.to_string(),
                "order_leistung_id": billing_line.as_ref().map(|(id, _)| *id),
                "vat_treatment": billing_line.as_ref().map(|(_, vat)| vat.treatment),
                "vat_rate": billing_line
                    .as_ref()
                    .map(|(_, vat)| vat.vat_rate.normalize().to_string()),
            }),
        ),
    )
    .await
    {
        return failed(e);
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }

    if let Some((line_id, _)) = billing_line.as_ref() {
        crate::realtime::publish_order_event(
            &state,
            Some(auth.user_id),
            "order.leistung_added",
            order_id,
            serde_json::json!({ "leistung_id": line_id, "amendment_id": amendment_id }),
        )
        .await;
    }

    Json(serde_json::json!({
        "amendment": load_order_amendment_json(&state, amendment_id).await,
        "order_total_estimated": load_order_total_estimated(&state, order_id).await,
        "order_leistung_id": billing_line.as_ref().map(|(id, _)| *id),
    }))
    .into_response()
}

/// Bill an amendment that was approved before approvals created billing
/// lines: adds its service line now, taxed as chosen here (or as recorded).
/// Explicit, so an amount that staff already billed by hand is not billed
/// twice.
async fn bill_order_amendment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, amendment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<BillOrderAmendmentRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    let requested_treatment = match normalize_amendment_vat_treatment(body.vat_treatment.as_deref())
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found").await {
        return resp;
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %order_id, %amendment_id, "bill order amendment");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };
    let (patient_id, order_currency) = match lock_order_for_amendment(&mut tx, order_id).await {
        Ok(Ok(value)) => value,
        Ok(Err("Order not found")) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Ok(Err(message)) => return err(StatusCode::CONFLICT, message),
        Err(e) => return failed(e),
    };
    let existing = match sqlx::query(
        "SELECT a.status, a.delta_amount, a.currency, a.agreed_note,
                a.vat_treatment, a.vat_rate, a.is_cost_passthrough, a.tax_profile_id,
                EXISTS (SELECT 1 FROM order_leistungen line
                        WHERE line.source_order_amendment_id = a.id) AS billed
         FROM order_amendments a
         WHERE a.id = $1 AND a.order_id = $2
         FOR UPDATE OF a",
    )
    .bind(amendment_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Amendment not found"),
        Err(e) => return failed(e),
    };
    if existing.try_get::<String, _>("status").unwrap_or_default() != "approved" {
        return err(
            StatusCode::CONFLICT,
            "Only an approved amendment can be billed",
        );
    }
    if existing.try_get::<bool, _>("billed").unwrap_or(false) {
        return err(StatusCode::CONFLICT, "Amendment has already been billed");
    }
    let delta: rust_decimal::Decimal = existing.try_get("delta_amount").unwrap_or_default();
    if delta <= rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "An amendment raises the order amount; reduce or cancel the service line, or credit the invoice instead",
        );
    }
    let currency = existing
        .try_get::<String, _>("currency")
        .unwrap_or_default()
        .to_uppercase();
    if currency != order_currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Amendment currency must match the order currency",
        );
    }
    let vat = match stored_amendment_vat(&existing) {
        Some(value) => value,
        None => {
            let Some(treatment) = requested_treatment else {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "vat_treatment is required (how the amended amount is taxed)",
                );
            };
            let vat = match resolve_amendment_vat(&mut tx, treatment).await {
                Ok(value) => value,
                Err(e) => return failed(e),
            };
            if let Err(e) = sqlx::query(
                "UPDATE order_amendments
                 SET vat_treatment = $2, vat_rate = $3, is_cost_passthrough = $4, tax_profile_id = $5
                 WHERE id = $1",
            )
            .bind(amendment_id)
            .bind(vat.treatment)
            .bind(vat.vat_rate)
            .bind(vat.is_cost_passthrough)
            .bind(vat.tax_profile_id)
            .execute(&mut *tx)
            .await
            {
                return failed(e);
            }
            vat
        }
    };
    let agreed_note: String = existing.try_get("agreed_note").unwrap_or_default();
    let line_id = match insert_amendment_billing_line(
        &mut tx,
        order_id,
        patient_id,
        amendment_id,
        auth.user_id,
        delta,
        &currency,
        &agreed_note,
        &vat,
        "Nachträglich abgerechnete genehmigte Betragsänderung",
    )
    .await
    {
        Ok(id) => id,
        Err(e) => return failed(e),
    };
    if let Err(e) = sync_order_total_estimated(&mut tx, order_id).await {
        return failed(e);
    }
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "bill_order_amendment",
            Some(auth.user_id),
            "order",
            Some(order_id),
            serde_json::json!({
                "amendment_id": amendment_id,
                "delta_amount": delta.to_string(),
                "order_leistung_id": line_id,
                "vat_treatment": vat.treatment,
                "vat_rate": vat.vat_rate.normalize().to_string(),
            }),
        ),
    )
    .await
    {
        return failed(e);
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }

    crate::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_added",
        order_id,
        serde_json::json!({ "leistung_id": line_id, "amendment_id": amendment_id }),
    )
    .await;

    Json(serde_json::json!({
        "amendment": load_order_amendment_json(&state, amendment_id).await,
        "order_total_estimated": load_order_total_estimated(&state, order_id).await,
        "order_leistung_id": line_id,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct GroupOrderRequest {
    head_order_id: Uuid,
}

#[derive(Deserialize)]
struct MergeOrdersRequest {
    source_order_ids: Vec<Uuid>,
}

/// Build the head read-model (#1/#3/#4): the head order, its sub-orders, the
/// distinct patients covered across the group (orders + their appointments), and
/// the rolled-up estimated total.
async fn order_group_payload(
    db: &sqlx::PgPool,
    head_id: Uuid,
) -> Result<serde_json::Value, axum::response::Response> {
    let head = sqlx::query(
        "SELECT id, order_number, patient_id, order_role, status,
                COALESCE(order_service_total_gross(id), total_estimated) AS total_estimated, currency,
                payer_patient_relation_id, payer_contact_name, payer_contact_email,
                payer_contact_phone, payer_contact_relationship, payer_notes,
                payer_patient_id, payer_address_supplement, payer_address_street, payer_address_zip,
                payer_address_city, payer_address_country, payer_role,
                payer_contact_is_organisation,
                (SELECT NULLIF(btrim(concat_ws(' ', person.first_name, person.last_name)), '')
                   FROM patients person WHERE person.id = orders.payer_patient_id)
                    AS payer_patient_name,
                (SELECT person.patient_id FROM patients person
                  WHERE person.id = orders.payer_patient_id) AS payer_patient_pid
         FROM orders WHERE id = $1",
    )
    .bind(head_id)
    .fetch_optional(db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load order group head");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order group",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Order not found"))?;

    let sub_rows = sqlx::query(
        "SELECT id, order_number, patient_id, status,
                COALESCE(order_service_total_gross(id), total_estimated) AS total_estimated
         FROM orders WHERE head_order_id = $1 ORDER BY created_at",
    )
    .bind(head_id)
    .fetch_all(db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load order group subs");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order group",
        )
    })?;

    let covered = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT DISTINCT patient_id FROM (
               SELECT patient_id FROM orders WHERE id = $1 OR head_order_id = $1
               UNION
               SELECT a.patient_id
               FROM appointments a
               JOIN orders o ON o.id = a.order_id
               WHERE (o.id = $1 OR o.head_order_id = $1) AND a.patient_id IS NOT NULL
               UNION
               SELECT service.patient_id
               FROM order_leistungen service
               JOIN orders o ON o.id = service.order_id
               WHERE o.id = $1 OR o.head_order_id = $1
           ) grp WHERE patient_id IS NOT NULL"#,
    )
    .bind(head_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    // A cancelled order (e.g. stopped by a contract termination) stays listed
    // in the group but no longer counts toward the group total.
    let rollup = sqlx::query_scalar::<_, Option<rust_decimal::Decimal>>(
        "SELECT SUM(COALESCE(order_service_total_gross(id), total_estimated)) FROM orders
         WHERE (id = $1 OR head_order_id = $1) AND status <> 'cancelled'",
    )
    .bind(head_id)
    .fetch_one(db)
    .await
    .ok()
    .flatten()
    .map(|value| value.to_string());

    let subs: Vec<serde_json::Value> = sub_rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "total_estimated": row
                    .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
                    .ok()
                    .flatten()
                    .map(|value| value.to_string()),
            })
        })
        .collect();

    Ok(serde_json::json!({
        "head": {
            "id": head.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "order_number": head.try_get::<String, _>("order_number").unwrap_or_default(),
            "patient_id": head.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "order_role": head.try_get::<String, _>("order_role").unwrap_or_default(),
            "status": head.try_get::<String, _>("status").unwrap_or_default(),
            "total_estimated": head
                .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
                .ok()
                .flatten()
                .map(|value| value.to_string()),
            "currency": head.try_get::<String, _>("currency").unwrap_or_default(),
            "payer_patient_relation_id": head
                .try_get::<Option<Uuid>, _>("payer_patient_relation_id")
                .unwrap_or_default(),
            "payer_contact_name": head
                .try_get::<Option<String>, _>("payer_contact_name")
                .unwrap_or_default(),
            // The box "Организация": the stored answer, else how the
            // screening takes the name (legal form).
            "payer_contact_is_organisation": payer::contact_organisation_shown(
                head.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
                head.try_get::<Option<bool>, _>("payer_contact_is_organisation").unwrap_or_default(),
            ),
            "payer_contact_email": head
                .try_get::<Option<String>, _>("payer_contact_email")
                .unwrap_or_default(),
            "payer_contact_phone": head
                .try_get::<Option<String>, _>("payer_contact_phone")
                .unwrap_or_default(),
            "payer_contact_relationship": head
                .try_get::<Option<String>, _>("payer_contact_relationship")
                .unwrap_or_default(),
            "payer_notes": head
                .try_get::<Option<String>, _>("payer_notes")
                .unwrap_or_default(),
            "payer_patient_id": head
                .try_get::<Option<Uuid>, _>("payer_patient_id")
                .unwrap_or_default(),
            "payer_patient_name": head
                .try_get::<Option<String>, _>("payer_patient_name")
                .unwrap_or_default(),
            "payer_patient_pid": head
                .try_get::<Option<String>, _>("payer_patient_pid")
                .unwrap_or_default(),
            "payer_address_supplement": head
                .try_get::<Option<String>, _>("payer_address_supplement")
                .unwrap_or_default(),
            "payer_address_street": head
                .try_get::<Option<String>, _>("payer_address_street")
                .unwrap_or_default(),
            "payer_address_zip": head
                .try_get::<Option<String>, _>("payer_address_zip")
                .unwrap_or_default(),
            "payer_address_city": head
                .try_get::<Option<String>, _>("payer_address_city")
                .unwrap_or_default(),
            "payer_address_country": head
                .try_get::<Option<String>, _>("payer_address_country")
                .unwrap_or_default(),
            "payer_role": head
                .try_get::<Option<String>, _>("payer_role")
                .unwrap_or_default(),
        },
        "subs": subs,
        "covered_patient_ids": covered,
        "rollup_total_estimated": rollup,
    }))
}

/// The head + its sub-orders + covered patients + rolled-up total. Works whether
/// `order_id` is the head itself or one of its subs.
async fn get_order_group(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }
    if let Err(e) = require_full_order_read(&auth) {
        return e;
    }
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found").await {
        return resp;
    }
    let row = match sqlx::query("SELECT order_role, head_order_id FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, "load order for group");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let role: String = row.try_get("order_role").unwrap_or_default();
    let head_id = if role == "sub" {
        row.try_get::<Option<Uuid>, _>("head_order_id")
            .ok()
            .flatten()
            .unwrap_or(order_id)
    } else {
        order_id
    };
    if head_id != order_id
        && let Err(resp) = ensure_order_access(&state, &auth, head_id, "Head order not found").await
    {
        return resp;
    }
    match order_group_payload(&state.db, head_id).await {
        Ok(payload) => Json(payload).into_response(),
        Err(resp) => resp,
    }
}

/// Group a standalone order under a head (which becomes MAIN). One level only —
/// a sub cannot itself be a head, and a head cannot be re-grouped (#4).
async fn group_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<GroupOrderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    if order_id == body.head_order_id {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "An order cannot be grouped under itself",
        );
    }
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found").await {
        return resp;
    }
    if let Err(resp) =
        ensure_order_access(&state, &auth, body.head_order_id, "Head order not found").await
    {
        return resp;
    }
    let this_role: Option<String> =
        sqlx::query_scalar("SELECT order_role FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let Some(this_role) = this_role else {
        return err(StatusCode::NOT_FOUND, "Order not found");
    };
    let head_role: Option<String> =
        sqlx::query_scalar("SELECT order_role FROM orders WHERE id = $1")
            .bind(body.head_order_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let Some(head_role) = head_role else {
        return err(StatusCode::NOT_FOUND, "Head order not found");
    };
    if this_role != "standalone" {
        return err(
            StatusCode::CONFLICT,
            "Only a standalone order can be grouped under a head",
        );
    }
    if head_role == "sub" {
        return err(
            StatusCode::CONFLICT,
            "Cannot group under a sub-order (one level only)",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin group tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query(
        r#"UPDATE orders
           SET order_role = 'sub',
               head_order_id = $2,
               case_id = COALESCE(case_id, (SELECT h.case_id FROM orders h WHERE h.id = $2)),
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(body.head_order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "group sub order");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'main', updated_at = now() WHERE id = $1 AND order_role = 'standalone'",
    )
    .bind(body.head_order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "promote head order");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit group");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "group_order",
        Some(auth.user_id),
        "order",
        Some(order_id),
        serde_json::json!({ "head_order_id": body.head_order_id }),
    ));

    match order_group_payload(&state.db, body.head_order_id).await {
        Ok(payload) => Json(payload).into_response(),
        Err(resp) => resp,
    }
}

/// Merge several orders into one MAIN (#4): fold each source order — whether it
/// is standalone, a sub of another head, or itself a head-with-subs — under the
/// target, flattening to one level (a merged head's own subs re-parent to the
/// target too). Reversible: every folded order becomes a plain sub and can be
/// ungrouped. Any head left empty by the re-parenting reverts to standalone.
async fn merge_orders(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<MergeOrdersRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }

    // Normalise: drop the target itself and duplicates from the source list.
    let mut sources: Vec<Uuid> = body
        .source_order_ids
        .into_iter()
        .filter(|id| *id != order_id)
        .collect();
    sources.sort();
    sources.dedup();
    if sources.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "No orders to merge");
    }
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Target order not found").await
    {
        return resp;
    }
    if let Err(resp) = ensure_order_ids_access(
        &state,
        &auth,
        &sources,
        "One or more orders to merge not found",
    )
    .await
    {
        return resp;
    }
    let reparented_subs = match load_sub_order_ids(&state.db, &sources).await {
        Ok(ids) => ids,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_order_ids_access(
        &state,
        &auth,
        &reparented_subs,
        "One or more orders to merge not found",
    )
    .await
    {
        return resp;
    }

    let target_role: Option<String> =
        sqlx::query_scalar("SELECT order_role FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let Some(target_role) = target_role else {
        return err(StatusCode::NOT_FOUND, "Target order not found");
    };
    if target_role == "sub" {
        return err(
            StatusCode::CONFLICT,
            "Target cannot be a sub-order (one level only)",
        );
    }

    // Every source must exist.
    let found: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders WHERE id = ANY($1)")
        .bind(&sources)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    if found != sources.len() as i64 {
        return err(
            StatusCode::NOT_FOUND,
            "One or more orders to merge not found",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin merge tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    // Re-parent the subs of any source-head up to the target first (using their
    // current head = a source id), then fold the sources themselves in.
    if let Err(e) = sqlx::query(
        "UPDATE orders SET head_order_id = $1, updated_at = now()
         WHERE head_order_id = ANY($2) AND id <> $1",
    )
    .bind(order_id)
    .bind(&sources)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "reparent merged subs");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'sub', head_order_id = $1, updated_at = now()
         WHERE id = ANY($2)",
    )
    .bind(order_id)
    .bind(&sources)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "fold sources into target");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'main', updated_at = now()
         WHERE id = $1 AND order_role = 'standalone'",
    )
    .bind(order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "promote merge target");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    // Any head left empty by the re-parenting reverts to standalone.
    if let Err(e) = sqlx::query(
        "UPDATE orders o SET order_role = 'standalone', updated_at = now()
         WHERE o.order_role = 'main' AND o.id <> $1
           AND NOT EXISTS (SELECT 1 FROM orders s WHERE s.head_order_id = o.id)",
    )
    .bind(order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "revert empty heads after merge");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit merge");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "merge_orders",
        Some(auth.user_id),
        "order",
        Some(order_id),
        serde_json::json!({ "source_order_ids": sources }),
    ));

    match order_group_payload(&state.db, order_id).await {
        Ok(payload) => Json(payload).into_response(),
        Err(resp) => resp,
    }
}

/// Detach a sub-order from its head (reversible). If the head is left with no
/// subs, it reverts to standalone (#4).
async fn ungroup_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found").await {
        return resp;
    }
    let row = match sqlx::query("SELECT order_role, head_order_id FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, "load order for ungroup");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let role: String = row.try_get("order_role").unwrap_or_default();
    let head_id: Option<Uuid> = row.try_get("head_order_id").ok().flatten();
    if role != "sub" || head_id.is_none() {
        return err(StatusCode::CONFLICT, "Order is not grouped");
    }
    let head_id = head_id.unwrap();
    if let Err(resp) = ensure_order_access(&state, &auth, head_id, "Head order not found").await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin ungroup tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'standalone', head_order_id = NULL, updated_at = now() WHERE id = $1",
    )
    .bind(order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "ungroup order");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'standalone', updated_at = now()
         WHERE id = $1 AND order_role = 'main'
           AND NOT EXISTS (SELECT 1 FROM orders WHERE head_order_id = $1)",
    )
    .bind(head_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "revert empty head");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit ungroup");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "ungroup_order",
        Some(auth.user_id),
        "order",
        Some(order_id),
        serde_json::json!({ "head_order_id": head_id }),
    ));

    Json(serde_json::json!({ "ok": true, "head_order_id": head_id })).into_response()
}

/// Set (or clear) who pays for an order — a relative, another patient record
/// or a free-text contact with its own address — and whether that payer is
/// the contracting party or a different invoice recipient (Kostenübernehmer).
/// New invoices of the order (and of its sub-orders, for a head order)
/// inherit it as a whole. The audit row (old and new payer) commits with the
/// change.
async fn set_order_payer(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(mut body): Json<payer::PayerInput>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to set payer";
    if let Err(e) = auth.require_capability(Capability::InvoicesPayer) {
        return e;
    }
    if let Err(error) = body.resolve_patient_pid(&state.db).await {
        return payer::payer_pid_error(error);
    }
    let order_patient_id =
        match ensure_order_access(&state, &auth, order_id, "Order not found").await {
            Ok(patient_id) => patient_id,
            Err(resp) => return resp,
        };
    let record = match payer::payer_from_input(&body, order_patient_id) {
        Ok(record) => record,
        Err((code, message)) => return coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message),
    };
    if record.payer_patient_relation_id.is_some() && order_patient_id.is_none() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required");
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %order_id, "begin order payer transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Some(patient_id) = order_patient_id {
        match payer::validate_payer_links(&mut transaction, &record, patient_id).await {
            Ok(None) => {}
            Ok(Some((code, message))) => {
                return coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message);
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "validate order payer");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    }
    let previous = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM orders o WHERE o.id = $1 FOR UPDATE",
        payer::payer_columns("o", "")
    )))
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => payer::PayerRecord::from_row(&row, ""),
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order payer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let mut record = record;
    record.keep_organisation_answer_of(&previous);

    if let Err(error) = sqlx::query(
        "UPDATE orders SET
            payer_patient_id = $2,
            payer_patient_relation_id = $3,
            payer_contact_name = $4,
            payer_contact_email = $5,
            payer_contact_phone = $6,
            payer_contact_relationship = $7,
            payer_notes = $8,
            payer_address_supplement = $16,
            payer_address_street = $9,
            payer_address_zip = $10,
            payer_address_city = $11,
            payer_address_country = $12,
            payer_role = $13,
            payer_updated_by = $14,
            payer_updated_at = now(),
            updated_at = now(),
            payer_contact_is_organisation = $15
         WHERE id = $1",
    )
    .bind(order_id)
    .bind(record.payer_patient_id)
    .bind(record.payer_patient_relation_id)
    .bind(&record.contact_name)
    .bind(&record.contact_email)
    .bind(&record.contact_phone)
    .bind(&record.contact_relationship)
    .bind(&record.notes)
    .bind(&record.address_street)
    .bind(&record.address_zip)
    .bind(&record.address_city)
    .bind(&record.address_country)
    .bind(&record.payer_role)
    .bind(auth.user_id)
    .bind(record.contact_is_organisation)
    .bind(&record.address_supplement)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %order_id, "set order payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let mut event = audit::domain_diff_event(
        "set_order_payer",
        Some(auth.user_id),
        "order",
        Some(order_id),
        previous.to_audit_json(),
        record.to_audit_json(),
    );
    event.context = serde_json::json!({ "patient_id": order_patient_id });
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %order_id, "audit order payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %order_id, "commit order payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    Json(serde_json::json!({
        "ok": true,
        "order_id": order_id,
        "payer_patient_id": record.payer_patient_id,
        "payer_patient_relation_id": record.payer_patient_relation_id,
        "payer_contact_name": record.contact_name,
        "payer_contact_email": record.contact_email,
        "payer_contact_phone": record.contact_phone,
        "payer_contact_relationship": record.contact_relationship,
        "payer_notes": record.notes,
        "payer_address_supplement": record.address_supplement,
        "payer_address_street": record.address_street,
        "payer_address_zip": record.address_zip,
        "payer_address_city": record.address_city,
        "payer_address_country": record.address_country,
        "payer_role": record.payer_role,
        "payer_contact_is_organisation": record.contact_is_organisation_shown(),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct SetContractingPartyRequest {
    /// `patient`, `patient_represented`, `legal_representatives`, or null to
    /// derive it (framework contract, else the patient's age).
    contracting_party: Option<String>,
    /// The representatives (patient relations); empty means every recorded
    /// parent or guardian.
    #[serde(default)]
    contracting_relation_ids: Vec<Uuid>,
}

/// Validates a contracting party choice for a patient.
async fn validate_contracting_party(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    body: &SetContractingPartyRequest,
) -> Result<Option<&'static str>, sqlx::Error> {
    if let Some(kind) = body.contracting_party.as_deref()
        && !contracting_party::is_valid_party_kind(kind)
    {
        return Ok(Some("contracting_party_invalid"));
    }
    if body.contracting_relation_ids.len() > 4 {
        return Ok(Some("contracting_relations_too_many"));
    }
    if !body.contracting_relation_ids.is_empty() {
        let found = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM patient_relations WHERE patient_id = $1 AND id = ANY($2)",
        )
        .bind(patient_id)
        .bind(&body.contracting_relation_ids)
        .fetch_one(conn)
        .await?;
        if found != body.contracting_relation_ids.len() as i64 {
            return Ok(Some("contracting_relation_mismatch"));
        }
    }
    Ok(None)
}

/// `POST /orders/{id}/contracting-party`: who concludes the order — the
/// patient, a minor represented by the guardians, or the guardians in their
/// own name (default for minors). Used by the order documents and by the
/// invoice release check (recipient = contracting party).
async fn set_order_contracting_party(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<SetContractingPartyRequest>,
) -> axum::response::Response {
    const FAILED: &str = "Failed to set contracting party";
    if let Err(e) = auth.require_capability(Capability::ContractsEdit) {
        return e;
    }
    let patient_id = match ensure_order_access(&state, &auth, order_id, "Order not found").await {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
        Err(resp) => return resp,
    };
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %order_id, "begin contracting party transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    match validate_contracting_party(&mut transaction, patient_id, &body).await {
        Ok(None) => {}
        Ok(Some(code)) => {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                code,
                "Invalid contracting party",
            );
        }
        Err(error) => {
            tracing::error!(%error, %order_id, "validate contracting party");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }
    let previous = match sqlx::query(
        "SELECT contracting_party, contracting_relation_ids FROM orders WHERE id = $1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => serde_json::json!({
            "contracting_party": row.try_get::<Option<String>, _>("contracting_party").unwrap_or_default(),
            "contracting_relation_ids": row.try_get::<Vec<Uuid>, _>("contracting_relation_ids").unwrap_or_default(),
        }),
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock contracting party");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Err(error) = sqlx::query(
        "UPDATE orders SET contracting_party = $2, contracting_relation_ids = $3, updated_at = now() WHERE id = $1",
    )
    .bind(order_id)
    .bind(&body.contracting_party)
    .bind(&body.contracting_relation_ids)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %order_id, "set contracting party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let event = audit::domain_diff_event(
        "set_order_contracting_party",
        Some(auth.user_id),
        "order",
        Some(order_id),
        previous,
        serde_json::json!({
            "contracting_party": body.contracting_party,
            "contracting_relation_ids": body.contracting_relation_ids,
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %order_id, "audit contracting party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let party = match contracting_party::resolve(
        &mut transaction,
        patient_id,
        Some(order_id),
        None,
        crate::app_time::today(),
    )
    .await
    {
        Ok(party) => party,
        Err(error) => {
            tracing::error!(%error, %order_id, "resolve contracting party");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %order_id, "commit contracting party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    Json(serde_json::json!({ "order_id": order_id, "contracting_party": party.to_json() }))
        .into_response()
}

/// `GET /orders/{id}/contracting-party`: the resolved party (stored or
/// derived) with its representatives.
async fn get_order_contracting_party(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    let patient_id = match ensure_order_access(&state, &auth, order_id, "Order not found").await {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
        Err(resp) => return resp,
    };
    if let Err(e) = auth.require_capability(Capability::ContractsView) {
        return e;
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, %order_id, "acquire contracting party connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load contracting party",
            );
        }
    };
    match contracting_party::resolve(
        &mut conn,
        patient_id,
        Some(order_id),
        None,
        crate::app_time::today(),
    )
    .await
    {
        Ok(party) => Json(serde_json::json!({
            "order_id": order_id,
            "contracting_party": party.to_json(),
        }))
        .into_response(),
        Err(error) => {
            tracing::error!(%error, %order_id, "resolve contracting party");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load contracting party",
            )
        }
    }
}

fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

/// The refusal of new planned work on a completed or cancelled order.
pub(crate) fn order_closed_for_new_services() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        "order_closed_for_new_services",
        "A completed or cancelled order cannot receive new services",
    )
}

/// The refusal of new appointments and new planned services on a paused order
/// (owner 2026-12-08, QA T2-34). Delivered work (basket, outlays, receipts)
/// stays open.
pub(crate) fn order_paused_for_new_work() -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        "order_paused",
        "A paused order cannot receive new appointments or services",
    )
}

/// A prepayment above the order total, with the total in German format for
/// the translated message ("889,15 €").
fn prepayment_exceeds_total_err(total: Option<rust_decimal::Decimal>) -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "error": "prepayment_exceeds_order_total",
            "message": "prepayment_amount cannot exceed the current order total",
            "order_total": total.map(|value| value.to_string()),
            "order_total_label": total
                .map(|value| crate::order_document_texts::format_money_de(value, "EUR"))
                .unwrap_or_else(|| "—".to_string()),
        })),
    )
        .into_response()
}

// A repeat intake may reuse only its attached patient's contract. Lead/order access
// does not replace the patient authorization check.
async fn can_reuse_patient_contract(
    state: &AppState,
    auth: &AuthUser,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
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
        ensure_patient_access(state, auth, patient_id).await?;
    }
    Ok(linked)
}

async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    super::patients::ensure_assigned_patient_access(state, auth, patient_id).await
}

/// How much of an order a role may read.
///
/// The concierge and the interpreter team lead hold `orders.view` for a
/// read-only projection of their part of an order: no needs text, case,
/// contract, totals, prices, notes, invoices or economics. Every write keeps
/// its own role gate, so neither role gains a mutation from this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OrderReadScope {
    Full,
    /// Concierge: period, status and the service lines of non-medical
    /// providers and of the agency itself (see [`CONCIERGE_SERVICE_LINE_SQL`]).
    ConciergeServices,
    /// Interpreter team lead: period, status and the interpreter-hours lines.
    InterpreterTeam,
}

impl OrderReadScope {
    pub(crate) fn for_role(role: Role) -> Self {
        match role {
            Role::Concierge => Self::ConciergeServices,
            Role::TeamleadInterpreter => Self::InterpreterTeam,
            _ => Self::Full,
        }
    }

    fn wire_name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::ConciergeServices => "concierge_services",
            Self::InterpreterTeam => "interpreter_team",
        }
    }

    pub(crate) fn is_scoped(self) -> bool {
        self != Self::Full
    }
}

/// Whether the caller reads whole orders: `orders.view` outside the
/// concierge's and the team lead's projection. The order checklist (the order
/// pipeline) and its realtime events are open only to such readers.
pub(crate) fn reads_full_orders(auth: &AuthUser) -> bool {
    auth.can(Capability::OrdersView) && !OrderReadScope::for_role(auth.role).is_scoped()
}

/// Endpoints that expose the commercial or clinical side of an order are not
/// part of the concierge's or the team lead's projection.
#[allow(clippy::result_large_err)]
pub(crate) fn require_full_order_read(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if OrderReadScope::for_role(auth.role).is_scoped() {
        Err(err(
            StatusCode::FORBIDDEN,
            "This role reads only its part of the order",
        ))
    } else {
        Ok(())
    }
}

/// An order over `o` that involves an interpreter: a booked appointment, an
/// interpreter report or an interpreter-hours line.
const INTERPRETER_TEAM_ORDER_SQL: &str = r#"(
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

/// Order visibility of the projection readers: the patient assignment (as for
/// every assignment role) and, for the interpreter team lead, every order that
/// involves an interpreter (booked appointment, interpreter report or
/// interpreter-hours line).
async fn can_access_scoped_order(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    if can_access_order(state, auth, order_id, patient_id).await? {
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

/// The concierge's part of an order, over `ol` (`order_leistungen`), `pr` (its
/// provider) and `catalog` (its agency service): lines of non-medical partners
/// (transfer, hotel, VIP …) and the agency's own service lines without a
/// partner (a transfer, concierge support …). Lines of medical providers or
/// doctors, lines created from a medical appointment or an interpreter report,
/// interpreter hours and the treatment-organisation fees are medical.
const CONCIERGE_SERVICE_LINE_SQL: &str = r#"COALESCE(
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

/// The read-only projection of an order for the concierge and the interpreter
/// team lead (see [`OrderReadScope`]).
async fn scoped_order_detail(
    state: &AppState,
    order: &sqlx::postgres::PgRow,
    order_id: Uuid,
    scope: OrderReadScope,
) -> Result<serde_json::Value, axum::response::Response> {
    let lines_sql = format!(
        r#"SELECT ol.id, ol.description, ol.quantity, ol.currency, ol.status,
                  ol.delivered_at, ol.service_date, ol.approved_at, ol.cancelled_at,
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

/// Only preparation endpoints may access a repeat draft. Operational endpoints keep
/// using can_access_order, which refuses every draft even for CEO/Billing.
pub(crate) async fn can_access_order_preparation(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Option<Uuid>,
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
        return super::patients::has_patient_edit_access(state, auth, patient).await;
    }
    can_access_order(state, auth, order_id, patient_id).await
}

/// The code of the 403 for an order that is still a wizard draft.
const ORDER_DRAFT: &str = "order_draft";

/// The 403 of `GET /orders/{id}` when access is refused. A draft
/// (`intake_state = 'draft'`) opens only in its wizard (order wizard on the
/// patient, or the repeat-request lead wizard), so `/orders/{id}` refused it
/// with a bare "Insufficient permissions" even for the CEO (route crawl
/// 2026-11-30). A caller who would read the order once confirmed gets the
/// code with the patient and the lead, so the page can point to the wizard;
/// everybody else keeps the bare refusal.
async fn order_draft_refusal(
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

/// Roles that reach every confirmed order without a patient assignment. The
/// CEO Assistant reads every order (owner decision 2026-10-12, QA D2-07) and
/// writes none: every write of an order checks a role or capability the
/// assistant does not hold before it gets here.
fn reads_every_order(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::Billing | Role::CeoAssistant)
}

/// A patient manager sees and opens only its own orders, also while an order
/// is still at the lead stage (owner decision 2026-12-09, QA T2-39). Leads
/// stay open to every patient manager; their orders do not.
fn reads_only_own_lead_orders(role: Role) -> bool {
    role == Role::PatientManager
}

/// SQL condition over a lead-stage order `o` (no patient yet): the order is
/// the own order of the staff user bound at `user_param`. A lead has no
/// responsible-manager column, so the order belongs to whoever manages it:
/// - the user who created the order (`orders.created_by`: the manager who
///   prepares it in the lead wizard; the order's realtime events and the
///   default owner of its checklist items are that user too);
/// - the manager of the lead's case while the case has no patient record yet
///   (`cases.manager_id`, the rule that opens a lead-only case in
///   `cases.rs`); conversion assigns that manager to the new patient;
/// - a user actively assigned to the lead's prospect patient record
///   (`leads.prospect_patient_id`), the `patient_assignments` rule of own
///   patients. The prospect step assigns the prospect case's manager there,
///   so a revoked assignment takes that case's order away too.
/// - an unclaimed order: started by someone who is no patient manager (the
///   lead wizard creates the order for whoever opens the lead first, also the
///   CEO), while the lead has no case manager and no assigned prospect record.
///   It belongs to no manager yet, so every patient manager may prepare it
///   (my default of 2026-12-10, QA T2-39: otherwise a lead the CEO only looked
///   at was closed to every manager, with no way to hand it over).
///
/// Once the lead is converted the order has a patient, and the patient
/// assignment alone decides.
fn own_lead_order_sql(user_param: &str) -> String {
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

pub(crate) async fn owns_lead_order(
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

async fn can_access_order(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    patient_id: Option<Uuid>,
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
                      o.source_lead_id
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
        (pid, has_lead)
    };

    // Never bypass an explicit per-user or access-profile patient DENY rule
    // for any non-CEO role (including Billing and CeoAssistant).
    if let Some(pid) = resolved_patient_id
        && super::appointments::patient_denied_by_explicit_rule(state, auth, pid, false).await?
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
    super::patients::has_patient_access(state, auth, pid).await
}

async fn ensure_order_access(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    not_found_message: &str,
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

    match can_access_order(state, auth, order_id, patient_id).await? {
        true => Ok(patient_id),
        false => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
    }
}

async fn ensure_order_ids_access(
    state: &AppState,
    auth: &AuthUser,
    order_ids: &[Uuid],
    not_found_message: &str,
) -> Result<(), axum::response::Response> {
    for order_id in order_ids {
        ensure_order_access(state, auth, *order_id, not_found_message).await?;
    }
    Ok(())
}

async fn load_sub_order_ids(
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

async fn ensure_order_service_patient_allowed(
    state: &AppState,
    auth: &AuthUser,
    order_id: Uuid,
    requested_patient_id: Option<Uuid>,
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
    ensure_patient_access(state, auth, service_patient_id).await?;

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

/// Order planning blockers in the 1 → 2 → 3 workflow order shown in
/// «План и приёмы» and «Сейчас сделать»: clinic/non-medical bookings first,
/// then treatment-plan finalization, then interpreter booking/confirmation,
/// preparation documents, and interpreter briefing.
#[allow(clippy::too_many_arguments)]
fn build_planning_blocking_reasons(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paid_advance_cash_never_nets_the_advance_itself() {
        let dec = |value: &str| value.parse::<rust_decimal::Decimal>().unwrap();
        // A4: advance 1.000 paid 400, no settlement invoice yet.
        assert_eq!(
            order_patient_open_gross(dec("0"), dec("600"), dec("400"), dec("0")),
            dec("600")
        );
        // A1: 800 billed, 500 received.
        assert_eq!(
            order_patient_open_gross(dec("0"), dec("300"), dec("500"), dec("0")),
            dec("300")
        );
        // An open final of 1.000 is settled by the 400 held on the advance.
        assert_eq!(
            order_patient_open_gross(dec("1000"), dec("600"), dec("400"), dec("0")),
            dec("1200")
        );
        assert_eq!(
            order_patient_open_gross(dec("100"), dec("0"), dec("0"), dec("150")),
            dec("0")
        );
    }

    #[test]
    fn order_numbers_carry_the_german_date() {
        use chrono::TimeZone;
        // 22:30 UTC on 27.09. is 00:30 on 28.09. in Berlin (summer time).
        let late_evening_utc = chrono::Utc
            .with_ymd_and_hms(2026, 9, 27, 22, 30, 0)
            .unwrap();
        assert_eq!(
            order_number_on(crate::app_time::date_of(late_evening_utc), 42),
            "A-20260928-0042"
        );
    }

    fn followup_visit(milestone: &str, date: &str, status: &str) -> FollowupVisit {
        FollowupVisit {
            id: Uuid::new_v4(),
            milestone: Some(milestone.to_string()),
            date: chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
            status: status.to_string(),
        }
    }

    #[test]
    fn a_followup_milestone_is_completed_through_its_visits_and_date() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
        let ahead = chrono::NaiveDate::from_ymd_opt(2026, 10, 20).unwrap();
        let open = followup_visit("post_1w", "2026-10-20", "planned");
        let visits = vec![
            open.clone(),
            followup_visit("post_6m", "2026-09-01", "completed"),
        ];

        assert_eq!(
            followup_completion_block(&visits, "post_1w", None, today),
            Some(FollowupCompletionBlock::OpenVisit {
                appointment_id: open.id,
                date: ahead,
            })
        );
        // Held visits complete the milestone, even before its planned date.
        assert_eq!(
            followup_completion_block(&visits, "post_6m", Some(ahead), today),
            None
        );
        // Without a visit the planned date decides; no date, nothing ahead.
        assert_eq!(
            followup_completion_block(&visits, "post_1m", Some(ahead), today),
            Some(FollowupCompletionBlock::BeforeDate { date: ahead })
        );
        assert_eq!(
            followup_completion_block(&visits, "post_1m", Some(today), today),
            None
        );
        assert_eq!(
            followup_completion_block(&visits, "post_1m", None, today),
            None
        );
        assert_eq!(
            FollowupCompletionBlock::OpenVisit {
                appointment_id: open.id,
                date: ahead,
            }
            .reason("1-week follow-up"),
            "1-week follow-up visit on 20.10.2026 is still open"
        );
        assert_eq!(
            FollowupCompletionBlock::BeforeDate { date: ahead }.reason("1-month follow-up"),
            "1-month follow-up cannot be completed before 20.10.2026"
        );
    }

    #[test]
    fn billing_closure_lists_every_open_item() {
        assert!(order_billing_closure_reasons(0, 0, &[]).is_empty());
        assert_eq!(
            order_billing_closure_reasons(
                2,
                1,
                &[
                    "RE-2026-0007|sent".to_string(),
                    "RE-2026-0009|overdue".to_string(),
                ],
            ),
            vec![
                "2 approved service item(s) are not invoiced yet".to_string(),
                "1 draft patient invoice(s) are not issued yet".to_string(),
                "Patient invoice RE-2026-0007 is not paid yet (sent)".to_string(),
                "Patient invoice RE-2026-0009 is not paid yet (overdue)".to_string(),
            ]
        );
    }

    #[test]
    fn open_package_overages_hold_the_closure() {
        assert!(package_overage_closure_reasons(0, 0, 0, true).is_empty());
        assert_eq!(
            package_overage_closure_reasons(1, 0, 2, true),
            vec![
                "1 approved package overage(s) are not invoiced yet".to_string(),
                "2 package overage(s) still await a decision".to_string(),
            ]
        );
        assert_eq!(
            package_overage_closure_reasons(1, 2, 0, false),
            vec![
                "1 approved package overage(s) have no quote to bill them".to_string(),
                "2 approved package overage(s) have no price".to_string(),
            ]
        );
    }

    #[test]
    fn a_new_order_requires_a_positive_prepayment_amount() {
        assert_eq!(
            parse_create_order_prepayment(None, Some("50"), None).ok(),
            Some(None)
        );
        assert_eq!(
            parse_create_order_prepayment(Some(false), Some("50"), Some("2026-10-15T12:00:00Z"))
                .ok(),
            Some(None)
        );
        assert_eq!(
            parse_create_order_prepayment(
                Some(true),
                Some(" 150.005 "),
                Some("2026-10-15T12:00:00Z")
            )
            .ok(),
            Some(Some(CreateOrderPrepayment {
                amount: rust_decimal::Decimal::new(15001, 2),
                due_at: Some("2026-10-15T12:00:00Z".parse().unwrap()),
            }))
        );
        assert_eq!(
            parse_create_order_prepayment(Some(true), Some("80"), Some("")).ok(),
            Some(Some(CreateOrderPrepayment {
                amount: rust_decimal::Decimal::new(80, 0),
                due_at: None,
            }))
        );
        for (amount, due_at) in [
            (None, None),
            (Some(""), None),
            (Some("0"), None),
            (Some("0.004"), None),
            (Some("-5"), None),
            (Some("abc"), None),
            (Some("10000000000"), None),
            (Some("10"), Some("2026-10-15")),
        ] {
            let response = parse_create_order_prepayment(Some(true), amount, due_at)
                .expect_err("invalid prepayment");
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "{amount:?} {due_at:?}"
            );
        }
    }

    #[test]
    fn new_order_lines_name_where_their_vat_comes_from() {
        let profile = Uuid::new_v4();
        assert_eq!(
            order_line_vat_source(true, Some(profile)),
            (Some(profile), "tax_profile")
        );
        assert_eq!(order_line_vat_source(true, None), (None, "catalog"));
        assert_eq!(order_line_vat_source(false, None), (None, "manual"));
        // A hand-priced line never inherits a catalog profile.
        assert_eq!(
            order_line_vat_source(false, Some(profile)),
            (None, "manual")
        );
    }

    #[test]
    fn copied_interpreter_report_text_is_replaced_by_a_reference() {
        let report_id = Uuid::new_v4();
        let text = "Patient reported chest pain;\nnext visit cardiology";
        let notes = format!(
            "Automatisch aus freigegebenem Dolmetscherbericht {report_id} erstellt\nStunden: 2\nReport: {text}"
        );
        let redacted =
            redact_interpreter_report_text(Some(notes.clone()), Some(report_id), Some(text))
                .expect("notes stay");
        assert!(!redacted.contains("chest pain"), "{redacted}");
        assert!(!redacted.contains("cardiology"), "{redacted}");
        assert!(redacted.contains("Stunden: 2"), "{redacted}");
        assert!(
            redacted.ends_with(&format!("Bericht: {report_id}")),
            "{redacted}"
        );

        // A later manual note after the copied block is kept when the report
        // text matches exactly.
        let with_follow_up = format!("{notes}\nManuell: Rechnung an Kasse");
        let redacted =
            redact_interpreter_report_text(Some(with_follow_up), Some(report_id), Some(text))
                .expect("notes stay");
        assert!(
            redacted.contains("Manuell: Rechnung an Kasse"),
            "{redacted}"
        );
        assert!(!redacted.contains("chest pain"), "{redacted}");

        // Without a matching text the copied block is cut from its marker on.
        let redacted = redact_interpreter_report_text(
            Some(format!("Stunden: 2\nReport: {text}")),
            Some(report_id),
            Some("edited later"),
        )
        .expect("notes stay");
        assert_eq!(redacted, format!("Stunden: 2\nBericht: {report_id}"));

        // Lines that are not billed from a report are left untouched.
        assert_eq!(
            redact_interpreter_report_text(Some("Report: manual".to_string()), None, None),
            Some("Report: manual".to_string())
        );
        assert_eq!(
            redact_interpreter_report_text(None, Some(report_id), Some(text)),
            None
        );
    }

    #[test]
    fn order_service_period_accepts_empty_or_forward_ranges() {
        let from = chrono::NaiveDate::from_ymd_opt(2026, 9, 1).expect("valid date");
        let to = chrono::NaiveDate::from_ymd_opt(2026, 9, 15).expect("valid date");

        assert!(validate_order_date_range(None, None).is_ok());
        assert!(validate_order_date_range(Some(from), None).is_ok());
        assert!(validate_order_date_range(Some(from), Some(to)).is_ok());
    }

    #[test]
    fn order_service_period_rejects_a_reversed_range() {
        let from = chrono::NaiveDate::from_ymd_opt(2026, 9, 15).expect("valid date");
        let to = chrono::NaiveDate::from_ymd_opt(2026, 9, 1).expect("valid date");

        let response = validate_order_date_range(Some(from), Some(to))
            .expect_err("reversed period must be rejected");
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn pass_through_services_stay_out_of_the_agency_margin() {
        let passthrough = PassthroughAmounts {
            revenue_net: rust_decimal::Decimal::new(1200, 0),
            cost_net: rust_decimal::Decimal::new(1150, 0),
        };
        // 3846.05 revenue with 1200 pass-through, 1770 cost with 1150
        // pass-through: 2646.05 - 620.
        assert_eq!(
            passthrough.margin_of(
                rust_decimal::Decimal::new(384_605, 2),
                rust_decimal::Decimal::new(1770, 0)
            ),
            rust_decimal::Decimal::new(202_605, 2)
        );
        assert_eq!(
            PassthroughAmounts::default().margin_of(
                rust_decimal::Decimal::new(100, 0),
                rust_decimal::Decimal::new(40, 0)
            ),
            rust_decimal::Decimal::new(60, 0)
        );
    }

    #[test]
    fn concierge_sale_price_is_quantity_times_unit_price_in_cents() {
        assert_eq!(
            concierge_sale_price(
                rust_decimal::Decimal::new(2, 0),
                rust_decimal::Decimal::new(18_000, 2)
            ),
            rust_decimal::Decimal::new(36_000, 2)
        );
        // 1.5 × 33.33 = 49.995 → 50.00 (commercial rounding).
        assert_eq!(
            concierge_sale_price(
                rust_decimal::Decimal::new(15, 1),
                rust_decimal::Decimal::new(3333, 2)
            ),
            rust_decimal::Decimal::new(5000, 2)
        );
    }

    #[test]
    fn a_concierge_service_counts_exactly_only_through_its_invoice_line() {
        // F-C8: an issued invoice line counts, whatever the billing status.
        assert_eq!(
            concierge_sale_state("billed", true),
            ConciergeSaleState::Invoiced
        );
        assert_eq!(
            concierge_sale_state("settled", true),
            ConciergeSaleState::Invoiced
        );
        // Billed by hand: information only.
        assert_eq!(
            concierge_sale_state("billed", false),
            ConciergeSaleState::BilledWithoutInvoiceLine
        );
        assert_eq!(
            concierge_sale_state("settled", false),
            ConciergeSaleState::BilledWithoutInvoiceLine
        );
        // Ready or on a draft: planned, information only.
        assert_eq!(
            concierge_sale_state("ready", false),
            ConciergeSaleState::NotBilled
        );
        assert_eq!(
            concierge_sale_state("draft", false),
            ConciergeSaleState::NotBilled
        );
    }

    #[test]
    fn explicit_null_clears_optional_fields_in_order_flow_patches() {
        let debt: UpdateOrderDebtManagementRequest = serde_json::from_str(
            r#"{"note": null, "owner_user_id": null, "next_review_at": null, "resolution_note": "cleared"}"#,
        )
        .expect("debt patch parses");
        assert_eq!(debt.note, Some(None));
        assert_eq!(debt.owner_user_id, Some(None));
        assert_eq!(debt.next_review_at, Some(None));
        assert_eq!(debt.last_contact_at, None);
        assert_eq!(debt.resolution_note, Some(Some("cleared".to_string())));

        let exec: UpdateOrderExecutionFlowRequest =
            serde_json::from_str(r#"{"deviation_note": null}"#).expect("execution patch parses");
        assert_eq!(exec.deviation_note, Some(None));
        assert_eq!(exec.execution_summary, None);

        let followup: UpdateOrderFollowupFlowRequest =
            serde_json::from_str(r#"{"followup_summary": null, "followup_1w_date": null}"#)
                .expect("followup patch parses");
        assert_eq!(followup.followup_summary, Some(None));
        assert_eq!(followup.followup_1w_date, Some(None));
        assert_eq!(followup.followup_1m_date, None);

        assert_eq!(parse_optional_date_update(None, "d").unwrap(), None);
        assert_eq!(
            parse_optional_date_update(Some(None), "d").unwrap(),
            Some(None)
        );
        assert_eq!(
            parse_optional_date_update(Some(Some("")), "d").unwrap(),
            Some(None)
        );
        assert_eq!(
            parse_optional_date_update(Some(Some("2026-12-01")), "d").unwrap(),
            Some(Some(
                chrono::NaiveDate::from_ymd_opt(2026, 12, 1).expect("valid date")
            ))
        );
    }

    #[test]
    fn resolve_interpreter_briefing_status_resets_not_needed_when_required() {
        assert_eq!(
            resolve_interpreter_briefing_status(false, Some("completed"), "pending"),
            "not_needed"
        );
        assert_eq!(
            resolve_interpreter_briefing_status(true, None, "not_needed"),
            "pending"
        );
        assert_eq!(
            resolve_interpreter_briefing_status(true, Some("not_needed"), "not_needed"),
            "pending"
        );
        assert_eq!(
            resolve_interpreter_briefing_status(true, None, "completed"),
            "completed"
        );
        assert_eq!(
            resolve_interpreter_briefing_status(true, Some("completed"), "not_needed"),
            "completed"
        );
    }

    #[test]
    fn concierge_billing_closure_reason_reports_unbilled_services() {
        assert_eq!(concierge_billing_closure_reason(0), None);
        assert_eq!(
            concierge_billing_closure_reason(2),
            Some("2 billable concierge service(s) are not invoiced yet".to_string())
        );
    }

    #[test]
    fn planning_blocking_reasons_follow_planning_steps_order() {
        assert_eq!(
            build_planning_blocking_reasons(false, false, false, true, true, true, false, false),
            vec![
                "At least one confirmed medical appointment is required",
                "Required non-medical services still need a confirmed booking",
                "Treatment plan must be finalized before execution",
                "Preparation documents still need to be sent",
                "Interpreter briefing is still pending",
            ]
        );
        assert_eq!(
            build_planning_blocking_reasons(false, true, false, true, false, false, false, false),
            vec![
                "At least one confirmed medical appointment is required",
                "Treatment plan must be finalized before execution",
                "Interpreter is required but not assigned yet",
                "Preparation documents still need to be sent",
            ]
        );
        assert_eq!(
            build_planning_blocking_reasons(true, true, true, true, true, false, false, false),
            vec![
                "Assigned interpreter has not confirmed yet",
                "Preparation documents still need to be sent",
            ]
        );
    }

    #[test]
    fn economics_planned_excludes_basket_when_planned_exists_and_skips_unbillable() {
        // Planned billable service counts.
        assert!(economics_line_counts_as_planned(
            true, true, false, true, false, true
        ));
        // Basket actual is excluded from planned totals when planned services exist.
        assert!(!economics_line_counts_as_planned(
            true, true, false, true, true, true
        ));
        // Basket-only order counts billable basket items.
        assert!(economics_line_counts_as_planned(
            true, true, false, true, true, false
        ));
        // Non-billable («Учтено, не выставлять») and cancelled lines never count.
        assert!(!economics_line_counts_as_planned(
            true, true, false, false, false, true
        ));
        assert!(!economics_line_counts_as_planned(
            true, true, false, false, true, false
        ));
        assert!(!economics_line_counts_as_planned(
            true, true, true, true, false, true
        ));
        // Currency mismatch or invalid calculation never counts.
        assert!(!economics_line_counts_as_planned(
            false, true, false, true, false, true
        ));
        assert!(!economics_line_counts_as_planned(
            true, false, false, true, false, true
        ));
    }

    #[test]
    fn delivery_chunk_parsing_accepts_decimals_and_rejects_bad_inputs() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let parsed = parse_delivery_chunks(
            &[
                DeliveryChunkRequest {
                    service_date: "2026-12-01".into(),
                    quantity: serde_json::json!("2,5"),
                },
                DeliveryChunkRequest {
                    service_date: "2026-12-07".into(),
                    quantity: serde_json::json!(3.25),
                },
            ],
            today,
        )
        .unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].quantity, rust_decimal::Decimal::new(25, 1));
        assert_eq!(parsed[1].quantity, rust_decimal::Decimal::new(325, 2));

        assert!(matches!(
            parse_delivery_chunks(&[], today),
            Err(DeliveryPlanError::Unprocessable(_))
        ));
        assert!(matches!(
            parse_delivery_chunks(
                &[DeliveryChunkRequest {
                    service_date: "2026-12-08".into(),
                    quantity: serde_json::json!(1),
                }],
                today,
            ),
            Err(DeliveryPlanError::Unprocessable(_))
        ));
        assert!(matches!(
            parse_delivery_chunks(
                &[DeliveryChunkRequest {
                    service_date: "2026-12-07".into(),
                    quantity: serde_json::json!(0),
                }],
                today,
            ),
            Err(DeliveryPlanError::Unprocessable(_))
        ));
        let too_many: Vec<DeliveryChunkRequest> = (0..=MAX_DELIVERY_CHUNKS)
            .map(|_| DeliveryChunkRequest {
                service_date: "2026-12-07".into(),
                quantity: serde_json::json!(1),
            })
            .collect();
        assert!(matches!(
            parse_delivery_chunks(&too_many, today),
            Err(DeliveryPlanError::Unprocessable(_))
        ));
    }

    #[test]
    fn service_delivery_planner_handles_full_split_partial_excess_and_guards() {
        let d1 = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let d2 = chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let d3 = chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        let nine = rust_decimal::Decimal::from(9);
        let price = rust_decimal::Decimal::from(100);
        let chunk = |day, qty: i64| PlannedDeliveryChunk {
            service_date: day,
            quantity: rust_decimal::Decimal::from(qty),
        };

        // Legacy mode without deliveries: single in-place even if !can_split.
        assert_eq!(
            plan_service_delivery(nine, price, false, d1, None, false),
            Ok(DeliveryExecutionPlan::SingleInPlace { service_date: d1 })
        );
        // Single full-quantity entry: single in-place even on invoiced line.
        assert_eq!(
            plan_service_delivery(nine, price, false, d1, Some(vec![chunk(d2, 9)]), false),
            Ok(DeliveryExecutionPlan::SingleInPlace { service_date: d2 })
        );
        // Multi-date split summing to planned (3 + 4 + 2 = 9).
        assert_eq!(
            plan_service_delivery(
                nine,
                price,
                true,
                d1,
                Some(vec![chunk(d1, 3), chunk(d2, 4), chunk(d3, 2)]),
                false,
            ),
            Ok(DeliveryExecutionPlan::DeliverInPlaceAndSplit {
                first: chunk(d1, 3),
                extra: vec![chunk(d2, 4), chunk(d3, 2)],
                closed_remainder_quantity: rust_decimal::Decimal::ZERO,
                excess_quantity: rust_decimal::Decimal::ZERO,
            })
        );
        // Partial delivery keeping remainder (4 + 2 = 6 of 9 -> 3 left planned).
        assert_eq!(
            plan_service_delivery(
                nine,
                price,
                true,
                d1,
                Some(vec![chunk(d1, 4), chunk(d2, 2)]),
                false,
            ),
            Ok(DeliveryExecutionPlan::PartialKeepRemainder {
                remaining_quantity: rust_decimal::Decimal::from(3),
                chunks: vec![chunk(d1, 4), chunk(d2, 2)],
            })
        );
        // Partial delivery closing remainder (4 + 2 = 6 of 9, close_remainder = true).
        assert_eq!(
            plan_service_delivery(
                nine,
                price,
                true,
                d1,
                Some(vec![chunk(d1, 4), chunk(d2, 2)]),
                true,
            ),
            Ok(DeliveryExecutionPlan::DeliverInPlaceAndSplit {
                first: chunk(d1, 4),
                extra: vec![chunk(d2, 2)],
                closed_remainder_quantity: rust_decimal::Decimal::from(3),
                excess_quantity: rust_decimal::Decimal::ZERO,
            })
        );
        // Excess delivery across multiple dates (5 + 4 + 3 = 12 of 9 -> +3 excess).
        assert_eq!(
            plan_service_delivery(
                nine,
                price,
                true,
                d1,
                Some(vec![chunk(d1, 5), chunk(d2, 4), chunk(d3, 3)]),
                false,
            ),
            Ok(DeliveryExecutionPlan::DeliverInPlaceAndSplit {
                first: chunk(d1, 5),
                extra: vec![chunk(d2, 4), chunk(d3, 3)],
                closed_remainder_quantity: rust_decimal::Decimal::ZERO,
                excess_quantity: rust_decimal::Decimal::from(3),
            })
        );
        // Guards: splitting/changing qty on invoiced or service-group line refused.
        assert!(matches!(
            plan_service_delivery(nine, price, false, d1, Some(vec![chunk(d1, 6)]), false),
            Err(DeliveryPlanError::SplitNotAllowed(_))
        ));
        assert!(matches!(
            plan_service_delivery(
                nine,
                price,
                false,
                d1,
                Some(vec![chunk(d1, 4), chunk(d2, 5)]),
                false,
            ),
            Err(DeliveryPlanError::SplitNotAllowed(_))
        ));
    }

    #[test]
    fn estimate_outdated_skips_unquoted_keep_signature_lines_until_quoted() {
        // Regular open planned line participates.
        assert!(estimate_outdated_includes_order_line(
            false, false, false, false, false
        ));
        // Basket actuals never trigger estimate_outdated.
        assert!(!estimate_outdated_includes_order_line(
            false, true, false, false, false
        ));
        // Keep-signature operational line is excluded while not yet in the quote (QA T1-11).
        assert!(!estimate_outdated_includes_order_line(
            false, false, true, false, false
        ));
        // Once a newer quote references that line, it re-enters estimate_outdated tracking.
        assert!(estimate_outdated_includes_order_line(
            false, false, true, false, true
        ));
        // Cancelled lines never participate; invoiced lines participate only when quoted.
        assert!(!estimate_outdated_includes_order_line(
            true, false, false, false, true
        ));
        assert!(!estimate_outdated_includes_order_line(
            false, false, false, true, false
        ));
        assert!(estimate_outdated_includes_order_line(
            false, false, false, true, true
        ));
    }

    /// Owner 2026-12-09 (QA T5-41): the pass-through lines of a counterparty
    /// invoice stay out of the order margin, less what credit notes took.
    #[test]
    fn counterparty_passthrough_net_follows_lines_and_credits() {
        let dec = |value: &str| value.parse::<rust_decimal::Decimal>().unwrap();
        let lines = serde_json::json!([
            { "line_net": "190.00", "vat_category": "standard", "is_cost_passthrough": false },
            { "line_net": "200.00", "vat_category": "pass_through", "is_cost_passthrough": true },
            // A line issued before tax profiles keeps its stored flag.
            { "line_net": "10.00", "is_cost_passthrough": true },
        ]);
        let none = serde_json::json!([]);
        assert_eq!(
            counterparty_passthrough_net(&lines, dec("400"), &none, dec("400")),
            dec("210")
        );
        // A credit note on the pass-through line lowers it; one on the own
        // service does not.
        let line_credits = serde_json::json!([
            { "amount_net": "50.00", "line_items": [
                { "invoice_line_index": 1, "line_net": "50.00", "is_cost_passthrough": true }
            ] },
            { "amount_net": "40.00", "line_items": [
                { "invoice_line_index": 0, "line_net": "40.00", "is_cost_passthrough": false }
            ] },
        ]);
        assert_eq!(
            counterparty_passthrough_net(&lines, dec("400"), &line_credits, dec("310")),
            dec("160")
        );
        // A legacy credit note without lines counts pro rata: 100 × 210 / 400.
        let legacy = serde_json::json!([{ "amount_net": "100.00", "line_items": null }]);
        assert_eq!(
            counterparty_passthrough_net(&lines, dec("400"), &legacy, dec("300")),
            dec("157.5")
        );
        // Never above what is left of the invoice.
        assert_eq!(
            counterparty_passthrough_net(&lines, dec("400"), &none, dec("120")),
            dec("120")
        );
        let own_only = serde_json::json!([{ "line_net": "190.00", "vat_category": "standard" }]);
        assert_eq!(
            counterparty_passthrough_net(&own_only, dec("190"), &none, dec("190")),
            dec("0")
        );
    }
}
