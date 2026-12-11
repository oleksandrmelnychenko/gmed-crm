use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::Datelike;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::patient_notice_language::Texts as PatientNoticeTexts;
use crate::routes::me::resolve_self_patient_id;
use crate::services::interpreter_booking_links as booking_links;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::access::resource_access::{
    AccessCapability, ResourceAccessDecision, ResourceAccessRequest, ResourceType,
};
use gmed_domain::role::Role;
use sqlx::Row;

mod order_batch;
mod order_interpreters;

const APPOINTMENT_SCHEDULE_CONSTRAINTS: &[&str] = &[
    "appointments_patient_schedule_excl",
    "appointments_interpreter_schedule_excl",
    "appointments_doctor_schedule_excl",
];

const INTERPRETER_HOURS_SERVICE_KEY: &str = "interpreter_hours";
const MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY: &str = "treatment_organization";
const INTERPRETER_REPORT_BILLING_SYNC_INTERVAL_SECS: u64 = 60 * 60;
const CONCIERGE_COORDINATE_TASK_PREFIX: &str = "Coordinate concierge service:";
const CONCIERGE_RECEIPTS_TASK_PREFIX: &str = "Collect concierge receipts:";
const CONCIERGE_REMINDER_PREFIX: &str = "Upcoming concierge service:";
const CONCIERGE_CHECKLIST_ITEMS: [(&str, &str); 4] = [
    ("preparation", "Confirm travel / service booking details"),
    (
        "preparation",
        "Coordinate provider, transfer, hotel or VIP service",
    ),
    (
        "execution",
        "Support patient during the concierge service window",
    ),
    (
        "followup",
        "Collect confirmations, receipts and handoff notes",
    ),
];

#[derive(Default, Clone, Copy, Debug)]
pub struct InterpreterReportBillingSyncSummary {
    /// New order lines inserted because the order had no planned interpreter line.
    pub leistungen_created: u64,
    /// Planned interpreter lines converted into the approved actual hours.
    pub planned_lines_consumed: u64,
    pub already_synced: u64,
    pub missing_order: u64,
    pub missing_catalog: u64,
}

struct InterpreterReportBillingCandidate {
    report_id: Uuid,
    appointment_id: Uuid,
    order_id: Option<Uuid>,
    patient_id: Uuid,
    appointment_title: String,
    appointment_date: chrono::NaiveDate,
    interpreter_name: String,
    hours: rust_decimal::Decimal,
    approved_by: Option<Uuid>,
    approved_at: Option<chrono::DateTime<chrono::Utc>>,
}

struct AgencyServiceBillingItem {
    id: Uuid,
    price_version_id: Option<Uuid>,
    service_key: String,
    service_name: String,
    unit_price: rust_decimal::Decimal,
    currency: String,
    vat_rate: rust_decimal::Decimal,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me/appointments", get(list_my_appointments))
        .route(
            "/me/appointment-requests",
            get(list_my_appointment_requests).post(create_my_appointment_request),
        )
        .route(
            "/me/appointment-requests/{id}/withdraw",
            post(withdraw_my_appointment_request),
        )
        .route(
            "/appointments/requests/{id}/cancel",
            post(cancel_appointment_request),
        )
        .route(
            "/orders/{id}/appointments/release-to-portal",
            post(release_order_appointments_to_portal),
        )
        .route("/appointments/meta/interpreters", get(list_interpreters))
        .route("/appointments/meta/staff", get(list_staff))
        .route("/appointments/meta/conflicts", get(get_conflicts))
        .route("/appointments/meta/attention", get(list_attention_items))
        .route("/appointments/requests", get(list_appointment_requests))
        .route("/appointments/my-reports", get(list_my_reports))
        .route(
            "/appointments/requests/{id}/review",
            post(review_appointment_request),
        )
        .route(
            "/appointments/requests/{id}/convert",
            post(convert_appointment_request),
        )
        .route(
            "/appointments",
            get(list_appointments).post(create_appointment),
        )
        .route(
            "/appointments/{id}",
            get(get_appointment).delete(delete_appointment),
        )
        .route("/appointments/{id}/update", post(update_appointment))
        .route("/appointments/{id}/status", post(update_status))
        .route(
            "/appointments/{id}/assign-interpreter",
            post(assign_interpreter),
        )
        .route(
            "/orders/{id}/appointments/assign-interpreter",
            post(order_interpreters::assign_order_interpreter),
        )
        .route(
            "/orders/{id}/appointments/batch",
            post(order_batch::create_order_appointments),
        )
        .route(
            "/orders/{id}/appointments/busy",
            get(order_batch::list_order_busy_time),
        )
        .route(
            "/appointments/{id}/interpreter-response",
            post(interpreter_response),
        )
        .route(
            "/appointments/{id}/checklist",
            get(list_checklist).post(add_checklist_item),
        )
        .route(
            "/appointments/{id}/checklist/{item_id}/complete",
            post(complete_checklist),
        )
        .route(
            "/appointments/{id}/reminders",
            get(list_reminders).post(add_reminder),
        )
        .route(
            "/appointments/{id}/reminders/{reminder_id}/complete",
            post(complete_reminder),
        )
        .route(
            "/appointments/{id}/communications",
            get(list_communications).post(create_communication),
        )
        .route(
            "/appointments/{id}/communications/{communication_id}/status",
            post(update_communication_status),
        )
        .route(
            "/appointments/{id}/report",
            get(get_report).post(submit_report),
        )
        .route("/appointments/{id}/report/approve", post(approve_report))
        .route("/appointments/{id}/report/reject", post(reject_report))
}

pub(super) const MAX_ADDITIONAL_DOCTORS: usize = 20;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct AdditionalAppointmentDoctorInput {
    pub(crate) provider_id: Uuid,
    pub(crate) doctor_id: Uuid,
}

#[derive(Deserialize)]
struct CreateAppointment {
    patient_id: Uuid,
    followup_milestone: Option<String>,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    #[serde(default)]
    additional_doctors: Option<Vec<AdditionalAppointmentDoctorInput>>,
    owner_user_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    /// The visit's own mark «an interpreter is needed». Absent leaves the
    /// decision to the planning of the visit's order.
    interpreter_needed: Option<bool>,
    order_id: Option<Uuid>,
    appointment_type: String,
    skip_medical_provider_binding: Option<bool>,
    care_path_kind: Option<String>,
    title: String,
    date: String,
    /// The day the visit ends when that is later than `date`.
    end_date: Option<String>,
    time_start: Option<String>,
    time_end: Option<String>,
    /// The visit takes its days as a whole (a hospital stay): no times, and
    /// it does not hold the patient's time (client list 2026-12-10).
    #[serde(default)]
    all_day: bool,
    location: Option<String>,
    category: Option<String>,
    notes: Option<String>,
    recurrence_frequency: Option<String>,
    recurrence_interval: Option<i32>,
    recurrence_count: Option<i32>,
    recurrence_until: Option<String>,
    /// When `true` for a `non_medical` appointment, skip auto-bootstrapping
    /// default concierge workflow tasks/reminders/services (used by the order
    /// planner for calendar-only non-medical slots and for explicit
    /// appointment + concierge_service pairs).
    #[serde(default)]
    skip_concierge_bootstrap: bool,
}

#[derive(Deserialize)]
struct UpdateAppointment {
    provider_id: Option<Uuid>,
    /// Absent keeps the current milestone; an explicit null clears it.
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    followup_milestone: Option<Option<String>>,
    doctor_id: Option<Uuid>,
    /// Absent keeps existing additional doctors; an explicit array replaces them.
    #[serde(default)]
    additional_doctors: Option<Vec<AdditionalAppointmentDoctorInput>>,
    owner_user_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    /// The visit's own mark «an interpreter is needed». Absent keeps what is
    /// stored (a visit nobody marked follows its order's planning).
    interpreter_needed: Option<bool>,
    /// Absent keeps the current order link; an explicit null removes it.
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_uuid")]
    order_id: Option<Option<Uuid>>,
    appointment_type: Option<String>,
    skip_medical_provider_binding: Option<bool>,
    care_path_kind: Option<String>,
    checklist_phase: Option<String>,
    title: String,
    date: String,
    /// The day the visit ends when that is later than `date`. Absent keeps
    /// the visit's length in days (a move in the calendar); an explicit null
    /// or the visit's own day makes it a same-day visit.
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    end_date: Option<Option<String>>,
    time_start: Option<String>,
    time_end: Option<String>,
    /// Absent keeps the mark of a visit without times; a visit given times
    /// is never all-day.
    all_day: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    location: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    category: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    notes: Option<Option<String>>,
    /// The visit's own line in the patient's treatment plan. Absent keeps it;
    /// an explicit null or blank clears it.
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    patient_plan_text: Option<Option<String>>,
    /// The preparation note printed under the visit's day in the plan.
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    patient_preparation_note: Option<Option<String>>,
    recurrence_frequency: Option<String>,
    recurrence_interval: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_i32")]
    recurrence_count: Option<Option<i32>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    recurrence_until: Option<Option<String>>,
    recurrence_scope: Option<String>,
}

fn deserialize_explicit_nullable_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

fn deserialize_explicit_nullable_i32<'de, D>(
    deserializer: D,
) -> Result<Option<Option<i32>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<i32>::deserialize(deserializer)?))
}

fn is_valid_followup_milestone(value: &str) -> bool {
    matches!(
        value,
        "post_1w" | "post_1m" | "post_6m" | "doctor" | "package_end"
    )
}

fn deserialize_explicit_nullable_uuid<'de, D>(
    deserializer: D,
) -> Result<Option<Option<Uuid>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<Uuid>::deserialize(deserializer)?))
}

#[derive(Clone)]
struct AppointmentRecurrence {
    frequency: String,
    interval: i32,
    count: Option<i32>,
    until: Option<chrono::NaiveDate>,
    end_mode: String,
}

#[derive(Deserialize)]
struct StatusUpdate {
    status: String,
    recurrence_scope: Option<String>,
    /// Cancelling: reverse the billing of approved interpreter reports (their
    /// order line is cancelled, with a credit note when a released invoice
    /// bills it) in the same transaction (decision 2026-09-29).
    #[serde(default)]
    reverse_billing: Option<bool>,
    billing_reversal_reason: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppointmentRecurrenceScope {
    Single,
    Following,
    Series,
}

struct AppointmentUpdateTarget {
    id: Uuid,
    patient_id: Uuid,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    interpreter_response: Option<String>,
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    location: Option<String>,
}

#[derive(Deserialize)]
struct AssignInterpreter {
    #[serde(default)]
    interpreter_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct InterpreterResponseReq {
    response: String,
    /// Why the interpreter needs clarification or declines; shown to the
    /// patient manager. Ignored for an acceptance.
    comment: Option<String>,
}

const INTERPRETER_RESPONSE_COMMENT_MAX_CHARS: usize = 1000;

#[derive(Deserialize)]
struct ChecklistItem {
    phase: String,
    item_text: String,
}

#[derive(Deserialize)]
struct SubmitReport {
    hours: f64,
    report_text: Option<String>,
}

#[derive(Deserialize)]
struct CreateReminder {
    user_id: Uuid,
    remind_at: String,
    title: String,
    description: Option<String>,
}

#[derive(Deserialize)]
struct CreateCommunication {
    target_type: String,
    direction: String,
    channel: String,
    status: String,
    subject: String,
    message: Option<String>,
    contact_name: Option<String>,
    due_at: Option<String>,
}

#[derive(Deserialize)]
struct UpdateCommunicationStatus {
    status: String,
}

#[derive(Deserialize)]
struct RejectReport {
    notes: Option<String>,
}

/// Optional body of a report approval: the reviewer's note, kept with the
/// decision like a rejection note.
#[derive(Deserialize, Default)]
struct ApproveReport {
    notes: Option<String>,
    /// The hours the reviewer saw. The interpreter may change a pending
    /// report, so an approval of other hours is refused instead of billed.
    expected_hours: Option<f64>,
}

fn parse_approve_report(body: &[u8]) -> Result<ApproveReport, axum::response::Response> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(ApproveReport::default());
    }
    serde_json::from_slice(body)
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid approval body"))
}

/// The reviewer's note of an approval. The body is optional (an empty body,
/// even with a JSON content type, means no note); a blank note is none.
fn approve_report_note(body: &[u8]) -> Result<Option<String>, axum::response::Response> {
    Ok(parse_approve_report(body)?
        .notes
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty()))
}

/// The hours the reviewer saw when approving, if the client sent them.
fn approve_report_expected_hours(
    body: &[u8],
) -> Result<Option<rust_decimal::Decimal>, axum::response::Response> {
    match parse_approve_report(body)?.expected_hours {
        None => Ok(None),
        Some(value) => rust_decimal::Decimal::try_from(value)
            .map(Some)
            .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid expected_hours")),
    }
}

#[derive(Deserialize)]
struct ListAppointmentsQuery {
    search: Option<String>,
    appointment_type: Option<String>,
    care_path_kind: Option<String>,
    status: Option<String>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    provider_taxonomy_node_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    date_from: Option<String>,
    date_to: Option<String>,
}

#[derive(Deserialize)]
struct ListAppointmentRequestsQuery {
    status: Option<String>,
    patient_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct CreateMyAppointmentRequest {
    appointment_type: String,
    care_path_kind: Option<String>,
    order_id: Option<Uuid>,
    preferred_date_from: Option<String>,
    preferred_date_to: Option<String>,
    preferred_time_of_day: Option<String>,
    requested_provider_id: Option<Uuid>,
    requested_doctor_id: Option<Uuid>,
    specialty: Option<String>,
    location: Option<String>,
    reason: Option<String>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct ReviewAppointmentRequest {
    status: String,
    review_note: Option<String>,
}

#[derive(Deserialize, Default)]
struct CancelAppointmentRequestBody {
    reason: Option<String>,
}

#[derive(Deserialize)]
struct ConvertAppointmentRequest {
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    order_id: Option<Uuid>,
    skip_medical_provider_binding: Option<bool>,
    title: String,
    date: String,
    /// The day the visit ends when that is later than `date`.
    end_date: Option<String>,
    time_start: Option<String>,
    time_end: Option<String>,
    location: Option<String>,
    category: Option<String>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct AppointmentConflictsQuery {
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    /// Optional comma-separated list of doctor UUIDs (primary + additional doctors).
    doctor_ids: Option<String>,
    appointment_id: Option<Uuid>,
    date: String,
    /// The day the visit ends when that is later than `date`.
    end_date: Option<String>,
    time_start: Option<String>,
    time_end: Option<String>,
}

#[derive(Serialize)]
struct InterpreterOptionResponse {
    id: Uuid,
    name: String,
    role: String,
    /// False for a blocked, terminated or AVV-less (external) interpreter:
    /// kept for filters and existing bookings, not offered for new ones.
    assignable: bool,
}

#[derive(Serialize)]
struct StaffOptionResponse {
    id: Uuid,
    name: String,
    role: String,
}

struct AppointmentCommunicationContext {
    appointment_id: Uuid,
    patient_id: Uuid,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    appointment_type: String,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
}

fn is_valid_patient_request_time_of_day(value: &str) -> bool {
    matches!(
        value,
        "morning" | "midday" | "afternoon" | "evening" | "flexible"
    )
}

fn is_valid_appointment_request_status(value: &str) -> bool {
    matches!(
        value,
        "requested" | "approved" | "rejected" | "converted" | "cancelled"
    )
}

fn is_valid_review_status(value: &str) -> bool {
    matches!(value, "approved" | "rejected")
}

/// The patient reads who the doctor was only for a visit that took place
/// (owner 2026-11-28): a completed one, or one whose day has passed. A visit
/// still ahead names the clinic, not the doctor.
fn patient_visit_took_place(
    status: &str,
    date: Option<chrono::NaiveDate>,
    today: chrono::NaiveDate,
) -> bool {
    status == "completed" || date.is_some_and(|day| day < today)
}

/// The title of a visit still ahead as the patient reads it: a title that
/// names the doctor (older visits from the planning grid were titled after
/// the doctor) loses the name, and an empty rest becomes the clinic's name.
fn patient_visit_title(
    title: &str,
    doctor_name: Option<&str>,
    provider_name: Option<&str>,
    took_place: bool,
) -> String {
    let doctor = doctor_name.map(str::trim).unwrap_or_default();
    if took_place || doctor.is_empty() {
        return title.to_string();
    }
    let rest = if title.trim().to_lowercase() == doctor.to_lowercase() {
        String::new()
    } else if title.contains(doctor) {
        title.replace(doctor, " ")
    } else {
        return title.to_string();
    };
    let rest = rest
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '–' | '—' | ':' | ',' | '·' | '/' | '(' | ')')
        })
        .to_string();
    if !rest.is_empty() {
        return rest;
    }
    provider_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("Termin")
        .to_string()
}

fn build_patient_appointment_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let took_place = patient_visit_took_place(
        &row.try_get::<String, _>("status").unwrap_or_default(),
        // A visit over several days took place once its last day is over.
        row.try_get::<chrono::NaiveDate, _>("date")
            .ok()
            .map(|date| {
                appointment_last_day(
                    date,
                    row.try_get::<Option<chrono::NaiveDate>, _>("end_date")
                        .unwrap_or_default(),
                )
            }),
        crate::app_time::today(),
    );
    let doctor_name = row
        .try_get::<Option<String>, _>("doctor_name")
        .unwrap_or_default();
    let provider_name = row
        .try_get::<Option<String>, _>("provider_name")
        .unwrap_or_default();
    let title = {
        let mut cleaned = row.try_get::<String, _>("title").unwrap_or_default();
        if !took_place {
            let names: Vec<String> = row
                .try_get::<Option<String>, _>("primary_doctor_name")
                .unwrap_or_default()
                .into_iter()
                .chain(
                    row.try_get::<serde_json::Value, _>("additional_doctors")
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|item| {
                            item.get("doctor_name")
                                .and_then(|value| value.as_str())
                                .map(ToOwned::to_owned)
                        }),
                )
                .chain(doctor_name.clone())
                .collect();
            for name in names {
                cleaned =
                    patient_visit_title(&cleaned, Some(&name), provider_name.as_deref(), false);
            }
        }
        cleaned
    };
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "title": title,
        "date": row.try_get::<chrono::NaiveDate, _>("date").map(|value| value.to_string()).unwrap_or_default(),
        "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
        "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
        "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
        "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
        "appointment_type": row.try_get::<String, _>("appointment_type").unwrap_or_default(),
        "care_path_kind": row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string()),
        "followup_milestone": row.try_get::<Option<String>, _>("followup_milestone").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "location": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
        "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "doctor_name": if took_place {
            doctor_name
        } else {
            None
        },
        "additional_doctors": if took_place {
            row.try_get::<serde_json::Value, _>("additional_doctors")
                .unwrap_or_else(|_| serde_json::json!([]))
        } else {
            serde_json::json!([])
        },
        // The satisfaction survey asks about the interpreter only for a visit that had one.
        "has_interpreter": row.try_get::<bool, _>("has_interpreter").unwrap_or(false),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

fn build_appointment_request_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
        "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
        "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default(),
        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        "appointment_type": row.try_get::<String, _>("appointment_type").unwrap_or_default(),
        "care_path_kind": row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string()),
        "followup_milestone": row.try_get::<Option<String>, _>("followup_milestone").unwrap_or_default(),
        "preferred_date_from": row.try_get::<Option<chrono::NaiveDate>, _>("preferred_date_from").unwrap_or_default().map(|value| value.to_string()),
        "preferred_date_to": row.try_get::<Option<chrono::NaiveDate>, _>("preferred_date_to").unwrap_or_default().map(|value| value.to_string()),
        "preferred_time_of_day": row.try_get::<Option<String>, _>("preferred_time_of_day").unwrap_or_default(),
        "requested_provider_id": row.try_get::<Option<Uuid>, _>("requested_provider_id").unwrap_or_default(),
        "requested_provider_name": row.try_get::<Option<String>, _>("requested_provider_name").unwrap_or_default(),
        "requested_doctor_id": row.try_get::<Option<Uuid>, _>("requested_doctor_id").unwrap_or_default(),
        "requested_doctor_name": row.try_get::<Option<String>, _>("requested_doctor_name").unwrap_or_default(),
        "specialty": row.try_get::<Option<String>, _>("specialty").unwrap_or_default(),
        "location": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
        "reason": row.try_get::<Option<String>, _>("reason").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "review_note": row.try_get::<Option<String>, _>("review_note").unwrap_or_default(),
        "reviewed_by": row.try_get::<Option<Uuid>, _>("reviewed_by").unwrap_or_default(),
        "reviewed_by_name": row.try_get::<Option<String>, _>("reviewed_by_name").unwrap_or_default(),
        "reviewed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("reviewed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "requested_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "converted_appointment_id": row.try_get::<Option<Uuid>, _>("converted_appointment_id").unwrap_or_default(),
        "converted_appointment_title": row.try_get::<Option<String>, _>("converted_appointment_title").unwrap_or_default(),
        "converted_appointment_date": row.try_get::<Option<chrono::NaiveDate>, _>("converted_appointment_date").unwrap_or_default().map(|value| value.to_string()),
        "cancelled_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("cancelled_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "cancellation_reason": row.try_get::<Option<String>, _>("cancellation_reason").unwrap_or_default(),
        "cancelled_by_patient": row.try_get::<bool, _>("cancelled_by_patient").unwrap_or(false),
    })
}

/// The patient's own appointment request as the portal returns it: the
/// request, its status and the review note answering it, without who on the
/// staff reviewed it.
fn build_portal_appointment_request_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let mut value = build_appointment_request_json(row);
    if let Some(map) = value.as_object_mut() {
        map.remove("reviewed_by");
        map.remove("reviewed_by_name");
        let converted_released = row
            .try_get::<Option<bool>, _>("converted_appointment_released")
            .ok()
            .flatten()
            .unwrap_or(true);
        if !converted_released {
            map.insert(
                "converted_appointment_id".to_string(),
                serde_json::Value::Null,
            );
            map.insert(
                "converted_appointment_title".to_string(),
                serde_json::Value::Null,
            );
            map.insert(
                "converted_appointment_date".to_string(),
                serde_json::Value::Null,
            );
        }
    }
    value
}

async fn load_appointment_request_row(
    state: &AppState,
    request_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(
        r#"SELECT par.id, par.patient_id, par.requested_by, par.order_id, par.appointment_type,
                  par.care_path_kind,
                  par.preferred_date_from, par.preferred_date_to, par.preferred_time_of_day,
                  par.requested_provider_id, par.requested_doctor_id, par.specialty, par.location,
                  par.reason, par.notes, par.status, par.review_note, par.reviewed_by,
                  par.reviewed_at, par.requested_at, par.converted_appointment_id,
                  par.cancelled_at, par.cancellation_reason, par.cancelled_by_patient,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  o.order_number,
                  provider.name AS requested_provider_name,
                  doctor.name AS requested_doctor_name,
                  reviewer.name AS reviewed_by_name,
                  converted.title AS converted_appointment_title,
                  converted.date AS converted_appointment_date,
                  (converted.portal_released_at IS NOT NULL) AS converted_appointment_released
           FROM patient_appointment_requests par
           JOIN patients p ON p.id = par.patient_id
           LEFT JOIN orders o ON o.id = par.order_id
           LEFT JOIN providers provider ON provider.id = par.requested_provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = par.requested_doctor_id
           LEFT JOIN users reviewer ON reviewer.id = par.reviewed_by
           LEFT JOIN appointments converted ON converted.id = par.converted_appointment_id
           WHERE par.id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "load appointment request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load appointment request",
        )
    })
}

async fn list_my_appointments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.appointment_type,
                  a.care_path_kind, a.followup_milestone,
                  a.status, a.location, a.category, a.created_at,
                  (a.interpreter_id IS NOT NULL AND a.interpreter_response IS DISTINCT FROM 'declined') AS has_interpreter,
                  provider.name AS provider_name,
                  doctor.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(doctor.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors
           FROM appointments a
           LEFT JOIN providers provider ON provider.id = a.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   COALESCE(
                       jsonb_agg(
                           jsonb_build_object(
                               'provider_id', adp.provider_id,
                               'provider_name', adp_provider.name,
                               'doctor_id', adp.doctor_id,
                               'doctor_name', adp_doctor.name
                           )
                           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                       ),
                       '[]'::jsonb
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
             AND a.appointment_type <> 'internal'
             -- Only the plan released to the patient (owner decision 2026-11-02).
             AND a.portal_released_at IS NOT NULL
             AND portal_item_visible(a.patient_id, 'appointment', a.id::text)
           ORDER BY CASE WHEN COALESCE(a.end_date, a.date) >= current_date THEN 0 ELSE 1 END,
                    CASE WHEN COALESCE(a.end_date, a.date) >= current_date THEN a.date END ASC,
                    CASE WHEN COALESCE(a.end_date, a.date) < current_date THEN a.date END DESC,
                    a.time_start"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(build_patient_appointment_json)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my appointments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointments",
            )
        }
    }
}

async fn list_my_appointment_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT par.id, par.patient_id, par.requested_by, par.order_id, par.appointment_type,
                  par.care_path_kind,
                  par.preferred_date_from, par.preferred_date_to, par.preferred_time_of_day,
                  par.requested_provider_id, par.requested_doctor_id, par.specialty, par.location,
                  par.reason, par.notes, par.status, par.review_note, par.reviewed_by,
                  par.reviewed_at, par.requested_at,
                  CASE WHEN converted.portal_released_at IS NOT NULL THEN par.converted_appointment_id ELSE NULL END AS converted_appointment_id,
                  par.cancelled_at, par.cancellation_reason, par.cancelled_by_patient,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  o.order_number,
                  provider.name AS requested_provider_name,
                  doctor.name AS requested_doctor_name,
                  reviewer.name AS reviewed_by_name,
                  CASE WHEN converted.portal_released_at IS NOT NULL THEN converted.title ELSE NULL END AS converted_appointment_title,
                  CASE WHEN converted.portal_released_at IS NOT NULL THEN converted.date ELSE NULL END AS converted_appointment_date
           FROM patient_appointment_requests par
           JOIN patients p ON p.id = par.patient_id
           LEFT JOIN orders o ON o.id = par.order_id
           LEFT JOIN providers provider ON provider.id = par.requested_provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = par.requested_doctor_id
           LEFT JOIN users reviewer ON reviewer.id = par.reviewed_by
           LEFT JOIN appointments converted ON converted.id = par.converted_appointment_id
           WHERE par.patient_id = $1
             AND par.requested_by = $2
             -- A closed cabinet keeps a request only with its kept visit.
             AND portal_item_visible(par.patient_id, 'appointment', par.converted_appointment_id::text)
           ORDER BY par.requested_at DESC"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(build_portal_appointment_request_json)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my appointment requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment requests",
            )
        }
    }
}

async fn create_my_appointment_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateMyAppointmentRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if !matches!(body.appointment_type.as_str(), "medical" | "non_medical") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Appointment request type must be medical or non_medical",
        );
    }
    let care_path_kind = normalize_care_path_kind_input(body.care_path_kind.clone());
    if let Err(message) =
        validate_care_path_kind_for_appointment_type(&body.appointment_type, &care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }

    let preferred_date_from = match parse_query_date(body.preferred_date_from.clone(), "date_from")
    {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid preferred_date_from (YYYY-MM-DD)",
            );
        }
    };
    let preferred_date_to = match parse_query_date(body.preferred_date_to.clone(), "date_to") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid preferred_date_to (YYYY-MM-DD)",
            );
        }
    };

    // Coded: the portal shows both refusals in its own language (global QA 2026-11-10).
    if let (Some(from), Some(to)) = (preferred_date_from, preferred_date_to)
        && to < from
    {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "appointment_request_dates_inverted",
            "preferred_date_to must be on or after preferred_date_from",
        );
    }
    // A visit is asked for today or later (German calendar day).
    let today = crate::app_time::today();
    if preferred_date_from.is_some_and(|date| date < today)
        || preferred_date_to.is_some_and(|date| date < today)
    {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "appointment_request_date_in_past",
            "Preferred dates must not lie in the past",
        );
    }

    let preferred_time_of_day = normalize_optional_text(body.preferred_time_of_day);
    if let Some(ref value) = preferred_time_of_day
        && !is_valid_patient_request_time_of_day(value)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "preferred_time_of_day must be morning, midday, afternoon, evening or flexible",
        );
    }

    if (body.requested_provider_id.is_some() || body.requested_doctor_id.is_some())
        && let Err(resp) = validate_provider_doctor_context(
            &state,
            body.requested_provider_id,
            body.requested_doctor_id,
            &body.appointment_type,
        )
        .await
    {
        return resp;
    }
    if let Err(resp) = ensure_provider_accepts_new_work(&state, body.requested_provider_id).await {
        return resp;
    }

    if let Some(order_id) = body.order_id
        && let Err(resp) =
            ensure_appointment_order_link_allowed(&state, &auth, patient_id, order_id).await
    {
        return resp;
    }

    let reason = normalize_optional_text(body.reason);
    let notes = normalize_optional_text(body.notes);
    let specialty = normalize_optional_text(body.specialty);
    let location = normalize_optional_text(body.location);

    if preferred_date_from.is_none() && preferred_date_to.is_none() && reason.is_none() {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "appointment_request_date_or_reason_required",
            "Appointment request must include a preferred date or a reason",
        );
    }

    let open_request_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM patient_appointment_requests
               WHERE patient_id = $1
                 AND requested_by = $2
                 AND appointment_type = $3
                 AND care_path_kind = $4
                 AND status IN ('requested', 'approved')
           )"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(&body.appointment_type)
    .bind(&care_path_kind)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);

    // Coded: the patient portal shows it translated (QA C2-11).
    if open_request_exists {
        return coded_err(
            StatusCode::CONFLICT,
            "appointment_request_open_exists",
            "An open appointment request of this type already exists",
        );
    }

    let request_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patient_appointment_requests (
                patient_id, requested_by, order_id, appointment_type, care_path_kind, preferred_date_from,
                preferred_date_to, preferred_time_of_day, requested_provider_id,
                requested_doctor_id, specialty, location, reason, notes
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9,
                $10, $11, $12, $13, $14
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(body.order_id)
    .bind(&body.appointment_type)
    .bind(&care_path_kind)
    .bind(preferred_date_from)
    .bind(preferred_date_to)
    .bind(preferred_time_of_day.clone())
    .bind(body.requested_provider_id)
    .bind(body.requested_doctor_id)
    .bind(specialty.clone())
    .bind(location.clone())
    .bind(reason.clone())
    .bind(notes.clone())
    .fetch_one(&state.db)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            // The partial unique index (uniq_patient_appointment_requests_open) is the
            // race-safe backstop for the EXISTS pre-check above: a concurrent request
            // that slipped through the check trips it here.
            if e.as_database_error()
                .is_some_and(|db| db.is_unique_violation())
            {
                return coded_err(
                    StatusCode::CONFLICT,
                    "appointment_request_open_exists",
                    "An open appointment request of this type already exists",
                );
            }
            tracing::error!(error = %e, user_id = %auth.user_id, "create appointment request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment request",
            );
        }
    };

    let appointment_type = body.appointment_type.clone();

    state.audit_sender.try_send(audit::domain_event(
        "create_appointment_request",
        Some(auth.user_id),
        "appointment_request",
        Some(request_id),
        serde_json::json!({
            "patient_id": patient_id,
            "appointment_type": appointment_type.clone(),
            "care_path_kind": care_path_kind.clone(),
            "preferred_date_from": preferred_date_from.map(|value| value.to_string()),
            "preferred_date_to": preferred_date_to.map(|value| value.to_string()),
            "preferred_time_of_day": preferred_time_of_day,
            "requested_provider_id": body.requested_provider_id,
            "requested_doctor_id": body.requested_doctor_id,
            "order_id": body.order_id,
        }),
    ));

    let patient_label = sqlx::query(
        r#"SELECT patient_id, trim(concat_ws(' ', first_name, last_name)) AS patient_name
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|row| {
        let pid = row.try_get::<String, _>("patient_id").unwrap_or_default();
        let name = row.try_get::<String, _>("patient_name").unwrap_or_default();
        if pid.is_empty() {
            name
        } else if name.is_empty() {
            pid
        } else {
            format!("{pid} · {name}")
        }
    })
    .unwrap_or_else(|| "Patient".to_string());

    // The same recipients as a service request: the patient's managers, and
    // every CEO while the patient has no manager (owner 2026-12-10: a medical
    // request reached only the one assigned CEO).
    let recipients =
        super::portal_requests::patient_request_recipients(&state.db, patient_id, None)
            .await
            .unwrap_or_default();
    if let Ok(notification_rows) = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           SELECT recipient_id, 'appointment_request', $2, $3, 'appointment_request', $1, $5
           FROM unnest($4::uuid[]) AS recipient_id
           RETURNING id, user_id"#,
    )
    .bind(request_id)
    .bind(format!("New appointment request: {patient_label}"))
    .bind("A patient requested appointment planning through the portal.")
    .bind(&recipients)
    .bind(serde_json::json!({
        "patient_label": patient_label,
        "appointment_type": appointment_type.clone(),
        "specialty": specialty.clone(),
        "preferred_date_from": preferred_date_from.map(|value| value.to_string()),
    }))
    .fetch_all(&state.db)
    .await
    {
        for notification_row in notification_rows {
            let notification_id = notification_row
                .try_get::<Uuid, _>("id")
                .unwrap_or_else(|_| Uuid::nil());
            let user_id = notification_row
                .try_get::<Uuid, _>("user_id")
                .unwrap_or_else(|_| Uuid::nil());
            if notification_id != Uuid::nil() && user_id != Uuid::nil() {
                crate::realtime::publish_notification_event(
                    &state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "appointment_request",
                        "entity_id": request_id,
                    }),
                )
                .await;
            }
        }
    }

    crate::realtime::publish_appointment_request_event(
        &state,
        Some(auth.user_id),
        "appointment_request.created",
        request_id,
        patient_id,
        Some(auth.user_id),
        serde_json::json!({
            "appointment_type": appointment_type,
            "care_path_kind": care_path_kind,
            "status": "requested",
        }),
    )
    .await;

    match load_appointment_request_row(&state, request_id).await {
        Ok(Some(row)) => (
            StatusCode::CREATED,
            Json(build_portal_appointment_request_json(&row)),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => resp,
    }
}

async fn list_appointment_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListAppointmentRequestsQuery>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Ceo, Role::CeoAssistant, Role::PatientManager])
    {
        return resp;
    }

    if let Some(ref status) = query.status
        && !is_valid_appointment_request_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid request status");
    }
    if let Some(patient_id) = query.patient_id
        && let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await
        && !matches!(auth.role, Role::Ceo | Role::CeoAssistant)
    {
        return resp;
    }

    let view_rule_scope = match super::patients::load_patient_view_rule_scope(&state, &auth).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let (denied_record_ids, deny_all_patients, allowed_record_ids) =
        explicit_patient_view_denials(&view_rule_scope);

    // The CEO Assistant reads everything, read-only (owner decision
    // 2026-10-11, QA final-C S3-C5).
    let scope_user_id = if matches!(auth.role, Role::Ceo | Role::CeoAssistant) {
        None
    } else {
        Some(auth.user_id)
    };

    match sqlx::query(
        r#"SELECT par.id, par.patient_id, par.requested_by, par.order_id, par.appointment_type,
                  par.care_path_kind,
                  par.preferred_date_from, par.preferred_date_to, par.preferred_time_of_day,
                  par.requested_provider_id, par.requested_doctor_id, par.specialty, par.location,
                  par.reason, par.notes, par.status, par.review_note, par.reviewed_by,
                  par.reviewed_at, par.requested_at, par.converted_appointment_id,
                  par.cancelled_at, par.cancellation_reason, par.cancelled_by_patient,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  o.order_number,
                  provider.name AS requested_provider_name,
                  doctor.name AS requested_doctor_name,
                  reviewer.name AS reviewed_by_name,
                  converted.title AS converted_appointment_title,
                  converted.date AS converted_appointment_date
           FROM patient_appointment_requests par
           JOIN patients p ON p.id = par.patient_id
           LEFT JOIN orders o ON o.id = par.order_id
           LEFT JOIN providers provider ON provider.id = par.requested_provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = par.requested_doctor_id
           LEFT JOIN users reviewer ON reviewer.id = par.reviewed_by
           LEFT JOIN appointments converted ON converted.id = par.converted_appointment_id
           WHERE ($1::text IS NULL OR par.status = $1)
             AND ($2::uuid IS NULL OR par.patient_id = $2)
             AND NOT (par.patient_id = ANY($4::uuid[]))
             AND (NOT $5::boolean OR par.patient_id = ANY($6::uuid[]))
             AND (
                $3::uuid IS NULL
                OR EXISTS(
                    SELECT 1
                    FROM patient_assignments pa
                    WHERE pa.patient_id = par.patient_id
                      AND pa.user_id = $3
                      AND pa.revoked_at IS NULL
                )
             )
           ORDER BY par.requested_at DESC"#,
    )
    .bind(query.status)
    .bind(query.patient_id)
    .bind(scope_user_id)
    .bind(&denied_record_ids)
    .bind(deny_all_patients)
    .bind(&allowed_record_ids)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(build_appointment_request_json)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list appointment requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment requests",
            )
        }
    }
}

async fn review_appointment_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<ReviewAppointmentRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::AppointmentsStatus) {
        return resp;
    }
    if !is_valid_review_status(&body.status) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Review status must be approved or rejected",
        );
    }

    let row = match load_appointment_request_row(&state, id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => return resp,
    };
    let patient_id = row
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    let requested_by = row
        .try_get::<Uuid, _>("requested_by")
        .unwrap_or_else(|_| Uuid::nil());
    let current_status = row.try_get::<String, _>("status").unwrap_or_default();

    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id).await
        && auth.role != Role::Ceo
    {
        return resp;
    }
    if current_status != "requested" {
        return err(
            StatusCode::CONFLICT,
            "Only requested appointment requests can be reviewed",
        );
    }

    let next_status = body.status.clone();
    let review_note = normalize_optional_text(body.review_note);
    // The status guard sits in the UPDATE itself, so a concurrent review or
    // conversion is never overwritten.
    match sqlx::query(
        r#"UPDATE patient_appointment_requests
           SET status = $2,
               review_note = $3,
               reviewed_by = $4,
               reviewed_at = now()
           WHERE id = $1
             AND status = 'requested'"#,
    )
    .bind(id)
    .bind(&next_status)
    .bind(review_note.clone())
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::CONFLICT,
                "Only requested appointment requests can be reviewed",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "review appointment request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to review appointment request",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "review_appointment_request",
        Some(auth.user_id),
        "appointment_request",
        Some(id),
        serde_json::json!({
            "patient_id": patient_id,
            "status": next_status.clone(),
            "review_note": review_note.clone(),
        }),
    ));

    if requested_by != Uuid::nil()
        && let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params) VALUES ($1, 'appointment_request_update', $2, $3, 'appointment_request', $4, $5) RETURNING id",
        )
        .bind(requested_by)
        .bind(format!("Appointment request {next_status}"))
        .bind(
            if next_status == "approved" {
                "Your appointment request was approved and is waiting for scheduling."
            } else {
                "Your appointment request was reviewed and rejected."
            },
        )
        .bind(id)
        .bind(serde_json::json!({ "status": next_status }))
        .fetch_one(&state.db)
        .await
    {
        crate::realtime::publish_notification_event(
            &state,
            requested_by,
            "notification.created",
            Some(notification_id),
            serde_json::json!({
                "entity_type": "appointment_request",
                "entity_id": id,
            }),
        )
        .await;
    }

    crate::realtime::publish_appointment_request_event(
        &state,
        Some(auth.user_id),
        "appointment_request.reviewed",
        id,
        patient_id,
        (requested_by != Uuid::nil()).then_some(requested_by),
        serde_json::json!({
            "status": next_status,
            "review_note": review_note,
        }),
    )
    .await;

    match load_appointment_request_row(&state, id).await {
        Ok(Some(row)) => Json(build_appointment_request_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => resp,
    }
}

/// The patient withdraws its own open (requested or approved) appointment
/// request in the portal; the request ends as `cancelled` (owner decision
/// 2026-09-28). The patient's managers are notified.
async fn withdraw_my_appointment_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    // The reason is optional for the patient; an empty body is fine.
    let body: CancelAppointmentRequestBody = if body.iter().all(u8::is_ascii_whitespace) {
        CancelAppointmentRequestBody::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(value) => value,
            Err(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid request body"),
        }
    };
    let reason = normalize_optional_text(body.reason);
    if reason
        .as_deref()
        .is_some_and(|value| value.chars().count() > 1000)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The reason must not exceed 1000 characters",
        );
    }
    cancel_open_appointment_request(&state, &auth, id, Some(patient_id), reason, true).await
}

/// Staff (CEO, patient manager with access to the patient) cancel an open
/// appointment request with a reason; the patient is notified.
async fn cancel_appointment_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<CancelAppointmentRequestBody>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::AppointmentsStatus) {
        return resp;
    }
    let reason = normalize_optional_text(body.reason);
    if !reason
        .as_deref()
        .is_some_and(|value| (3..=1000).contains(&value.chars().count()))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A cancellation reason of 3 to 1000 characters is required",
        );
    }
    cancel_open_appointment_request(&state, &auth, id, None, reason, false).await
}

pub(super) async fn cancel_open_appointment_request(
    state: &AppState,
    auth: &AuthUser,
    id: Uuid,
    own_patient_id: Option<Uuid>,
    reason: Option<String>,
    by_patient: bool,
) -> axum::response::Response {
    let row = match load_appointment_request_row(state, id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => return resp,
    };
    let patient_id = row
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    let requested_by = row
        .try_get::<Uuid, _>("requested_by")
        .unwrap_or_else(|_| Uuid::nil());
    let previous_status = row.try_get::<String, _>("status").unwrap_or_default();
    match own_patient_id {
        // A patient only ever sees the requests it sent itself.
        Some(own) if own != patient_id || requested_by != auth.user_id => {
            return err(StatusCode::NOT_FOUND, "Appointment request not found");
        }
        Some(_) => {}
        None => {
            if let Err(resp) = ensure_patient_change_access(state, auth, patient_id).await
                && auth.role != Role::Ceo
            {
                return resp;
            }
        }
    }
    if !matches!(previous_status.as_str(), "requested" | "approved") {
        return err(
            StatusCode::CONFLICT,
            "Only a requested or approved appointment request can be cancelled",
        );
    }
    // The status guard sits in the UPDATE, so a concurrent review or
    // conversion is never overwritten.
    match sqlx::query(
        r#"UPDATE patient_appointment_requests
           SET status = 'cancelled',
               cancelled_at = now(),
               cancelled_by = $2,
               cancellation_reason = $3,
               cancelled_by_patient = $4
           WHERE id = $1
             AND status IN ('requested', 'approved')"#,
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(reason.as_deref())
    .bind(by_patient)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::CONFLICT,
                "Only a requested or approved appointment request can be cancelled",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "cancel appointment request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to cancel appointment request",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        if by_patient {
            "withdraw_appointment_request"
        } else {
            "cancel_appointment_request"
        },
        Some(auth.user_id),
        "appointment_request",
        Some(id),
        serde_json::json!({
            "patient_id": patient_id,
            "from": previous_status,
            "to": "cancelled",
            "reason": reason,
            "by_patient": by_patient,
        }),
    ));

    // Who has to know: the patient when staff cancelled, the patient's
    // managers when the patient withdrew.
    let notifications = if by_patient {
        // The same people who heard about the new request.
        let recipients =
            super::portal_requests::patient_request_recipients(&state.db, patient_id, None)
                .await
                .unwrap_or_default();
        sqlx::query_as::<_, (Uuid, Uuid)>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
               SELECT recipient_id, 'appointment_request_withdrawn', 'Appointment request withdrawn',
                      $3, 'appointment_request', $1
               FROM unnest($2::uuid[]) AS recipient_id
               RETURNING id, user_id"#,
        )
        .bind(id)
        .bind(&recipients)
        .bind(
            serde_json::json!({
                "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
                "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default(),
                "reason": reason,
            })
            .to_string(),
        )
        .fetch_all(&state.db)
        .await
    } else if requested_by != Uuid::nil() {
        sqlx::query_as::<_, (Uuid, Uuid)>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
               VALUES ($1, 'appointment_request_update', 'Appointment request cancelled', $2,
                       'appointment_request', $3, $4, $5)
               RETURNING id, user_id"#,
        )
        .bind(requested_by)
        .bind(format!(
            "Your appointment request was cancelled.{}",
            reason
                .as_deref()
                .map(|value| format!(" Reason: {value}"))
                .unwrap_or_default()
        ))
        .bind(id)
        .bind(patient_id)
        .bind(serde_json::json!({ "status": "cancelled", "reason": reason }))
        .fetch_all(&state.db)
        .await
    } else {
        Ok(Vec::new())
    };
    match notifications {
        Ok(rows) => {
            for (notification_id, user_id) in rows {
                crate::realtime::publish_notification_event(
                    state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "appointment_request",
                        "entity_id": id,
                    }),
                )
                .await;
            }
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "notify about cancelled appointment request");
        }
    }

    crate::realtime::publish_appointment_request_event(
        state,
        Some(auth.user_id),
        "appointment_request.cancelled",
        id,
        patient_id,
        (requested_by != Uuid::nil()).then_some(requested_by),
        serde_json::json!({
            "status": "cancelled",
            "previous_status": previous_status,
            "by_patient": by_patient,
        }),
    )
    .await;

    match load_appointment_request_row(state, id).await {
        Ok(Some(row)) => {
            let payload = if by_patient {
                build_portal_appointment_request_json(&row)
            } else {
                build_appointment_request_json(&row)
            };
            Json(payload).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => resp,
    }
}

async fn convert_appointment_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<ConvertAppointmentRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::AppointmentsStatus) {
        return resp;
    }

    let request_row = match load_appointment_request_row(&state, id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(resp) => return resp,
    };
    let patient_id = request_row
        .try_get::<Uuid, _>("patient_id")
        .unwrap_or_else(|_| Uuid::nil());
    let requested_by = request_row
        .try_get::<Uuid, _>("requested_by")
        .unwrap_or_else(|_| Uuid::nil());
    let request_status = request_row
        .try_get::<String, _>("status")
        .unwrap_or_default();
    let request_type = request_row
        .try_get::<String, _>("appointment_type")
        .unwrap_or_default();
    let request_care_path_kind = request_row
        .try_get::<String, _>("care_path_kind")
        .unwrap_or_else(|_| "regular".to_string());
    let request_order_id = request_row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();

    if let Err(resp) = ensure_patient_change_access(&state, &auth, patient_id).await
        && auth.role != Role::Ceo
    {
        return resp;
    }
    if request_status != "approved" {
        return err(
            StatusCode::CONFLICT,
            "Only approved appointment requests can be converted",
        );
    }
    // Art. 18 DSGVO: a restricted patient gets no new appointments.
    if let Err(resp) = super::patients::ensure_patient_processing_allows(
        &state,
        patient_id,
        "creating an appointment",
    )
    .await
    {
        return resp;
    }
    let title = body.title.trim().to_string();
    if title.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "title is required");
    }
    if request_type == "medical"
        && body.provider_id.is_none()
        && !body.skip_medical_provider_binding.unwrap_or(false)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medical appointment requests require a provider or explicit provider binding opt-out",
        );
    }
    if let Err(resp) =
        validate_provider_doctor_context(&state, body.provider_id, body.doctor_id, &request_type)
            .await
    {
        return resp;
    }
    if let Err(resp) = ensure_provider_accepts_new_work(&state, body.provider_id).await {
        return resp;
    }
    if let Some(interpreter_id) = body.interpreter_id {
        match load_active_interpreter_role(&state, &auth, interpreter_id).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "interpreter_id must reference an active interpreter or teamlead interpreter",
                );
            }
            Err(resp) => return resp,
        }
    }

    let owner_user_id = resolve_owner_user_id_for_write(&auth, body.owner_user_id);
    if let Some(owner_user_id) = owner_user_id {
        match load_active_appointment_owner_role(&state, owner_user_id).await {
            Ok(Some(owner_role)) => {
                if let Err(resp) =
                    validate_owner_assignment_rules(&auth, owner_user_id, &owner_role)
                {
                    return resp;
                }
            }
            Ok(None) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, APPOINTMENT_OWNER_REFUSED);
            }
            Err(resp) => return resp,
        }
    }

    let date = match chrono::NaiveDate::parse_from_str(&body.date, "%Y-%m-%d") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid date (YYYY-MM-DD)",
            );
        }
    };
    let time_start = match parse_optional_time(body.time_start.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let time_end = match parse_optional_time(body.time_end.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let end_date = match parse_optional_end_date(body.end_date.as_deref(), date) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_appointment_time_range(time_start, time_end, end_date) {
        return appointment_time_range_refusal(message);
    }

    let order_id = body.order_id.or(request_order_id);
    if let Some(order_id) = order_id
        && let Err(resp) =
            ensure_appointment_order_link_allowed(&state, &auth, patient_id, order_id).await
    {
        return resp;
    }

    let category = normalize_optional_text(body.category);
    let location = normalize_optional_text(body.location);
    let notes = normalize_optional_text(body.notes);

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "convert appointment request: begin tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert appointment request",
            );
        }
    };
    let locked_request = match sqlx::query(
        r#"SELECT patient_id, status, converted_appointment_id
           FROM patient_appointment_requests
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment request not found"),
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, "lock appointment request for conversion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert appointment request",
            );
        }
    };
    let locked_patient_id: Uuid = match locked_request.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert appointment request",
            );
        }
    };
    let locked_status: String = locked_request.try_get("status").unwrap_or_default();
    let converted_appointment_id: Option<Uuid> = locked_request
        .try_get("converted_appointment_id")
        .unwrap_or_default();
    if locked_patient_id != patient_id {
        return err(
            StatusCode::CONFLICT,
            "Appointment request changed while it was being converted",
        );
    }
    if locked_status != "approved" || converted_appointment_id.is_some() {
        return err(
            StatusCode::CONFLICT,
            "Appointment request has already been converted or is no longer approved",
        );
    }

    if let Err(resp) = acquire_appointment_schedule_locks(
        &mut tx,
        patient_id,
        body.interpreter_id,
        body.doctor_id.as_slice(),
        date,
        end_date,
    )
    .await
    {
        return resp;
    }
    if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
        &mut tx,
        &auth,
        patient_id,
        body.interpreter_id,
        body.doctor_id.as_slice(),
        date,
        end_date,
        time_start,
        time_end,
        &[],
        false,
    )
    .await
    {
        return resp;
    }

    // Standalone converted visits (`order_id IS NULL`) have no order-level
    // plan-release step, so release them to the portal immediately (matching
    // `create_appointment`). Order-linked visits stay hidden until the order
    // plan is released.
    let inserted = match sqlx::query(
        "INSERT INTO appointments (patient_id, provider_id, doctor_id, owner_user_id, interpreter_id, order_id, appointment_type, care_path_kind, title, date, time_start, time_end, location, category, notes, created_by, interpreter_response, end_date, portal_released_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,CASE WHEN $6::uuid IS NULL THEN now() ELSE NULL END)
         RETURNING id, created_at",
    )
    .bind(patient_id)
    .bind(body.provider_id)
    .bind(body.doctor_id)
    .bind(owner_user_id)
    .bind(body.interpreter_id)
    .bind(order_id)
    .bind(&request_type)
    .bind(&request_care_path_kind)
    .bind(&title)
    .bind(date)
    .bind(time_start)
    .bind(time_end)
    .bind(location.clone())
    .bind(category.clone())
    .bind(notes.clone())
    .bind(auth.user_id)
    .bind(initial_interpreter_response(&auth, body.interpreter_id))
    .bind(end_date)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return resp;
            }
            tracing::error!(error = %e, request_id = %id, "convert appointment request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to convert appointment request",
            );
        }
    };

    let appointment_id = inserted
        .try_get::<Uuid, _>("id")
        .unwrap_or_else(|_| Uuid::nil());

    if let Some(interpreter_id) = body.interpreter_id
        && let Err(e) = booking_links::grant_in_tx(
            &mut tx,
            &[(patient_id, interpreter_id)],
            auth.user_id,
            "convert_appointment_request",
        )
        .await
    {
        tracing::error!(error = %e, request_id = %id, interpreter_id = %interpreter_id, "assign interpreter during request conversion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert appointment request",
        );
    }
    let booking_notifications = match body.interpreter_id {
        Some(interpreter_id) => match insert_interpreter_booking_notifications(
            &mut tx,
            InterpreterBookingNotice::Booked,
            &[BookingNoticeTarget::new(appointment_id, interpreter_id)],
            auth.user_id,
        )
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, request_id = %id, "notify interpreter booked during request conversion");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to convert appointment request",
                );
            }
        },
        None => Vec::new(),
    };

    let request_update = sqlx::query(
        r#"UPDATE patient_appointment_requests
           SET status = 'converted',
               reviewed_by = COALESCE(reviewed_by, $2),
               reviewed_at = COALESCE(reviewed_at, now()),
               converted_appointment_id = $3
           WHERE id = $1
             AND status = 'approved'
             AND converted_appointment_id IS NULL"#,
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(appointment_id)
    .execute(&mut *tx)
    .await;
    match request_update {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return err(
                StatusCode::CONFLICT,
                "Appointment request has already been converted or is no longer approved",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %id, appointment_id = %appointment_id, "mark appointment request converted");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to finalize appointment conversion",
            );
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, request_id = %id, appointment_id = %appointment_id, "commit appointment request conversion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to convert appointment request",
        );
    }
    publish_appointment_notifications(&state, &booking_notifications).await;

    if request_type == "non_medical"
        && let Err(resp) = bootstrap_non_medical_artifacts(
            &state,
            auth.user_id,
            appointment_id,
            patient_id,
            body.provider_id,
            &title,
            date,
            end_date,
            time_start,
            time_end,
            false,
        )
        .await
    {
        tracing::error!(
            request_id = %id,
            appointment_id = %appointment_id,
            status = ?resp.status(),
            "post-conversion concierge workflow bootstrap failed"
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "convert_appointment_request",
        Some(auth.user_id),
        "appointment_request",
        Some(id),
        serde_json::json!({
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "appointment_type": request_type.clone(),
            "provider_id": body.provider_id,
            "doctor_id": body.doctor_id,
            "owner_user_id": owner_user_id,
            "interpreter_id": body.interpreter_id,
            "order_id": order_id,
        }),
    ));

    if requested_by != Uuid::nil()
        && let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params) VALUES ($1, 'appointment_request_update', $2, $3, 'appointment_request', $4, $5) RETURNING id",
        )
        .bind(requested_by)
        .bind("Appointment request scheduled")
        .bind("Your appointment request was converted into a scheduled appointment.")
        .bind(id)
        .bind(serde_json::json!({ "status": "converted" }))
        .fetch_one(&state.db)
        .await
    {
        crate::realtime::publish_notification_event(
            &state,
            requested_by,
            "notification.created",
            Some(notification_id),
            serde_json::json!({
                "entity_type": "appointment_request",
                "entity_id": id,
            }),
        )
        .await;
    }

    crate::realtime::publish_appointment_request_event(
        &state,
        Some(auth.user_id),
        "appointment_request.converted",
        id,
        patient_id,
        (requested_by != Uuid::nil()).then_some(requested_by),
        serde_json::json!({
            "appointment_id": appointment_id,
            "status": "converted",
        }),
    )
    .await;

    crate::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.created",
        appointment_id,
        serde_json::json!({
            "source": "appointment_request",
            "request_id": id,
            "appointment_type": request_type,
            "care_path_kind": request_care_path_kind,
        }),
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "request_id": id,
        "appointment_id": appointment_id,
        "status": "converted",
    }))
    .into_response()
}

fn explicit_patient_view_denials(
    view_rule_scope: &super::patients::PatientViewRuleScope,
) -> (Vec<Uuid>, bool, Vec<Uuid>) {
    let denied_record_ids = view_rule_scope
        .record_rule_ids()
        .filter(|id| view_rule_scope.decision(*id) == Some(false))
        .collect();
    let deny_all_patients = view_rule_scope.all_decision() == Some(false);
    let allowed_record_ids = view_rule_scope.allowed_record_ids().collect();
    (denied_record_ids, deny_all_patients, allowed_record_ids)
}

async fn list_appointments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListAppointmentsQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }

    if let Some(ref appointment_type) = query.appointment_type
        && !is_valid_appointment_type(appointment_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid type");
    }
    if let Some(ref care_path_kind) = query.care_path_kind
        && !is_valid_care_path_kind(care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid care_path_kind");
    }
    if let Some(ref status) = query.status
        && !is_valid_appointment_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let date_from = match parse_query_date(query.date_from, "date_from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let date_to = match parse_query_date(query.date_to, "date_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_query_date_range(date_from, date_to) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let (calendar_window, row_cap) = appointment_list_window(date_from, date_to);
    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let scope = access::AppointmentScope::for_role(auth.role);
    let view_rule_scope = match super::patients::load_patient_view_rule_scope(&state, &auth).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let (denied_record_ids, deny_all_patients, allowed_record_ids) =
        explicit_patient_view_denials(&view_rule_scope);
    let mask_medical_slots = auth.role == Role::Concierge;

    match sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.appointment_type, a.care_path_kind, a.followup_milestone, a.status,
                  a.location, a.interpreter_response, a.checklist_phase, a.patient_id, a.interpreter_id,
                  a.provider_id, a.doctor_id, a.owner_user_id,
                  -- The visit's own mark, else its order's planning
                  -- (access::APPOINTMENT_INTERPRETER_NEEDED_SQL).
                  COALESCE(
                      a.interpreter_needed,
                      EXISTS (
                          SELECT 1 FROM order_planning_preparation interpreter_need
                          WHERE interpreter_need.order_id = a.order_id
                            AND interpreter_need.interpreter_required
                      )
                  ) AS interpreter_needed,
                  a.recurrence_series_id, a.recurrence_frequency, a.recurrence_interval,
                  a.recurrence_count, a.recurrence_until, a.recurrence_end_mode, a.recurrence_index,
                  CASE
                      WHEN a.recurrence_series_id IS NULL THEN 1
                      ELSE (
                          SELECT COUNT(*)
                          FROM appointments series
                          WHERE series.recurrence_series_id = a.recurrence_series_id
                      )
                  END AS recurrence_series_size,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  ($19::boolean AND EXISTS (
                      SELECT 1
                      FROM patient_assignments caller_assignment
                      WHERE caller_assignment.patient_id = a.patient_id
                        AND caller_assignment.user_id = $16
                        AND caller_assignment.revoked_at IS NULL
                  )) AS caller_has_assignment
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   COALESCE(
                       jsonb_agg(
                           jsonb_build_object(
                               'provider_id', adp.provider_id,
                               'provider_name', adp_provider.name,
                               'doctor_id', adp.doctor_id,
                               'doctor_name', adp_doctor.name
                           )
                           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                       ),
                       '[]'::jsonb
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
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           WHERE ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN a.title END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN a.location END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN a.category END,
                       p.first_name, p.last_name, p.patient_id,
                       p.email, p.phone_primary, p.phone_secondary,
                       p.insurance_number, p.insurance_provider,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN pr.name END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN d.name END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN extra_doctors.additional_doctor_names END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN u.name END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN owner.name END
                     )) LIKE de_normalize($1)
                  OR (length(regexp_replace($1, '\D', '', 'g')) >= 3
                      AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary)) LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%')
           )
             AND ($2::text IS NULL OR a.appointment_type = $2)
             AND ($3::text IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.care_path_kind = $3))
             AND ($4::text IS NULL OR a.status = $4)
             AND ($5::uuid IS NULL OR a.patient_id = $5)
             AND ($25::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.order_id = $25))
             AND ($6::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.provider_id = $6))
             AND ($7::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND (
                 a.doctor_id = $7
                 OR EXISTS (
                     SELECT 1
                     FROM appointment_doctor_participants adp_filter
                     WHERE adp_filter.appointment_id = a.id
                       AND adp_filter.doctor_id = $7
                 )
             )))
             AND ($8::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.owner_user_id = $8))
             AND ($9::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.interpreter_id = $9))
             AND ($10::date IS NULL OR COALESCE(a.end_date, a.date) >= $10)
             AND ($11::date IS NULL OR a.date <= $11)
             AND (
                $12::uuid IS NULL
                OR (
                    NOT ($24::boolean AND a.appointment_type = 'medical')
                    AND EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE n.id = $12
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
                        WHERE pta_filter.provider_id = a.provider_id
                    )
                )
             )
             AND NOT (a.patient_id = ANY($21::uuid[]))
             AND (NOT $22::boolean OR a.patient_id = ANY($23::uuid[]))
             AND (
                $13::boolean
                OR ($14::boolean AND a.interpreter_id = $16)
                OR ($15::boolean AND a.owner_user_id = $16)
                OR ($19::boolean AND EXISTS (
                    SELECT 1
                    FROM patient_assignments scoped_assignment
                    WHERE scoped_assignment.patient_id = a.patient_id
                      AND scoped_assignment.user_id = $16
                      AND scoped_assignment.revoked_at IS NULL
                ))
                OR ($20::boolean AND (
                    a.interpreter_id IS NOT NULL
                    OR EXISTS (
                        SELECT 1 FROM interpreter_reports team_report
                        WHERE team_report.appointment_id = a.id
                    )
                    -- A visit that waits for its first interpreter
                    -- (access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL).
                    OR (
                        a.appointment_type = 'medical'
                        AND a.status NOT IN ('cancelled', 'completed')
                        AND COALESCE(
                            a.interpreter_needed,
                            EXISTS (
                                SELECT 1 FROM order_planning_preparation interpreter_need
                                WHERE interpreter_need.order_id = a.order_id
                                  AND interpreter_need.interpreter_required
                            )
                        )
                    )
                ))
             )
           ORDER BY CASE WHEN $17::boolean THEN a.date END ASC,
                    CASE WHEN $17::boolean THEN a.time_start END ASC,
                    a.date DESC,
                    a.time_start
           LIMIT $18"#,
    )
    .bind(search_pattern)
    .bind(query.appointment_type)
    .bind(query.care_path_kind)
    .bind(query.status)
    .bind(query.patient_id)
    .bind(query.provider_id)
    .bind(query.doctor_id)
    .bind(query.owner_user_id)
    .bind(query.interpreter_id)
    .bind(date_from)
    .bind(date_to)
    .bind(query.provider_taxonomy_node_id)
    .bind(scope.all)
    .bind(scope.as_interpreter)
    .bind(scope.as_owner)
    .bind(auth.user_id)
    .bind(calendar_window)
    .bind(row_cap)
    .bind(scope.via_patient_assignment)
    .bind(scope.interpreter_team)
    .bind(&denied_record_ids)
    .bind(deny_all_patients)
    .bind(&allowed_record_ids)
    .bind(mask_medical_slots)
    .bind(query.order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            if calendar_window && rows.len() as i64 >= row_cap {
                tracing::warn!(?date_from, ?date_to, row_cap, "appointment calendar window reached its row cap");
            }
            let mut items = Vec::with_capacity(rows.len());
            for r in rows {
                let appointment_id: Uuid = match r.try_get("id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let patient_id: Uuid = match r.try_get("patient_id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                items.push(build_appointment_list_json(&auth, &r, appointment_id, patient_id));
            }
            Json(items).into_response()
        }
        Err(e) => { tracing::error!(error = %e, "list appointments"); err(StatusCode::INTERNAL_SERVER_ERROR, "Failed") }
    }
}

async fn list_attention_items(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListAppointmentsQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }

    if let Some(ref appointment_type) = query.appointment_type
        && !is_valid_appointment_type(appointment_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid type");
    }
    if let Some(ref care_path_kind) = query.care_path_kind
        && !is_valid_care_path_kind(care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid care_path_kind");
    }
    if let Some(ref status) = query.status
        && !is_valid_appointment_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let date_from = match parse_query_date(query.date_from, "date_from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let date_to = match parse_query_date(query.date_to, "date_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_query_date_range(date_from, date_to) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    // The scheduler asks for attention items over the same window as the
    // calendar and decorates its events with them.
    let (calendar_window, row_cap) = appointment_list_window(date_from, date_to);
    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let today = berlin_today();
    let preparation_window_end = today + chrono::Days::new(2);
    let scope = access::AppointmentScope::for_role(auth.role);
    let view_rule_scope = match super::patients::load_patient_view_rule_scope(&state, &auth).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let (denied_record_ids, deny_all_patients, allowed_record_ids) =
        explicit_patient_view_denials(&view_rule_scope);
    let mask_medical_slots = auth.role == Role::Concierge;

    match sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.appointment_type, a.care_path_kind, a.followup_milestone, a.status,
                  a.location, a.interpreter_response, a.checklist_phase, a.patient_id, a.interpreter_id,
                  a.provider_id, a.doctor_id, a.owner_user_id,
                  -- The visit's own mark, else its order's planning
                  -- (access::APPOINTMENT_INTERPRETER_NEEDED_SQL).
                  COALESCE(
                      a.interpreter_needed,
                      EXISTS (
                          SELECT 1 FROM order_planning_preparation interpreter_need
                          WHERE interpreter_need.order_id = a.order_id
                            AND interpreter_need.interpreter_required
                      )
                  ) AS interpreter_needed,
                  a.recurrence_series_id, a.recurrence_frequency, a.recurrence_interval,
                  a.recurrence_count, a.recurrence_until, a.recurrence_end_mode, a.recurrence_index,
                  CASE
                      WHEN a.recurrence_series_id IS NULL THEN 1
                      ELSE (
                          SELECT COUNT(*)
                          FROM appointments series
                          WHERE series.recurrence_series_id = a.recurrence_series_id
                      )
                  END AS recurrence_series_size,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  COALESCE(owner.is_active, true) AS owner_is_active,
                  COALESCE(checklists.open_count, 0) AS open_checklist_count,
                  COALESCE(tasks.open_count, 0) AS open_task_count,
                  COALESCE(reminders.overdue_count, 0) AS overdue_reminder_count,
                  reminders.next_due_at AS next_reminder_due_at,
                  COALESCE(comms.open_count, 0) AS open_communication_count,
                  comms.next_due_at AS next_communication_due_at,
                  latest_report.approval_status AS latest_report_status,
                  COALESCE(concierge_decisions.pending_count, 0) AS concierge_booking_decision_count,
                  ($21::boolean AND EXISTS (
                      SELECT 1
                      FROM patient_assignments caller_assignment
                      WHERE caller_assignment.patient_id = a.patient_id
                        AND caller_assignment.user_id = $16
                        AND caller_assignment.revoked_at IS NULL
                  )) AS caller_has_assignment
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   COALESCE(
                       jsonb_agg(
                           jsonb_build_object(
                               'provider_id', adp.provider_id,
                               'provider_name', adp_provider.name,
                               'doctor_id', adp.doctor_id,
                               'doctor_name', adp_doctor.name
                           )
                           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                       ),
                       '[]'::jsonb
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
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE NOT c.is_completed) AS open_count
             FROM appointment_checklists c
             WHERE c.appointment_id = a.id
           ) checklists ON true
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE t.status NOT IN ('completed', 'cancelled')) AS open_count
             FROM tasks t
             WHERE t.appointment_id = a.id
               AND t.deleted_at IS NULL
           ) tasks ON true
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE NOT r.is_completed AND r.remind_at <= now()) AS overdue_count,
                    MIN(r.remind_at) FILTER (WHERE NOT r.is_completed) AS next_due_at
             FROM reminders r
             WHERE r.appointment_id = a.id
           ) reminders ON true
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE ac.status NOT IN ('closed', 'cancelled')) AS open_count,
                    MIN(ac.due_at) FILTER (WHERE ac.status NOT IN ('closed', 'cancelled') AND ac.due_at IS NOT NULL) AS next_due_at
             FROM appointment_communications ac
             WHERE ac.appointment_id = a.id
           ) comms ON true
           LEFT JOIN LATERAL (
             SELECT ir.approval_status
             FROM interpreter_reports ir
             WHERE ir.appointment_id = a.id
             ORDER BY ir.created_at DESC
             LIMIT 1
           ) latest_report ON true
           LEFT JOIN LATERAL (
             SELECT COUNT(*) AS pending_count
             FROM concierge_services decision_service
             WHERE decision_service.appointment_id = a.id
               AND decision_service.booking_decision_required_at IS NOT NULL
           ) concierge_decisions ON true
           WHERE (
                    (
                        COALESCE(a.end_date, a.date) < $17
                        AND a.status NOT IN ('completed', 'cancelled')
                    )
                 OR (
                        a.date BETWEEN $17 AND $18
                        AND a.status NOT IN ('completed', 'cancelled')
                        AND COALESCE(checklists.open_count, 0) > 0
                    )
                 OR (
                        a.date BETWEEN $17 AND $18
                        AND a.status NOT IN ('completed', 'cancelled')
                        AND a.interpreter_id IS NOT NULL
                        AND a.interpreter_response IS DISTINCT FROM 'accepted'
                    )
                 OR (
                        a.status <> 'cancelled'
                        AND COALESCE(reminders.overdue_count, 0) > 0
                    )
                 OR (
                        COALESCE(a.end_date, a.date) < $17
                        AND a.status NOT IN ('completed', 'cancelled')
                        AND COALESCE(tasks.open_count, 0) > 0
                    )
                 OR (
                        COALESCE(a.end_date, a.date) < $17
                        AND a.status NOT IN ('completed', 'cancelled')
                        AND COALESCE(checklists.open_count, 0) > 0
                    )
                 OR (
                        COALESCE(a.end_date, a.date) < $17
                        AND a.status <> 'cancelled'
                        AND COALESCE(comms.open_count, 0) > 0
                    )
                 OR (
                        a.interpreter_id IS NOT NULL
                        AND a.status <> 'cancelled'
                        AND (
                               (COALESCE(a.end_date, a.date) < $17 AND latest_report.approval_status IS DISTINCT FROM 'approved')
                            OR (COALESCE(a.end_date, a.date) <= $17 AND latest_report.approval_status = 'pending')
                            OR (a.status = 'completed' AND latest_report.approval_status IS DISTINCT FROM 'approved')
                        )
                    )
                 OR COALESCE(concierge_decisions.pending_count, 0) > 0
                 OR (
                        a.status NOT IN ('completed', 'cancelled')
                        AND owner.is_active = false
                    )
             )
             AND ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN a.title END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN a.location END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN a.category END,
                       p.first_name, p.last_name, p.patient_id,
                       p.email, p.phone_primary, p.phone_secondary,
                       p.insurance_number, p.insurance_provider,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN pr.name END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN d.name END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN extra_doctors.additional_doctor_names END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN u.name END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN owner.name END
                     )) LIKE de_normalize($1)
                  OR (length(regexp_replace($1, '\D', '', 'g')) >= 3
                      AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary)) LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%'))
             AND ($2::text IS NULL OR a.appointment_type = $2)
             AND ($3::text IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.care_path_kind = $3))
             AND ($4::text IS NULL OR a.status = $4)
             AND ($5::uuid IS NULL OR a.patient_id = $5)
             AND ($27::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.order_id = $27))
             AND ($6::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.provider_id = $6))
             AND ($7::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND (
                 a.doctor_id = $7
                 OR EXISTS (
                     SELECT 1
                     FROM appointment_doctor_participants adp_filter
                     WHERE adp_filter.appointment_id = a.id
                       AND adp_filter.doctor_id = $7
                 )
             )))
             AND ($8::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.owner_user_id = $8))
             AND ($9::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.interpreter_id = $9))
             AND ($10::date IS NULL OR COALESCE(a.end_date, a.date) >= $10)
             AND ($11::date IS NULL OR a.date <= $11)
             AND (
                $12::uuid IS NULL
                OR (
                    NOT ($26::boolean AND a.appointment_type = 'medical')
                    AND EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE n.id = $12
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
                        WHERE pta_filter.provider_id = a.provider_id
                    )
                )
             )
             AND NOT (a.patient_id = ANY($23::uuid[]))
             AND (NOT $24::boolean OR a.patient_id = ANY($25::uuid[]))
             AND (
                $13::boolean
                OR ($14::boolean AND a.interpreter_id = $16)
                OR ($15::boolean AND a.owner_user_id = $16)
                OR ($21::boolean AND EXISTS (
                    SELECT 1
                    FROM patient_assignments scoped_assignment
                    WHERE scoped_assignment.patient_id = a.patient_id
                      AND scoped_assignment.user_id = $16
                      AND scoped_assignment.revoked_at IS NULL
                ))
                OR ($22::boolean AND (
                    a.interpreter_id IS NOT NULL
                    OR latest_report.approval_status IS NOT NULL
                    -- A visit that waits for its first interpreter
                    -- (access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL).
                    OR (
                        a.appointment_type = 'medical'
                        AND a.status NOT IN ('cancelled', 'completed')
                        AND COALESCE(
                            a.interpreter_needed,
                            EXISTS (
                                SELECT 1 FROM order_planning_preparation interpreter_need
                                WHERE interpreter_need.order_id = a.order_id
                                  AND interpreter_need.interpreter_required
                            )
                        )
                    )
                ))
             )
           ORDER BY CASE WHEN $19::boolean THEN a.date END ASC,
                    CASE WHEN $19::boolean THEN a.time_start END ASC,
                    a.date DESC,
                    a.time_start
           LIMIT $20"#,
    )
    .bind(search_pattern)
    .bind(query.appointment_type)
    .bind(query.care_path_kind)
    .bind(query.status)
    .bind(query.patient_id)
    .bind(query.provider_id)
    .bind(query.doctor_id)
    .bind(query.owner_user_id)
    .bind(query.interpreter_id)
    .bind(date_from)
    .bind(date_to)
    .bind(query.provider_taxonomy_node_id)
    .bind(scope.all)
    .bind(scope.as_interpreter)
    .bind(scope.as_owner)
    .bind(auth.user_id)
    .bind(today)
    .bind(preparation_window_end)
    .bind(calendar_window)
    .bind(row_cap)
    .bind(scope.via_patient_assignment)
    .bind(scope.interpreter_team)
    .bind(&denied_record_ids)
    .bind(deny_all_patients)
    .bind(&allowed_record_ids)
    .bind(mask_medical_slots)
    .bind(query.order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::new();
            for row in rows {
                let appointment_type: String = row
                    .try_get("appointment_type")
                    .unwrap_or_else(|_| "medical".to_string());
                // Blocked medical slots must never expose clinical workflow
                // reasons, interpreter booking status, or reminder/task counts
                // to non-clinical roles (e.g. Concierge).
                if is_blocked_slot(&auth, &appointment_type) {
                    continue;
                }
                let appointment_id: Uuid = match row.try_get("id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let patient_id: Uuid = match row.try_get("patient_id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let interpreter_id: Option<Uuid> = match row.try_get("interpreter_id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let appointment_date: chrono::NaiveDate = match row.try_get("date") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                // A visit over several days is past once its last day is.
                let appointment_last_date = appointment_last_day(
                    appointment_date,
                    row.try_get::<Option<chrono::NaiveDate>, _>("end_date")
                        .unwrap_or_default(),
                );
                let status: String = row.try_get("status").unwrap_or_default();
                let terminal = matches!(status.as_str(), "completed" | "cancelled");
                let interpreter_response: Option<String> =
                    row.try_get("interpreter_response").unwrap_or_default();
                let open_checklist_count: i64 =
                    row.try_get("open_checklist_count").unwrap_or_default();
                let open_task_count: i64 = row.try_get("open_task_count").unwrap_or_default();
                let overdue_reminder_count: i64 =
                    row.try_get("overdue_reminder_count").unwrap_or_default();
                let open_communication_count: i64 =
                    row.try_get("open_communication_count").unwrap_or_default();
                let latest_report_status: Option<String> =
                    row.try_get("latest_report_status").unwrap_or_default();
                let next_reminder_due_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("next_reminder_due_at").unwrap_or_default();
                let next_communication_due_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("next_communication_due_at").unwrap_or_default();

                let mut reasons = Vec::new();
                let mut reason_details = Vec::new();
                let mut push_reason = |
                    key: &str,
                    fallback: String,
                    values: serde_json::Value,
                | {
                    reasons.push(fallback.clone());
                    reason_details.push(serde_json::json!({
                        "key": key,
                        "fallback": fallback,
                        "values": values,
                    }));
                };
                if appointment_last_date < today && !matches!(status.as_str(), "completed" | "cancelled")
                {
                    push_reason(
                        "appointments_attention_reason_past_visit_still_not_closed",
                        "Past visit is still not closed".to_string(),
                        serde_json::json!({}),
                    );
                }
                if appointment_date >= today
                    && appointment_date <= preparation_window_end
                    && !terminal
                    && open_checklist_count > 0
                {
                    push_reason(
                        "appointments_attention_reason_preparation_checklist_open_count",
                        format!("{open_checklist_count} preparation or follow-up checklist item(s) remain open"),
                        serde_json::json!({ "count": open_checklist_count }),
                    );
                }
                if appointment_date >= today
                    && appointment_date <= preparation_window_end
                    && !terminal
                    && interpreter_id.is_some()
                    && interpreter_response.as_deref() != Some("accepted")
                {
                    // A declined booking waits for nobody's confirmation: it
                    // needs another interpreter (QA 2026-11-10, D-17).
                    if interpreter_response.as_deref() == Some("declined") {
                        push_reason(
                            "appointments_attention_reason_interpreter_declined",
                            "The interpreter declined the booking; another interpreter is needed"
                                .to_string(),
                            serde_json::json!({}),
                        );
                    } else {
                        push_reason(
                            "appointments_attention_reason_interpreter_confirmation_pending",
                            "Interpreter confirmation is still pending".to_string(),
                            serde_json::json!({}),
                        );
                    }
                }
                if status != "cancelled" && overdue_reminder_count > 0 {
                    push_reason(
                        "appointments_attention_reason_overdue_reminders_count",
                        format!("{overdue_reminder_count} reminder(s) are overdue"),
                        serde_json::json!({ "count": overdue_reminder_count }),
                    );
                }
                if appointment_last_date < today && !terminal && open_task_count > 0 {
                    push_reason(
                        "appointments_attention_reason_open_tasks_count",
                        format!("{open_task_count} operational task(s) remain open"),
                        serde_json::json!({ "count": open_task_count }),
                    );
                }
                if appointment_last_date < today && !terminal && open_checklist_count > 0 {
                    push_reason(
                        "appointments_attention_reason_visit_processing_checklist_open_count",
                        format!("{open_checklist_count} visit-processing checklist item(s) remain open"),
                        serde_json::json!({ "count": open_checklist_count }),
                    );
                }
                if appointment_last_date < today
                    && status != "cancelled"
                    && open_communication_count > 0
                {
                    push_reason(
                        "appointments_attention_reason_open_communication_threads_count",
                        format!("{open_communication_count} external communication thread(s) remain open"),
                        serde_json::json!({ "count": open_communication_count }),
                    );
                }
                // A declined booking expects no report from that interpreter.
                if interpreter_id.is_some()
                    && interpreter_response.as_deref() != Some("declined")
                    && status != "cancelled"
                    && ((appointment_last_date < today
                        && latest_report_status.as_deref() != Some("approved"))
                        || (appointment_last_date <= today
                            && latest_report_status.as_deref() == Some("pending"))
                        || (status == "completed"
                            && latest_report_status.as_deref() != Some("approved")))
                {
                    push_reason(
                        "appointments_attention_reason_interpreter_report_pending",
                        "Interpreter report or approval is still pending".to_string(),
                        serde_json::json!({}),
                    );
                }
                let concierge_booking_decision_count: i64 = row
                    .try_get("concierge_booking_decision_count")
                    .unwrap_or_default();
                if concierge_booking_decision_count > 0 {
                    push_reason(
                        "appointments_attention_reason_concierge_booking_decision_count",
                        format!(
                            "{concierge_booking_decision_count} concierge booking(s) need a decision after the appointment was cancelled or changed"
                        ),
                        serde_json::json!({ "count": concierge_booking_decision_count }),
                    );
                }
                // The owner's account was deactivated: the open visit needs a
                // new owner (nothing is reassigned automatically).
                if !terminal && !row.try_get::<bool, _>("owner_is_active").unwrap_or(true) {
                    push_reason(
                        "appointments_attention_reason_owner_deactivated",
                        "The owner's account is deactivated; assign a new owner".to_string(),
                        serde_json::json!({}),
                    );
                }
                if reasons.is_empty() {
                    continue;
                }

                let next_due_at = match (next_reminder_due_at, next_communication_due_at) {
                    (Some(left), Some(right)) => Some(std::cmp::min(left, right).to_rfc3339()),
                    (Some(value), None) | (None, Some(value)) => Some(value.to_rfc3339()),
                    (None, None) => None,
                };

                let mut item = build_appointment_list_json(&auth, &row, appointment_id, patient_id);
                if let Some(object) = item.as_object_mut() {
                    object.insert("attention_score".to_string(), serde_json::json!(reasons.len()));
                    object.insert("reasons".to_string(), serde_json::json!(reasons));
                    object.insert("reason_details".to_string(), serde_json::json!(reason_details));
                    object.insert("next_due_at".to_string(), serde_json::json!(next_due_at));
                }
                items.push(item);
            }
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list appointment attention items");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list appointment attention items",
            )
        }
    }
}

async fn list_interpreters(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> impl IntoResponse {
    // The CEO Assistant reads everything (read-only), including the people
    // the appointment filters name (QA E-41, 2026-10-11).
    auth.require_capability(Capability::AppointmentsView)?;

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT u.id, u.name, u.role, ({}) AS assignable
               FROM users u
               WHERE u.is_active = true
                 AND (
                     u.role IN ('interpreter', 'teamlead_interpreter')
                     OR ($1::boolean AND u.id = $2)
                 )
               ORDER BY u.name"#,
        crate::services::assignment_eligibility::INTERPRETER_ASSIGNABLE_SQL
    )))
    .bind(auth.role == Role::Ceo)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(InterpreterOptionResponse {
                    id: row.try_get("id").unwrap_or_else(|_| Uuid::nil()),
                    name: row.try_get("name").unwrap_or_default(),
                    role: row.try_get("role").unwrap_or_default(),
                    assignable: row.try_get("assignable").unwrap_or(true),
                });
            }
            Ok(Json(items))
        }
        Err(e) => {
            tracing::error!(error = %e, "list interpreters");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreters",
            ))
        }
    }
}

async fn list_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> impl IntoResponse {
    // The CEO Assistant reads everything (read-only), including the people
    // the appointment filters name (QA E-41, 2026-10-11).
    auth.require_capability(Capability::AppointmentsView)?;

    match sqlx::query(
        r#"SELECT id, name, role
           FROM users
           WHERE is_active = true
             AND role IN (
                'ceo',
                'patient_manager',
                'teamlead_interpreter',
                'interpreter',
                'concierge',
                'billing',
                'it_admin'
             )
           ORDER BY role, name"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(StaffOptionResponse {
                    id: row.try_get("id").unwrap_or_else(|_| Uuid::nil()),
                    name: row.try_get("name").unwrap_or_default(),
                    role: row.try_get("role").unwrap_or_default(),
                });
            }
            Ok(Json(items))
        }
        Err(e) => {
            tracing::error!(error = %e, "list staff");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load staff",
            ))
        }
    }
}

async fn get_conflicts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AppointmentConflictsQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
        return e;
    }

    if auth.role == Role::TeamleadInterpreter {
        match patient_denied_by_explicit_rule(&state, &auth, query.patient_id, false).await {
            Ok(true) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Ok(false) => {}
            Err(resp) => return resp,
        }
        let has_patient_scope = match ensure_patient_access(&state, &auth, query.patient_id).await {
            Ok(()) => true,
            Err(_) => {
                let team_sql = format!(
                    r#"SELECT EXISTS(
                           SELECT 1 FROM appointments a
                           WHERE a.patient_id = $1
                             AND (
                                 a.interpreter_id IS NOT NULL
                                 OR a.owner_user_id = $2
                                 OR EXISTS (SELECT 1 FROM interpreter_reports r WHERE r.appointment_id = a.id)
                                 OR {awaits}
                             )
                       )"#,
                    awaits = crate::access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL
                );
                sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe::<&str>(&team_sql))
                    .bind(query.patient_id)
                    .bind(auth.user_id)
                    .fetch_one(&state.db)
                    .await
                    .unwrap_or(false)
            }
        };
        if !has_patient_scope {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
    } else if let Err(resp) = ensure_patient_access(&state, &auth, query.patient_id).await
        && !matches!(auth.role, Role::Ceo)
    {
        return resp;
    }

    let date = match chrono::NaiveDate::parse_from_str(&query.date, "%Y-%m-%d") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid date (YYYY-MM-DD)",
            );
        }
    };

    let time_start = match parse_optional_time(query.time_start.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let time_end = match parse_optional_time(query.time_end.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let end_date = match parse_optional_end_date(query.end_date.as_deref(), date) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_appointment_time_range(time_start, time_end, end_date) {
        return appointment_time_range_refusal(message);
    }

    let mut conflict_doctor_ids = Vec::new();
    if let Some(doctor_id) = query.doctor_id {
        conflict_doctor_ids.push(doctor_id);
    }
    if let Some(raw_ids) = query.doctor_ids.as_deref() {
        for part in raw_ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Ok(parsed) = Uuid::parse_str(part) else {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid doctor_ids");
            };
            if !conflict_doctor_ids.contains(&parsed) {
                conflict_doctor_ids.push(parsed);
            }
        }
    }

    match build_conflicts_payload(
        &state,
        &auth,
        query.patient_id,
        query.interpreter_id,
        &conflict_doctor_ids,
        date,
        end_date,
        time_start,
        time_end,
        query.appointment_id,
    )
    .await
    {
        Ok(payload) => Json::<serde_json::Value>(payload).into_response(),
        Err(resp) => resp,
    }
}

/// Shows the order's plan to the patient: every not cancelled appointment of
/// the order that the portal does not show yet becomes visible there, in one
/// transaction with one audit row per appointment, and each patient of the
/// released appointments gets one notification about the plan (owner
/// decision 2026-11-02, Excel "Nur freigegebene Termine sehen"). Planning
/// the order is the CEO's and the patient manager's work, so the same
/// people release it. Idempotent: a second call releases nothing.
async fn release_order_appointments_to_portal(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsStatus) {
        return e;
    }
    if !auth.can(Capability::AppointmentsEdit) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let order_patient_id =
        match sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_id, "release plan: load order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
    // A lead's order has no patient and so no appointments to show yet.
    let Some(order_patient_id) = order_patient_id else {
        return Json(serde_json::json!({ "released": 0, "appointment_ids": [] })).into_response();
    };
    if let Err(resp) = ensure_patient_change_access(&state, &auth, order_patient_id).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "release plan: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    // The release moves `updated_at` (trigger): the last real change of each
    // visit goes into the audit row, so the plan's "changed since the PDF"
    // check does not take the release for an edit (QA T2-08).
    let released = match sqlx::query(
        r#"WITH before AS (
                SELECT id, updated_at
                FROM appointments
                WHERE order_id = $1
                  AND portal_released_at IS NULL
                  AND status <> 'cancelled'
                FOR UPDATE
           )
           UPDATE appointments a
           SET portal_released_at = now(),
               portal_released_by = $2
           FROM before
           WHERE a.id = before.id
           RETURNING a.id, a.patient_id, a.appointment_type, a.status, a.date, a.time_start,
                     before.updated_at AS previous_updated_at"#,
    )
    .bind(order_id)
    .bind(auth.user_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "release plan: update appointments");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    struct ReleasedAppointment {
        id: Uuid,
        patient_id: Uuid,
        appointment_type: String,
        status: String,
        date: chrono::NaiveDate,
        time_start: Option<chrono::NaiveTime>,
        previous_updated_at: Option<chrono::DateTime<chrono::Utc>>,
    }
    let mut released: Vec<ReleasedAppointment> = released
        .iter()
        .filter_map(|row| {
            Some(ReleasedAppointment {
                id: row.try_get("id").ok()?,
                patient_id: row.try_get("patient_id").ok()?,
                appointment_type: row.try_get("appointment_type").unwrap_or_default(),
                status: row.try_get("status").unwrap_or_default(),
                date: row.try_get("date").ok()?,
                time_start: row.try_get("time_start").unwrap_or_default(),
                previous_updated_at: row.try_get("previous_updated_at").unwrap_or_default(),
            })
        })
        .collect();
    released.sort_by_key(|item| (item.date, item.time_start, item.id));

    for item in &released {
        if let Err(e) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "release_appointment_to_portal",
                Some(auth.user_id),
                "appointment",
                Some(item.id),
                serde_json::json!({
                    "order_id": order_id,
                    "patient_id": item.patient_id,
                    "previous_updated_at": item.previous_updated_at,
                }),
            ),
        )
        .await
        {
            tracing::error!(error = %e, appointment_id = %item.id, "release plan: audit");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    // One notification per patient login about the plan, linked to the
    // patient's earliest released visit; an internal visit never reaches the
    // portal, so it alone notifies nobody.
    let mut notifications = Vec::new();
    let mut notified_patients = HashSet::new();
    for item in released
        .iter()
        .filter(|item| item.appointment_type != "internal")
    {
        if !notified_patients.insert(item.patient_id) {
            continue;
        }
        let appointment_count = released
            .iter()
            .filter(|other| {
                other.patient_id == item.patient_id && other.appointment_type != "internal"
            })
            .count();
        let inserted = sqlx::query(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
               SELECT DISTINCT u.id, 'appointment_plan_released'::text,
                      'Your appointment plan is available'::text,
                      'Your appointments are now shown in the patient portal.'::text,
                      'appointment'::text, $2::uuid, $1::uuid, $3::jsonb
               FROM users u
               JOIN patient_assignments pa ON pa.user_id = u.id
               WHERE pa.patient_id = $1
                 AND pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role = 'patient'
               RETURNING id, user_id"#,
        )
        .bind(item.patient_id)
        .bind(item.id)
        .bind(serde_json::json!({ "appointment_count": appointment_count }))
        .fetch_all(&mut *tx)
        .await;
        match inserted {
            Ok(rows) => notifications.extend(rows.iter().filter_map(|row| {
                Some(PendingAppointmentNotification {
                    id: row.try_get("id").ok()?,
                    user_id: row.try_get("user_id").ok()?,
                    appointment_id: Some(item.id),
                })
            })),
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_id, patient_id = %item.patient_id, "release plan: notify patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, order_id = %order_id, "release plan: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_appointment_notifications(&state, &notifications).await;
    for item in &released {
        crate::realtime::publish_appointment_event(
            &state,
            Some(auth.user_id),
            "appointment.portal_released",
            item.id,
            serde_json::json!({ "order_id": order_id }),
        )
        .await;
    }

    // A confirmed visit held back its preparation documents until the
    // patient could see it; they go out now.
    for item in released
        .iter()
        .filter(|item| item.status == "confirmed" && item.appointment_type == "medical")
    {
        if let Err(response) =
            crate::routes::documents::auto_send_provider_preparation_documents_for_confirmed_appointment(
                &state,
                auth.user_id,
                item.id,
            )
            .await
        {
            tracing::error!(
                appointment_id = %item.id,
                status = ?response.status(),
                "auto-send preparation documents after plan release failed"
            );
        }
    }

    Json(serde_json::json!({
        "released": released.len(),
        "appointment_ids": released.iter().map(|item| item.id).collect::<Vec<_>>(),
    }))
    .into_response()
}

async fn create_appointment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateAppointment>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsEdit) {
        return e;
    }
    match ensure_patient_change_access(&state, &auth, body.patient_id).await {
        Ok(()) => {}
        Err(resp) => return resp,
    }
    // Art. 18 DSGVO: a restricted patient gets no new appointments.
    if let Err(resp) = super::patients::ensure_patient_processing_allows(
        &state,
        body.patient_id,
        "creating an appointment",
    )
    .await
    {
        return resp;
    }
    if let Some(interpreter_id) = body.interpreter_id {
        match load_active_interpreter_role(&state, &auth, interpreter_id).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "interpreter_id must reference an active interpreter or teamlead interpreter",
                );
            }
            Err(resp) => return resp,
        }
    }
    let effective_owner_user_id = resolve_owner_user_id_for_write(&auth, body.owner_user_id);
    let effective_owner_role = if let Some(owner_user_id) = effective_owner_user_id {
        match load_active_appointment_owner_role(&state, owner_user_id).await {
            Ok(Some(owner_role)) => {
                if let Err(resp) =
                    validate_owner_assignment_rules(&auth, owner_user_id, &owner_role)
                {
                    return resp;
                }
                Some(owner_role)
            }
            Ok(None) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, APPOINTMENT_OWNER_REFUSED);
            }
            Err(resp) => return resp,
        }
    } else {
        None
    };

    if !is_valid_appointment_type(&body.appointment_type) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid type");
    }
    if body.appointment_type == "medical"
        && body.provider_id.is_none()
        && !body.skip_medical_provider_binding.unwrap_or(false)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medical appointments require a provider or explicit provider binding opt-out",
        );
    }
    let care_path_kind = normalize_care_path_kind_input(body.care_path_kind.clone());
    if let Err(message) =
        validate_care_path_kind_for_appointment_type(&body.appointment_type, &care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    if auth.role == Role::Concierge
        && !matches!(body.appointment_type.as_str(), "non_medical" | "internal")
    {
        return coded_err(
            StatusCode::FORBIDDEN,
            CONCIERGE_APPOINTMENT_TYPE_FORBIDDEN_CODE,
            "Concierge can only create non-medical or internal appointments",
        );
    }
    let normalized_title = body.title.trim().to_string();
    if normalized_title.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "title is required");
    }

    // Provider/doctor validation runs after authorization and type/care-path checks
    // so a 403 (role) or a type/care-path 422 is surfaced before provider-type details.
    if let Err(resp) = validate_provider_doctor_context(
        &state,
        body.provider_id,
        body.doctor_id,
        &body.appointment_type,
    )
    .await
    {
        return resp;
    }
    if let Err(resp) = ensure_provider_accepts_new_work(&state, body.provider_id).await {
        return resp;
    }
    let additional_doctors = match normalize_additional_doctors(
        &body.appointment_type,
        body.doctor_id,
        body.additional_doctors.as_deref(),
    ) {
        Ok(value) => value.unwrap_or_default(),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(resp) =
        validate_additional_doctors(&state, &additional_doctors, &HashSet::new()).await
    {
        return resp;
    }

    let date = match chrono::NaiveDate::parse_from_str(&body.date, "%Y-%m-%d") {
        Ok(d) => d,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid date (YYYY-MM-DD)",
            );
        }
    };

    let time_start = match parse_optional_time(body.time_start.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let time_end = match parse_optional_time(body.time_end.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let end_date = match parse_optional_end_date(body.end_date.as_deref(), date) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_appointment_time_range(time_start, time_end, end_date) {
        return appointment_time_range_refusal(message);
    }
    let all_day = body.all_day;
    if let Err(resp) = ensure_all_day_without_times(all_day, time_start, time_end) {
        return resp;
    }

    let recurrence = match parse_appointment_recurrence(&body, date) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if end_date.is_some() && recurrence.is_some() {
        return multi_day_recurrence_refused();
    }
    if all_day && recurrence.is_some() {
        return all_day_recurrence_refused();
    }
    let appointment_dates = match build_recurrence_dates(date, recurrence.as_ref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let CreateAppointment {
        patient_id,
        followup_milestone,
        provider_id,
        doctor_id,
        additional_doctors: _,
        owner_user_id: _,
        interpreter_id,
        interpreter_needed,
        order_id,
        appointment_type,
        skip_medical_provider_binding: _,
        care_path_kind: _,
        title: _,
        date: _,
        end_date: _,
        time_start: _,
        time_end: _,
        all_day: _,
        location,
        category,
        notes,
        recurrence_frequency: _,
        recurrence_interval: _,
        recurrence_count: _,
        recurrence_until: _,
        skip_concierge_bootstrap,
    } = body;
    let title = normalized_title;
    let interpreter_needed = if interpreter_id.is_some() {
        Some(true)
    } else {
        interpreter_needed
    };
    if let Some(order_id) = order_id
        && let Err(resp) =
            ensure_appointment_order_link_allowed(&state, &auth, patient_id, order_id).await
    {
        return resp;
    }
    let owner_user_id = effective_owner_user_id;
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "create appointment: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let root_appointment_id = Uuid::new_v4();
    let recurrence_series_id = recurrence.as_ref().map(|_| root_appointment_id);
    let materialized_recurrence_count = recurrence.as_ref().map(|_| appointment_dates.len() as i32);
    let materialized_recurrence_until = recurrence
        .as_ref()
        .and_then(|_| appointment_dates.last().copied());
    let mut created_at = String::new();
    let mut created_appointments = Vec::with_capacity(appointment_dates.len());

    let all_doctor_ids = collect_appointment_doctor_ids(doctor_id, &additional_doctors);
    for (index, occurrence_date) in appointment_dates.iter().copied().enumerate() {
        if let Err(resp) = acquire_appointment_schedule_locks(
            &mut tx,
            patient_id,
            interpreter_id,
            &all_doctor_ids,
            occurrence_date,
            end_date,
        )
        .await
        {
            return resp;
        }
        if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
            &mut tx,
            &auth,
            patient_id,
            interpreter_id,
            &all_doctor_ids,
            occurrence_date,
            end_date,
            time_start,
            time_end,
            &[],
            all_day,
        )
        .await
        {
            return resp;
        }

        let appointment_id = if index == 0 {
            root_appointment_id
        } else {
            Uuid::new_v4()
        };

        let insert_result = sqlx::query(
            // An appointment of an order is part of the plan the patient sees
            // only once it is released (owner decision 2026-11-02); one
            // without an order, or an internal one, is released at once.
            "INSERT INTO appointments (id, patient_id, provider_id, doctor_id, owner_user_id, interpreter_id, order_id, appointment_type, care_path_kind, title, date, time_start, time_end, location, category, notes, recurrence_series_id, recurrence_frequency, recurrence_interval, recurrence_count, recurrence_until, recurrence_end_mode, recurrence_index, created_by, interpreter_response, portal_released_at, end_date, all_day)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,
                     CASE WHEN $7::uuid IS NULL OR $8 = 'internal' THEN now() END, $26, $27)
             RETURNING created_at",
        )
        .bind(appointment_id)
        .bind(patient_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(owner_user_id)
        .bind(interpreter_id)
        .bind(order_id)
        .bind(&appointment_type)
        .bind(&care_path_kind)
        .bind(&title)
        .bind(occurrence_date)
        .bind(time_start)
        .bind(time_end)
        .bind(location.as_deref())
        .bind(category.as_deref())
        .bind(notes.as_deref())
        .bind(recurrence_series_id)
        .bind(recurrence.as_ref().map(|value| value.frequency.as_str()))
        .bind(recurrence.as_ref().map(|value| value.interval))
        .bind(materialized_recurrence_count)
        .bind(materialized_recurrence_until)
        .bind(recurrence.as_ref().map(|value| value.end_mode.as_str()))
        .bind(index as i32)
        .bind(auth.user_id)
        .bind(initial_interpreter_response(&auth, interpreter_id))
        // A visit over several days never recurs, so there is one row.
        .bind(end_date)
        .bind(all_day)
        .fetch_one(&mut *tx)
        .await;

        let row = match insert_result {
            Ok(value) => value,
            Err(e) => {
                if let Some(resp) = appointment_write_error_response(&e) {
                    return resp;
                }
                tracing::error!(error = %e, appointment_id = %appointment_id, "create appointment: insert");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };

        if index == 0 {
            created_at = row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|value| value.to_rfc3339())
                .unwrap_or_default();
        }

        if !additional_doctors.is_empty()
            && let Err(resp) = replace_appointment_additional_doctors_in_tx(
                &mut tx,
                appointment_id,
                &additional_doctors,
                auth.user_id,
            )
            .await
        {
            return resp;
        }

        created_appointments.push((appointment_id, occurrence_date));
    }

    if let Some(milestone) = followup_milestone
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if !is_valid_followup_milestone(milestone) {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid followup_milestone",
            );
        }
        if let Err(e) = sqlx::query("UPDATE appointments SET followup_milestone = $2 WHERE recurrence_series_id = $1 OR id = $1")
            .bind(root_appointment_id)
            .bind(milestone)
            .execute(&mut *tx)
            .await
        {
            tracing::error!(error = %e, "create appointment: followup milestone");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }

    // The visit's own mark; without it the order's planning decides.
    if let Some(interpreter_needed) = interpreter_needed
        && let Err(e) = sqlx::query(
            "UPDATE appointments SET interpreter_needed = $2 WHERE recurrence_series_id = $1 OR id = $1",
        )
        .bind(root_appointment_id)
        .bind(interpreter_needed)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, "create appointment: interpreter needed mark");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Some(interpreter_id) = interpreter_id
        && let Err(e) = booking_links::grant_in_tx(
            &mut tx,
            &[(patient_id, interpreter_id)],
            auth.user_id,
            "create_appointment",
        )
        .await
    {
        tracing::error!(error = %e, "create appointment: link booked interpreter to patient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    // One notification per booked interpreter, also for a whole series.
    let booking_notifications = match interpreter_id {
        Some(interpreter_id) => {
            let targets = created_appointments
                .iter()
                .map(|(appointment_id, _)| {
                    BookingNoticeTarget::new(*appointment_id, interpreter_id)
                })
                .collect();
            match insert_interpreter_booking_notifications(
                &mut tx,
                InterpreterBookingNotice::Booked,
                &one_notice_per_interpreter(targets),
                auth.user_id,
            )
            .await
            {
                Ok(value) => value,
                Err(e) => {
                    tracing::error!(error = %e, "create appointment: notify booked interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        None => Vec::new(),
    };
    // The patient learns about a visit the portal shows at once (one without
    // an order); the visits of an order are announced when its plan is
    // released. One notification also for a whole series.
    let patient_changes: Vec<PatientAppointmentChange> = created_appointments
        .iter()
        .map(|(appointment_id, _)| PatientAppointmentChange::new(*appointment_id))
        .collect();
    let patient_notifications = match insert_patient_appointment_notifications(
        &mut tx,
        PatientAppointmentNotice::Added,
        &patient_changes,
        auth.user_id,
        true,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "create appointment: notify patient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "create appointment: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    publish_appointment_notifications(&state, &booking_notifications).await;
    publish_appointment_notifications(&state, &patient_notifications).await;

    for (appointment_id, occurrence_date) in &created_appointments {
        if appointment_type == "non_medical"
            && !skip_concierge_bootstrap
            && let Err(resp) = bootstrap_non_medical_artifacts(
                &state,
                auth.user_id,
                *appointment_id,
                patient_id,
                provider_id,
                &title,
                *occurrence_date,
                end_date,
                time_start,
                time_end,
                false,
            )
            .await
        {
            tracing::error!(
                appointment_id = %appointment_id,
                status = ?resp.status(),
                "post-create concierge workflow bootstrap failed"
            );
        }
        sync_interpreter_assignment_task(
            &state,
            *appointment_id,
            patient_id,
            order_id,
            &title,
            *occurrence_date,
            interpreter_needed.unwrap_or(false),
            interpreter_id,
            auth.user_id,
        )
        .await;
    }

    let mut conflict_payloads = Vec::with_capacity(created_appointments.len());
    for (appointment_id, occurrence_date) in &created_appointments {
        let conflicts = match build_conflicts_payload(
            &state,
            &auth,
            patient_id,
            interpreter_id,
            &all_doctor_ids,
            *occurrence_date,
            end_date,
            time_start,
            time_end,
            Some(*appointment_id),
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => {
                tracing::error!(
                    appointment_id = %appointment_id,
                    status = ?resp.status(),
                    "post-create conflict projection failed"
                );
                serde_json::json!({
                    "patient_conflict_count": 0,
                    "interpreter_conflict_count": 0,
                    "doctor_conflict_count": 0,
                    "has_conflicts": false,
                    "patient_conflicts": [],
                    "interpreter_conflicts": [],
                    "doctor_conflicts": [],
                })
            }
        };
        conflict_payloads.push(conflicts);
    }
    let conflicts = merge_conflicts_payload(&conflict_payloads);

    state.audit_sender.try_send(audit::domain_event(
        "create_appointment",
        Some(auth.user_id),
        "appointment",
        Some(root_appointment_id),
        serde_json::json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "additional_doctors": additional_doctors,
            "owner_user_id": owner_user_id,
            "interpreter_id": interpreter_id,
            "interpreter_needed": interpreter_needed,
            "care_path_kind": care_path_kind,
            "end_date": end_date,
            "series_created_count": created_appointments.len(),
            "recurrence_frequency": recurrence.as_ref().map(|value| value.frequency.as_str()),
            "recurrence_interval": recurrence.as_ref().map(|value| value.interval),
            "recurrence_count": materialized_recurrence_count,
            "recurrence_until": materialized_recurrence_until.map(|date| date.to_string()),
        }),
    ));
    tracing::info!(by = %auth.user_id, apt = %root_appointment_id, series_created_count = created_appointments.len(), "Appointment created");
    crate::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.created",
        root_appointment_id,
        serde_json::json!({ "series_created_count": created_appointments.len() }),
    )
    .await;
    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": root_appointment_id,
            "created_at": created_at,
            "owner_user_id": owner_user_id,
            "owner_role": effective_owner_role,
            "conflicts": conflicts,
            "series_created_count": created_appointments.len(),
        })),
    )
        .into_response()
}

fn is_valid_appointment_type(value: &str) -> bool {
    matches!(value, "medical" | "non_medical" | "internal")
}

fn is_valid_care_path_kind(value: &str) -> bool {
    matches!(value, "regular" | "preventive" | "control" | "followup")
}

fn normalize_care_path_kind_input(value: Option<String>) -> String {
    value
        .map(|raw| raw.trim().to_lowercase().replace('-', "_"))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "regular".to_string())
}

fn validate_care_path_kind_for_appointment_type(
    appointment_type: &str,
    care_path_kind: &str,
) -> Result<(), &'static str> {
    if !is_valid_care_path_kind(care_path_kind) {
        return Err("care_path_kind must be regular, preventive, control or followup");
    }
    if appointment_type != "medical" && care_path_kind != "regular" {
        return Err("Only medical appointments can use preventive, control or followup care paths");
    }
    Ok(())
}

fn is_valid_appointment_status(value: &str) -> bool {
    matches!(
        value,
        "planned" | "confirmed" | "in_progress" | "completed" | "cancelled"
    )
}

fn is_allowed_appointment_status_transition(current: &str, target: &str) -> bool {
    if current == target {
        return true;
    }
    if matches!(current, "completed" | "cancelled") {
        return false;
    }
    if target == "cancelled" {
        return true;
    }

    let rank = |status: &str| match status {
        "planned" => Some(0),
        "confirmed" => Some(1),
        "in_progress" => Some(2),
        "completed" => Some(3),
        _ => None,
    };
    matches!((rank(current), rank(target)), (Some(current), Some(target)) if target >= current)
}

const APPOINTMENT_COMPLETION_BEFORE_DATE_CODE: &str = "appointment_completion_before_date";
const APPOINTMENT_COMPLETION_OPEN_CHECKLIST_CODE: &str = "appointment_completion_open_checklist";
/// A concierge may only create or move non-medical and internal appointments;
/// the UI shows the refusal translated.
const CONCIERGE_APPOINTMENT_TYPE_FORBIDDEN_CODE: &str = "concierge_appointment_type_forbidden";
const APPOINTMENT_REPORT_BEFORE_DATE_CODE: &str = "appointment_report_before_date";
const APPOINTMENT_REPORTED_FUTURE_DATE_CODE: &str = "appointment_reported_future_date";
const APPOINTMENT_REPORT_STATUS_NOT_OPEN_CODE: &str = "appointment_report_status_not_open";

/// Interpreter reports open once the appointment is confirmed (or already in
/// progress / completed). The code lets the client explain that the
/// coordinator still has to confirm the appointment.
fn report_status_not_open(
    appointment_id: Uuid,
    appointment_status: &str,
    message: &str,
) -> axum::response::Response {
    err_with_details(
        StatusCode::CONFLICT,
        message,
        serde_json::json!({
            "code": APPOINTMENT_REPORT_STATUS_NOT_OPEN_CODE,
            "appointment_id": appointment_id,
            "appointment_status": appointment_status,
        }),
    )
}

const APPOINTMENT_CANCEL_BILLED_REPORT_CODE: &str = "appointment_cancel_billed_report";

/// SQL condition (on `appointments a`): the appointment has an approved
/// interpreter report whose billing is still in force, i.e. its order line
/// does not exist yet (the billing sync creates it) or is not cancelled.
const APPROVED_REPORT_BILLING_ACTIVE_SQL: &str = r#"EXISTS (
    SELECT 1
    FROM interpreter_reports billed_report
    LEFT JOIN order_leistungen billed_line
           ON billed_line.source_interpreter_report_id = billed_report.id
    WHERE billed_report.appointment_id = a.id
      AND billed_report.approval_status = 'approved'
      AND billed_report.billing_reversed_at IS NULL
      AND billed_line.status IS DISTINCT FROM 'cancelled'
)"#;

/// An approved interpreter report bills the visit's hours, so the visit took
/// place: cancelling it would leave billed hours on a cancelled appointment.
/// Cancelling is refused until that billing is reversed (the report's order
/// line is cancelled); the answer names the report and the order line (owner
/// decision 2026-09-28).
async fn ensure_no_billed_reports_before_cancel_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT report.id AS report_id,
                  report.appointment_id,
                  report.hours::text AS hours,
                  interpreter.name AS interpreter_name,
                  a.title AS appointment_title,
                  a.date AS appointment_date,
                  line.id AS order_leistung_id,
                  line.status AS order_leistung_status,
                  line.description AS order_leistung_description,
                  o.id AS order_id,
                  o.order_number
           FROM interpreter_reports report
           JOIN appointments a ON a.id = report.appointment_id
           LEFT JOIN users interpreter ON interpreter.id = report.interpreter_id
           LEFT JOIN order_leistungen line
                  ON line.source_interpreter_report_id = report.id
                 AND NOT EXISTS (
                     SELECT 1
                     FROM interpreter_report_invoiced_line_consumptions c
                     WHERE c.report_id = report.id
                       AND c.order_leistung_id = line.id
                 )
                 AND NOT (
                     line.status = 'invoiced'
                     AND line.delivered_at IS NULL
                     AND line.approved_at IS NULL
                 )
           LEFT JOIN orders o ON o.id = COALESCE(line.order_id, a.order_id)
           WHERE report.appointment_id = ANY($1)
             AND report.approval_status = 'approved'
             AND report.billing_reversed_at IS NULL
             AND line.status IS DISTINCT FROM 'cancelled'
           ORDER BY a.date, report.created_at, report.id
           LIMIT 1"#,
    )
    .bind(appointment_ids)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "check billed interpreter reports before cancelling");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some(row) = row else {
        return Ok(());
    };
    let report_id: Uuid = row.try_get("report_id").unwrap_or_default();
    let hours: String = row.try_get("hours").unwrap_or_default();
    let order_leistung_id: Option<Uuid> = row.try_get("order_leistung_id").unwrap_or_default();
    let reversal_preview = match order_leistung_id {
        Some(line_id) => {
            crate::routes::invoices::service_reversal::preview_order_service_reversal(tx, line_id)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "preview billed report reversal");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                })?
                .map(|preview| preview.to_json())
        }
        None => None,
    };
    let order_number: Option<String> = row.try_get("order_number").unwrap_or_default();
    let message = match order_leistung_id {
        Some(line_id) => format!(
            "The appointment has an approved interpreter report ({report_id}, {hours} h) billed on order line {line_id}{}; reverse that billing before cancelling the appointment, or cancel it with reverse_billing (the line is cancelled, with a credit note when it is invoiced)",
            order_number
                .as_deref()
                .map(|number| format!(" of order {number}"))
                .unwrap_or_default()
        ),
        None => format!(
            "The appointment has an approved interpreter report ({report_id}, {hours} h) whose hours are billable; reverse that billing before cancelling the appointment, or cancel it with reverse_billing"
        ),
    };
    Err(err_with_details(
        StatusCode::CONFLICT,
        &message,
        serde_json::json!({
            "code": APPOINTMENT_CANCEL_BILLED_REPORT_CODE,
            "appointment_id": row.try_get::<Uuid, _>("appointment_id").unwrap_or_default(),
            "appointment_title": row.try_get::<String, _>("appointment_title").unwrap_or_default(),
            "appointment_date": row.try_get::<chrono::NaiveDate, _>("appointment_date").ok(),
            "report_id": report_id,
            "hours": hours,
            "interpreter_name": row.try_get::<Option<String>, _>("interpreter_name").unwrap_or_default(),
            "order_leistung_id": order_leistung_id,
            "order_leistung_status": row.try_get::<Option<String>, _>("order_leistung_status").unwrap_or_default(),
            "order_leistung_description": row.try_get::<Option<String>, _>("order_leistung_description").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_number": order_number,
            "reverse_billing_available": true,
            "reversal": reversal_preview,
        }),
    ))
}

/// Cancelling with `reverse_billing` (owner decision 2026-09-29): the
/// billing of every approved interpreter report of the appointments is
/// reversed in the caller's transaction. The report's order line is
/// cancelled — with a credit note when a released invoice bills it (finance
/// roles only), refused while a draft invoice reserves it — and the report
/// records who reversed its billing, when and why, so the billing sync never
/// bills it again. The report itself stays approved (it is the hours record).
async fn reverse_billed_reports_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    auth: &AuthUser,
    reason: &str,
) -> Result<Vec<crate::routes::invoices::service_reversal::ServiceReversal>, axum::response::Response>
{
    use crate::routes::invoices::service_reversal;
    let reports = sqlx::query(
        r#"SELECT report.id AS report_id,
                  report.appointment_id,
                  report.hours::text AS hours,
                  line.id AS order_leistung_id,
                  line.status AS order_leistung_status,
                  (line.status = 'invoiced'
                   AND line.delivered_at IS NULL
                   AND line.approved_at IS NULL) AS is_prepaid_pool_line
           FROM interpreter_reports report
           LEFT JOIN order_leistungen line ON line.source_interpreter_report_id = report.id
           WHERE report.appointment_id = ANY($1)
             AND report.approval_status = 'approved'
             AND report.billing_reversed_at IS NULL
           ORDER BY report.appointment_id, report.created_at, report.id
           FOR UPDATE OF report"#,
    )
    .bind(appointment_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load approved reports to reverse");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    let mut reversals: Vec<service_reversal::ServiceReversal> = Vec::new();
    let discard_all = |mut done: Vec<service_reversal::ServiceReversal>| async move {
        for reversal in &mut done {
            reversal.discard_documents().await;
        }
    };
    for report in reports {
        let report_id: Uuid = report.try_get("report_id").unwrap_or_default();
        let appointment_id: Uuid = report.try_get("appointment_id").unwrap_or_default();
        let line_id: Option<Uuid> = report.try_get("order_leistung_id").unwrap_or_default();
        let line_status: Option<String> =
            report.try_get("order_leistung_status").unwrap_or_default();
        let is_prepaid_pool_line: bool = report
            .try_get::<Option<bool>, _>("is_prepaid_pool_line")
            .unwrap_or_default()
            .unwrap_or(false);
        let consumed_pool_line_ids: std::collections::HashSet<Uuid> = match sqlx::query_scalar::<
            _,
            Uuid,
        >(
            "DELETE FROM interpreter_report_invoiced_line_consumptions WHERE report_id = $1 RETURNING order_leistung_id",
        )
        .bind(report_id)
        .fetch_all(&mut **tx)
        .await
        {
            Ok(ids) => ids.into_iter().collect(),
            Err(error) => {
                tracing::error!(%error, %report_id, "clear invoiced line consumptions on report reversal");
                discard_all(reversals).await;
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        };
        let mut reversed_line = None;
        let mut credit_notes = Vec::new();
        if let Some(line_id) = line_id
            && line_status.as_deref() != Some("cancelled")
        {
            let is_pool_line = is_prepaid_pool_line || consumed_pool_line_ids.contains(&line_id);
            let shared_with_other_reports = if is_pool_line {
                false
            } else {
                sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM interpreter_report_invoiced_line_consumptions WHERE order_leistung_id = $1)",
                )
                .bind(line_id)
                .fetch_one(&mut **tx)
                .await
                .unwrap_or(false)
            };
            if is_pool_line || shared_with_other_reports {
                // Never reverse a shared/pre-invoiced interpreter pool line when
                // reversing one visit's report (`billing_reversed_at = now()`
                // already removes its hours from `order_prepaid_interpreter_hours`).
                // Only detach `source_interpreter_report_id` (or hand it off to
                // another consumer on non-pool shared lines).
                let replacement_report: Option<Uuid> = if is_prepaid_pool_line {
                    None
                } else {
                    sqlx::query_scalar(
                        r#"SELECT c.report_id
                           FROM interpreter_report_invoiced_line_consumptions c
                           WHERE c.order_leistung_id = $1
                             AND NOT EXISTS (
                                 SELECT 1 FROM order_leistungen ol
                                 WHERE ol.source_interpreter_report_id = c.report_id
                             )
                           ORDER BY c.created_at, c.id
                           LIMIT 1"#,
                    )
                    .bind(line_id)
                    .fetch_optional(&mut **tx)
                    .await
                    .unwrap_or_default()
                };
                if let Err(error) = sqlx::query(
                    "UPDATE order_leistungen SET source_interpreter_report_id = $2 WHERE id = $1",
                )
                .bind(line_id)
                .bind(replacement_report)
                .execute(&mut **tx)
                .await
                {
                    tracing::error!(%error, %line_id, "reassign shared invoiced interpreter line report link");
                    discard_all(reversals).await;
                    return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
                }
            } else {
                match service_reversal::reverse_order_service_in_tx(
                    tx,
                    &service_reversal::ReverseServiceRequest {
                        leistung_id: line_id,
                        reason,
                        allow_credit_note: true,
                        actor: auth,
                        origin: "appointment_cancellation",
                        origin_id: Some(appointment_id),
                    },
                )
                .await
                {
                    Ok(reversal) => {
                        reversed_line = Some(line_id);
                        credit_notes = reversal.credit_notes_json();
                        reversals.push(reversal);
                    }
                    Err(response) => {
                        discard_all(reversals).await;
                        return Err(response);
                    }
                }
            }
        }
        let marked = sqlx::query(
            r#"UPDATE interpreter_reports
               SET billing_reversed_at = now(),
                   billing_reversed_by = $2,
                   billing_reversal_reason = $3
               WHERE id = $1 AND billing_reversed_at IS NULL"#,
        )
        .bind(report_id)
        .bind(auth.user_id)
        .bind(reason)
        .execute(&mut **tx)
        .await;
        let audited = match marked {
            Ok(_) => {
                audit::write_in_transaction(
                    tx,
                    &audit::domain_event(
                        "reverse_interpreter_report_billing",
                        Some(auth.user_id),
                        "interpreter_report",
                        Some(report_id),
                        serde_json::json!({
                            "appointment_id": appointment_id,
                            "hours": report.try_get::<String, _>("hours").unwrap_or_default(),
                            "order_leistung_id": line_id,
                            "previous_order_leistung_status": line_status,
                            "cancelled_order_leistung_id": reversed_line,
                            "credit_notes": credit_notes,
                            "reason": reason,
                        }),
                    ),
                )
                .await
            }
            Err(error) => Err(error),
        };
        if let Err(e) = audited {
            tracing::error!(error = %e, %report_id, "mark interpreter report billing reversed");
            discard_all(reversals).await;
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    }
    Ok(reversals)
}

const INTERPRETER_REPORT_SELF_REVIEW_CODE: &str = "interpreter_report_self_review";

/// Error code of an approval whose reviewer saw other hours than the stored ones.
const INTERPRETER_REPORT_CHANGED_CODE: &str = "interpreter_report_changed";

/// Error code of a report returned for revision without saying why.
const INTERPRETER_REPORT_REJECTION_REASON_REQUIRED_CODE: &str =
    "interpreter_report_rejection_reason_required";

/// A team lead booked as the interpreter reports its own visit; approving or
/// returning that report is left to another team lead, a patient manager or
/// the CEO (owner decision 2026-09-28). The CEO may review their own report
/// directly (owner decision 2026-12-05).
fn ensure_not_own_report(
    appointment_id: Uuid,
    report_id: Uuid,
    report_interpreter_id: Uuid,
    auth: &AuthUser,
) -> Result<(), axum::response::Response> {
    if report_interpreter_id != auth.user_id || auth.role == Role::Ceo {
        return Ok(());
    }
    Err(err_with_details(
        StatusCode::FORBIDDEN,
        "An interpreter report cannot be reviewed by its own interpreter",
        serde_json::json!({
            "code": INTERPRETER_REPORT_SELF_REVIEW_CODE,
            "appointment_id": appointment_id,
            "report_id": report_id,
        }),
    ))
}

/// Completion counts as delivery (billing lines, order execution evidence), so
/// it only opens on the appointment's own day in the business timezone. The
/// same holds for interpreter reports, whose approval bills the hours.
fn completion_precedes_appointment_date(
    appointment_date: chrono::NaiveDate,
    today: chrono::NaiveDate,
) -> bool {
    appointment_date > today
}

/// Rejects submitting or approving an interpreter report for an appointment
/// that has not taken place yet (dated after today in Europe/Berlin).
fn ensure_report_not_before_appointment_date(
    appointment_id: Uuid,
    appointment_date: chrono::NaiveDate,
    message: &str,
) -> Result<(), axum::response::Response> {
    let today = berlin_today();
    if !completion_precedes_appointment_date(appointment_date, today) {
        return Ok(());
    }
    Err(err_with_details(
        StatusCode::UNPROCESSABLE_ENTITY,
        message,
        serde_json::json!({
            "code": APPOINTMENT_REPORT_BEFORE_DATE_CODE,
            "appointment_id": appointment_id,
            "appointment_date": appointment_date,
            "today": today,
        }),
    ))
}

#[derive(Default)]
struct ClosedAppointmentArtifacts {
    checklist_changes: Vec<crate::routes::workflow_checklists::ChecklistItemSync>,
    cancelled_tasks: Vec<(Uuid, Uuid, String, Option<Uuid>)>,
    task_notifications: Vec<(Uuid, Uuid, Uuid)>,
    booking_decision_notifications:
        Vec<crate::services::concierge_service_tasks::PendingBookingDecisionNotification>,
}

impl ClosedAppointmentArtifacts {
    fn extend(&mut self, other: Self) {
        self.checklist_changes.extend(other.checklist_changes);
        self.cancelled_tasks.extend(other.cancelled_tasks);
        self.task_notifications.extend(other.task_notifications);
        self.booking_decision_notifications
            .extend(other.booking_decision_notifications);
    }

    async fn publish(self, state: &AppState, actor_id: Uuid, reason: &str) {
        crate::routes::workflow_checklists::publish_checklist_item_changes(
            state,
            actor_id,
            &self.checklist_changes,
        )
        .await;
        for (task_id, assigned_to, previous_status, appointment_id) in self.cancelled_tasks {
            crate::realtime::publish_task_event(
                state,
                Some(actor_id),
                "task.status_changed",
                task_id,
                serde_json::json!({
                    "assigned_to": assigned_to,
                    "status": "cancelled",
                    "previous_status": previous_status,
                    "reason": reason,
                    "appointment_id": appointment_id,
                }),
            )
            .await;
            crate::realtime::publish_concierge_operational_task_event(
                state,
                Some(actor_id),
                "concierge_operational_item.updated",
                task_id,
                assigned_to,
                serde_json::json!({
                    "assigned_to": assigned_to,
                    "status": "cancelled",
                    "previous_status": previous_status,
                    "reason": reason,
                    "appointment_id": appointment_id,
                }),
            )
            .await;
        }
        for (notification_id, user_id, task_id) in self.task_notifications {
            if notification_id == Uuid::nil() || user_id == Uuid::nil() {
                continue;
            }
            crate::realtime::publish_notification_event(
                state,
                user_id,
                "notification.created",
                Some(notification_id),
                serde_json::json!({
                    "entity_type": "concierge_task",
                    "entity_id": task_id,
                }),
            )
            .await;
        }
        crate::services::concierge_service_tasks::publish_booking_decision_notifications(
            state,
            &self.booking_decision_notifications,
        )
        .await;
    }
}

/// Cancels the open tasks of appointments that no longer take place, together
/// with their open sub-tasks at any depth (work-center sub-tasks carry no
/// appointment of their own). Like the work center's "close sub-tasks" answer,
/// every cancelled task gets a history entry and its linked workflow checklist
/// items follow it ("not required"). `title_prefixes` limits the cancelled
/// appointment tasks to the automatic concierge tasks. Returns the changed
/// checklist items, cancelled tasks, and assignee notifications for publishing
/// after commit.
async fn cancel_open_appointment_tasks_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    title_prefixes: Option<&[&str]>,
    actor_id: Uuid,
    reason: &str,
) -> Result<ClosedAppointmentArtifacts, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, reason, "cancel open tasks of closed appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let prefixes: Option<Vec<String>> =
        title_prefixes.map(|values| values.iter().map(|value| format!("{value}%")).collect());
    let open_tasks = sqlx::query_as::<_, (Uuid, String, Uuid, Option<Uuid>, String)>(
        r#"WITH RECURSIVE branch AS (
               SELECT id, ARRAY[id] AS path
               FROM tasks
               WHERE appointment_id = ANY($1)
                 AND deleted_at IS NULL
                 AND status NOT IN ('completed', 'cancelled')
                 -- A concierge service task follows its service's rules (Q4:
                 -- close_auto_concierge_artifacts_in_tx), not the appointment.
                 AND concierge_service_id IS NULL
                 AND ($2::text[] IS NULL OR title LIKE ANY($2))
               UNION ALL
               SELECT child.id, branch.path || child.id
               FROM tasks child
               JOIN branch ON child.parent_task_id = branch.id
               WHERE child.deleted_at IS NULL
                 AND child.concierge_service_id IS NULL
                 AND NOT child.id = ANY(branch.path)
           )
           SELECT task.id, task.status, task.assigned_to, task.appointment_id, task.title
           FROM tasks task
           WHERE task.id IN (SELECT id FROM branch)
             AND task.status NOT IN ('completed', 'cancelled')
             AND task.archived_at IS NULL
           ORDER BY task.created_at, task.id
           FOR UPDATE"#,
    )
    .bind(appointment_ids)
    .bind(prefixes)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;

    let mut artifacts = ClosedAppointmentArtifacts::default();
    for (task_id, previous_status, assigned_to, appointment_id, title) in open_tasks {
        sqlx::query(
            r#"UPDATE tasks
               SET status = 'cancelled',
                   completed_at = NULL,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(task_id)
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (task_id, event_type, actor_id, payload)
               VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(task_id)
        .bind(actor_id)
        .bind(serde_json::json!({
            "assigned_to": assigned_to,
            "status": "cancelled",
            "previous_status": previous_status,
            "reason": reason,
            "appointment_id": appointment_id,
        }))
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
        if assigned_to != actor_id {
            let notification_id = sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
                   VALUES ($1, 'operational_task_updated', 'Task cancelled', $2, 'concierge_task', $3, $4)
                   RETURNING id"#,
            )
            .bind(assigned_to)
            .bind(&title)
            .bind(task_id)
            .bind(serde_json::json!({
                "previous_status": previous_status,
                "status": "cancelled",
            }))
            .fetch_one(&mut **tx)
            .await
            .map_err(failed)?;
            artifacts
                .task_notifications
                .push((notification_id, assigned_to, task_id));
        }
        artifacts.checklist_changes.extend(
            crate::routes::workflow_checklists::sync_checklist_items_for_task_status(
                tx,
                task_id,
                &previous_status,
                "cancelled",
                actor_id,
            )
            .await
            .map_err(failed)?,
        );
        artifacts
            .cancelled_tasks
            .push((task_id, assigned_to, previous_status, appointment_id));
    }
    Ok(artifacts)
}

async fn close_terminal_appointment_artifacts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    completed_by: Uuid,
) -> Result<ClosedAppointmentArtifacts, axum::response::Response> {
    sqlx::query(
        r#"UPDATE appointment_checklists
           SET is_completed = true,
               closed_reason = 'appointment_cancelled',
               completed_by = COALESCE(completed_by, $2),
               completed_at = COALESCE(completed_at, now())
           WHERE appointment_id = ANY($1)
             AND NOT is_completed"#,
    )
    .bind(appointment_ids)
    .bind(completed_by)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "close terminal appointment checklists");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    let artifacts = cancel_open_appointment_tasks_in_tx(
        tx,
        appointment_ids,
        None,
        completed_by,
        "appointment_cancelled",
    )
    .await?;

    sqlx::query(
        r#"UPDATE reminders
           SET is_completed = true,
               closed_reason = 'appointment_cancelled',
               completed_at = COALESCE(completed_at, now())
           WHERE appointment_id = ANY($1)
             AND NOT is_completed"#,
    )
    .bind(appointment_ids)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "close terminal appointment reminders");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    Ok(artifacts)
}

async fn reject_pending_reports_for_cancelled_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    rejected_by: Uuid,
) -> Result<Vec<PendingAppointmentNotification>, axum::response::Response> {
    reject_pending_reports_in_tx(
        tx,
        appointment_ids,
        rejected_by,
        ReportAutoRejection::AppointmentCancelled,
    )
    .await
}

/// An interpreter taken off an appointment can no longer work on it, so the
/// reminders addressed to them there close (see `reminder_recipient_refusal`).
/// A team lead keeps reminders it may get through its patient assignment.
async fn close_unbooked_interpreter_reminders_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_id: Uuid,
    interpreter_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"UPDATE reminders
           SET is_completed = true,
               closed_reason = 'interpreter_unbooked',
               completed_at = now()
           WHERE appointment_id = $1
             AND user_id = $2
             AND NOT is_completed
             AND EXISTS (
                 SELECT 1 FROM users recipient
                 WHERE recipient.id = $2 AND recipient.role = 'interpreter'
             )"#,
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %appointment_id, "close reminders of an unbooked interpreter");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(())
}

/// Why a pending interpreter report was rejected without a reviewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReportAutoRejection {
    /// The appointment no longer takes place.
    AppointmentCancelled,
    /// Another interpreter (or none) is booked now.
    InterpreterChanged,
}

impl ReportAutoRejection {
    fn reason(self) -> &'static str {
        match self {
            ReportAutoRejection::AppointmentCancelled => "appointment_cancelled",
            ReportAutoRejection::InterpreterChanged => "interpreter_changed",
        }
    }

    fn note(self) -> &'static str {
        match self {
            ReportAutoRejection::AppointmentCancelled => {
                "Rejected automatically because the appointment was cancelled by user %s"
            }
            ReportAutoRejection::InterpreterChanged => {
                "Rejected automatically because the assigned interpreter changed (user %s)"
            }
        }
    }
}

/// Rejects the pending interpreter reports of these appointments, recording
/// who caused it, and writes an audit row per report in the same transaction.
/// Each report's interpreter is notified; the returned notifications are
/// published after commit.
async fn reject_pending_reports_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    rejected_by: Uuid,
    cause: ReportAutoRejection,
) -> Result<Vec<PendingAppointmentNotification>, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, reason = cause.reason(), "reject pending interpreter reports");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let rejected = sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
        r#"UPDATE interpreter_reports
           SET approval_status = 'rejected',
               approved_by = $2,
               approved_at = now(),
               notes = concat_ws(E'\n', NULLIF(notes, ''), format($3, $2::text)),
               updated_at = now()
           WHERE appointment_id = ANY($1)
             AND approval_status = 'pending'
           RETURNING id, appointment_id, interpreter_id"#,
    )
    .bind(appointment_ids)
    .bind(rejected_by)
    .bind(cause.note())
    .fetch_all(&mut **tx)
    .await
    .map_err(failed)?;
    let targets: Vec<BookingNoticeTarget> = rejected
        .iter()
        .map(
            |(report_id, appointment_id, interpreter_id)| BookingNoticeTarget {
                appointment_id: *appointment_id,
                interpreter_id: *interpreter_id,
                extra: serde_json::json!({
                    "report_id": report_id,
                    "reason": cause.reason(),
                }),
            },
        )
        .collect();
    for (report_id, appointment_id, interpreter_id) in rejected {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "reject_interpreter_report",
                Some(rejected_by),
                "appointment",
                Some(appointment_id),
                serde_json::json!({
                    "report_id": report_id,
                    "interpreter_id": interpreter_id,
                    "from": "pending",
                    "to": "rejected",
                    "reason": cause.reason(),
                }),
            ),
        )
        .await
        .map_err(failed)?;
    }
    insert_interpreter_booking_notifications(
        tx,
        InterpreterBookingNotice::ReportAutoRejected,
        &targets,
        rejected_by,
    )
    .await
    .map_err(failed)
}

/// Tells the interpreters booked on these (just cancelled) appointments that
/// the visits no longer take place; a declined booking is not told again.
/// Several occurrences of one interpreter make one notification.
async fn notify_interpreters_of_cancellation_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
) -> Result<Vec<PendingAppointmentNotification>, axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, "notify interpreters of cancelled appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let targets = load_booked_interpreter_targets_in_tx(tx, appointment_ids)
        .await
        .map_err(failed)?;
    insert_interpreter_booking_notifications(
        tx,
        InterpreterBookingNotice::AppointmentCancelled,
        &one_notice_per_interpreter(targets),
        cancelled_by,
    )
    .await
    .map_err(failed)
}

/// A past-dated appointment of an order that nothing shows to have taken
/// place (QA T2-06): still planned or confirmed, no interpreter booked (or
/// the booked one declined) and no interpreter report that is not rejected.
/// Cancelling the order or terminating its contract cancels it; other past
/// unfinished appointments stay open for the interpreter's report.
const PAST_APPOINTMENT_NOT_TAKEN_PLACE_SQL: &str = r#"(
    a.status IN ('planned', 'confirmed')
    AND (a.interpreter_id IS NULL
         OR a.interpreter_response IS NOT DISTINCT FROM 'declined')
    AND NOT EXISTS (
        SELECT 1
        FROM interpreter_reports report
        WHERE report.appointment_id = a.id
          AND report.approval_status <> 'rejected'
    )
)"#;

/// The appointments [`cancel_open_order_appointments_in_tx`] would cancel for
/// an order, read-only (id, date, start time): the contract termination
/// preview names them before anything is cancelled. Upcoming ones (planned or
/// confirmed, without an approved report in billing) and past ones nothing
/// shows to have taken place.
pub(crate) async fn order_appointments_to_cancel_preview(
    connection: &mut sqlx::PgConnection,
    order_id: Uuid,
) -> Result<Vec<(Uuid, chrono::NaiveDate, Option<chrono::NaiveTime>)>, sqlx::Error> {
    sqlx::query_as::<_, (Uuid, chrono::NaiveDate, Option<chrono::NaiveTime>)>(sqlx::AssertSqlSafe(
        format!(
            r#"SELECT a.id, a.date, a.time_start
           FROM appointments a
           WHERE a.order_id = $1
             AND (
                 (a.status IN ('planned', 'confirmed')
                  AND COALESCE(a.end_date, a.date) >= $2
                  AND NOT {APPROVED_REPORT_BILLING_ACTIVE_SQL})
                 OR (COALESCE(a.end_date, a.date) < $2
                     AND {PAST_APPOINTMENT_NOT_TAKEN_PLACE_SQL})
             )
           ORDER BY a.date, a.time_start NULLS LAST, a.id"#
        ),
    ))
    .bind(order_id)
    .bind(berlin_today())
    .fetch_all(connection)
    .await
}

/// What an order's cancellation (or its contract's termination) did with its
/// appointments (QA T2-06).
pub(crate) struct OrderAppointmentCancellation {
    /// Every appointment cancelled, upcoming and past, in date order.
    pub cancelled: Vec<Uuid>,
    /// The past-dated ones among them.
    pub cancelled_past: Vec<Uuid>,
    /// Past-dated unfinished appointments left open: in progress, or an
    /// interpreter is booked on them or reported them, so they may have taken
    /// place.
    pub kept_past: Vec<Uuid>,
}

/// Cancels an order's open appointments inside the transaction that cancels
/// the order or terminates its contract, with the side effects of a manual
/// cancellation: pending interpreter reports are rejected, checklists, tasks
/// and reminders close and automatic concierge artifacts are closed.
/// Upcoming appointments (planned or confirmed, dated today or later) are
/// cancelled unless an approved interpreter report whose billing is in force
/// shows they took place (they are part of the order's settlement); past ones
/// still planned or confirmed that nothing shows to have taken place are
/// cancelled too (QA T2-06). Other past unfinished appointments stay open for
/// the interpreter's report and are returned as `kept_past`. The caller
/// publishes the cancelled ones with [`publish_cancelled_order_appointments`]
/// after commit.
pub(crate) async fn cancel_open_order_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    cancelled_by: Uuid,
) -> Result<OrderAppointmentCancellation, axum::response::Response> {
    let rows = sqlx::query_as::<_, (Uuid, bool, bool)>(sqlx::AssertSqlSafe(format!(
        r#"SELECT a.id,
                  COALESCE(a.end_date, a.date) < $2 AS past,
                  COALESCE(a.end_date, a.date) >= $2
                  OR {PAST_APPOINTMENT_NOT_TAKEN_PLACE_SQL} AS cancel
           FROM appointments a
           WHERE a.order_id = $1
             AND (
                 (a.status IN ('planned', 'confirmed')
                  AND COALESCE(a.end_date, a.date) >= $2
                  AND NOT {APPROVED_REPORT_BILLING_ACTIVE_SQL})
                 OR (a.status IN ('planned', 'confirmed', 'in_progress')
                     AND COALESCE(a.end_date, a.date) < $2)
             )
           ORDER BY a.date, a.id
           FOR UPDATE OF a"#
    )))
    .bind(order_id)
    .bind(berlin_today())
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %order_id, "load open appointments of a cancelled order");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let to_cancel: Vec<Uuid> = rows
        .iter()
        .filter(|(_, _, cancel)| *cancel)
        .map(|(id, _, _)| *id)
        .collect();
    let cancelled = cancel_open_appointments_in_tx(tx, &to_cancel, cancelled_by).await?;
    let past = |id: &Uuid| rows.iter().any(|(row_id, past, _)| row_id == id && *past);
    let cancelled_past = cancelled.iter().copied().filter(past).collect();
    let kept_past = rows
        .iter()
        .filter(|(id, past, _)| *past && !cancelled.contains(id))
        .map(|(id, _, _)| *id)
        .collect();
    Ok(OrderAppointmentCancellation {
        cancelled,
        cancelled_past,
        kept_past,
    })
}

/// Cancels those of the given appointments that are still planned or
/// confirmed, inside the caller's transaction, with the side effects of a
/// manual cancellation (see [`cancel_open_order_appointments_in_tx`]).
/// Returns the appointments it cancelled; the caller publishes them with
/// [`publish_cancelled_order_appointments`] after commit.
pub(crate) async fn cancel_open_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
) -> Result<Vec<Uuid>, axum::response::Response> {
    if appointment_ids.is_empty() {
        return Ok(Vec::new());
    }

    let returned_ids = match sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE appointments
           SET status = 'cancelled', updated_at = now()
           WHERE id = ANY($1)
             AND status IN ('planned', 'confirmed', 'in_progress')
           RETURNING id"#,
    )
    .bind(appointment_ids)
    .fetch_all(&mut **tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return Err(resp);
            }
            tracing::error!(error = %e, "cancel open appointments");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    };
    // In the caller's order (RETURNING has none).
    let cancelled_ids: Vec<Uuid> = appointment_ids
        .iter()
        .copied()
        .filter(|id| returned_ids.contains(id))
        .collect();
    if cancelled_ids.is_empty() {
        return Ok(cancelled_ids);
    }
    // The interpreters' notifications are published after commit by
    // `publish_cancelled_order_appointments`.
    reject_pending_reports_for_cancelled_appointments_in_tx(tx, &cancelled_ids, cancelled_by)
        .await?;
    notify_interpreters_of_cancellation_in_tx(tx, &cancelled_ids, cancelled_by).await?;
    // The workflow checklist items of the cancelled tasks change in this
    // transaction; the order cancellation itself carries the audit trail.
    close_terminal_appointment_artifacts_in_tx(tx, &cancelled_ids, cancelled_by).await?;
    close_auto_concierge_artifacts_in_tx(tx, &cancelled_ids, cancelled_by).await?;
    end_interpreter_links_of_cancelled_in_tx(tx, &cancelled_ids, cancelled_by).await?;
    cancel_planned_medical_lines_for_cancelled_appointments_in_tx(tx, &cancelled_ids, cancelled_by)
        .await?;
    Ok(cancelled_ids)
}

/// Cancels unbilled planned order lines linked directly to a cancelled medical
/// appointment («Добавить в смету») so cancelled visits do not stay active in
/// the order estimate; the DB trigger releases `source_medical_appointment_id`.
async fn cancel_planned_medical_lines_for_cancelled_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
) -> Result<(), axum::response::Response> {
    if appointment_ids.is_empty() {
        return Ok(());
    }
    let mut affected_orders: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE order_leistungen
           SET status = 'cancelled',
               cancelled_at = now(),
               cancelled_by = $2,
               cancellation_reason = 'Termin storniert'
           WHERE source_medical_appointment_id = ANY($1)
             AND status = 'planned'
             AND delivered_at IS NULL
           RETURNING order_id"#,
    )
    .bind(appointment_ids)
    .bind(cancelled_by)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "cancel planned medical order lines for cancelled appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    affected_orders.sort();
    affected_orders.dedup();
    for order_id in affected_orders {
        if let Err(e) = crate::routes::orders::sync_order_total_estimated(tx, order_id).await {
            tracing::error!(error = %e, %order_id, "sync order total after cancelling visit line");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
        }
    }
    Ok(())
}

/// The interpreters of cancelled appointments keep their patient link only
/// through another active booking of the patient.
async fn end_interpreter_links_of_cancelled_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    cancelled_by: Uuid,
) -> Result<(), axum::response::Response> {
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, "end interpreter patient links of cancelled appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let pairs = booking_links::booked_pairs_in_tx(tx, appointment_ids)
        .await
        .map_err(failed)?;
    booking_links::end_unbooked_in_tx(tx, &pairs, Some(cancelled_by), "cancel_appointment")
        .await
        .map_err(failed)?;
    Ok(())
}

/// QA 2026-12-08 T7-05: the order plan enters a concierge service together
/// with its own non-medical calendar slot (`skip_concierge_bootstrap`), and
/// the slot stayed «Запланирован» when the service was cancelled. Once the
/// service is cancelled, its slot is cancelled in the same transaction, with
/// the side effects of a manual cancellation, when nothing else lives on it:
/// no automatic (bootstrap) service and no other open service. Returns the
/// cancelled slot and its order for [`publish_cancelled_service_slot`].
pub(crate) async fn cancel_slot_of_cancelled_service_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    service_id: Uuid,
    cancelled_by: Uuid,
) -> Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response> {
    let slot = sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        r#"SELECT appointment.id, appointment.order_id
           FROM concierge_services service
           JOIN appointments appointment ON appointment.id = service.appointment_id
           WHERE service.id = $1
             AND service.status = 'cancelled'
             AND service.request_source <> 'appointment_bootstrap'
             AND appointment.appointment_type = 'non_medical'
             AND appointment.status IN ('planned', 'confirmed')
             AND NOT EXISTS (
                 SELECT 1 FROM concierge_services other
                 WHERE other.appointment_id = appointment.id
                   AND other.id <> service.id
                   AND (other.request_source = 'appointment_bootstrap'
                        OR other.status <> 'cancelled')
             )
           FOR UPDATE OF appointment"#,
    )
    .bind(service_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %service_id, "load the calendar slot of a cancelled concierge service");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some((appointment_id, order_id)) = slot else {
        return Ok(None);
    };
    let cancelled = cancel_open_appointments_in_tx(tx, &[appointment_id], cancelled_by).await?;
    Ok((!cancelled.is_empty()).then_some((appointment_id, order_id)))
}

/// The audit and realtime events of a slot cancelled with its concierge
/// service ([`cancel_slot_of_cancelled_service_in_tx`]), after commit.
pub(crate) async fn publish_cancelled_service_slot(
    state: &AppState,
    actor_user_id: Uuid,
    slot: Option<(Uuid, Option<Uuid>)>,
) {
    if let Some((appointment_id, order_id)) = slot {
        publish_cancelled_appointments(
            state,
            actor_user_id,
            order_id,
            &[appointment_id],
            "concierge_service_cancelled",
        )
        .await;
    }
}

/// Realtime events for appointments the order cancelled: together with the
/// order (`order_cancelled`) or with a follow-up milestone marked not required
/// (`followup_not_required`), including the interpreter notifications written
/// in that transaction.
pub(crate) async fn publish_cancelled_order_appointments(
    state: &AppState,
    actor_user_id: Uuid,
    order_id: Uuid,
    appointment_ids: &[Uuid],
    reason: &'static str,
) {
    publish_cancelled_appointments(
        state,
        actor_user_id,
        Some(order_id),
        appointment_ids,
        reason,
    )
    .await;
}

async fn publish_cancelled_appointments(
    state: &AppState,
    actor_user_id: Uuid,
    order_id: Option<Uuid>,
    appointment_ids: &[Uuid],
    reason: &'static str,
) {
    if !appointment_ids.is_empty() {
        match sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>)>(
            r#"SELECT id, user_id, entity_id
               FROM user_notifications
               WHERE entity_type = 'appointment'
                 AND entity_id = ANY($1)
                 AND kind = ANY($2)
                 AND NOT is_read
                 AND created_at >= now() - interval '10 minutes'"#,
        )
        .bind(appointment_ids)
        .bind(vec![
            InterpreterBookingNotice::AppointmentCancelled.kind(),
            InterpreterBookingNotice::ReportAutoRejected.kind(),
        ])
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => {
                let notifications: Vec<PendingAppointmentNotification> = rows
                    .into_iter()
                    .map(
                        |(id, user_id, appointment_id)| PendingAppointmentNotification {
                            id,
                            user_id,
                            appointment_id,
                        },
                    )
                    .collect();
                publish_appointment_notifications(state, &notifications).await;
            }
            Err(error) => {
                tracing::error!(error = %error, ?order_id, "load interpreter notifications of cancelled appointments");
            }
        }
        // Also broadcast concierge booking-decision and task-cancellation
        // notices created in the same transaction (H35 + M18).
        if let Ok(decision_rows) = sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
            r#"SELECT n.id, n.user_id, n.entity_id
               FROM user_notifications n
               JOIN concierge_services cs ON cs.id = n.entity_id
               WHERE n.entity_type = 'concierge_service'
                 AND n.kind = 'concierge_booking_decision'
                 AND cs.appointment_id = ANY($1)
                 AND NOT n.is_read
                 AND n.created_at >= now() - interval '10 minutes'"#,
        )
        .bind(appointment_ids)
        .fetch_all(&state.db)
        .await
        {
            let decision_notices: Vec<_> = decision_rows
                .into_iter()
                .map(|(id, user_id, service_id)| {
                    crate::services::concierge_service_tasks::PendingBookingDecisionNotification {
                        id,
                        user_id,
                        service_id,
                    }
                })
                .collect();
            crate::services::concierge_service_tasks::publish_booking_decision_notifications(
                state,
                &decision_notices,
            )
            .await;
        }
        if let Ok(task_rows) = sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>)>(
            r#"SELECT t.id, t.assigned_to, t.appointment_id
               FROM tasks t
               WHERE t.appointment_id = ANY($1)
                 AND t.status = 'cancelled'
                 AND t.deleted_at IS NULL
                 AND t.updated_at >= now() - interval '10 minutes'"#,
        )
        .bind(appointment_ids)
        .fetch_all(&state.db)
        .await
        {
            for (task_id, assigned_to, appointment_id) in task_rows {
                crate::realtime::publish_task_event(
                    state,
                    Some(actor_user_id),
                    "task.status_changed",
                    task_id,
                    serde_json::json!({
                        "assigned_to": assigned_to,
                        "status": "cancelled",
                        "reason": reason,
                        "appointment_id": appointment_id,
                    }),
                )
                .await;
                crate::realtime::publish_concierge_operational_task_event(
                    state,
                    Some(actor_user_id),
                    "concierge_operational_item.updated",
                    task_id,
                    assigned_to,
                    serde_json::json!({
                        "assigned_to": assigned_to,
                        "status": "cancelled",
                        "reason": reason,
                        "appointment_id": appointment_id,
                    }),
                )
                .await;
            }
        }
        if let Ok(task_notice_rows) = sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
            r#"SELECT n.id, n.user_id, n.entity_id
               FROM user_notifications n
               JOIN tasks t ON t.id = n.entity_id
               WHERE n.entity_type = 'concierge_task'
                 AND n.kind = 'operational_task_updated'
                 AND t.appointment_id = ANY($1)
                 AND NOT n.is_read
                 AND n.created_at >= now() - interval '10 minutes'"#,
        )
        .bind(appointment_ids)
        .fetch_all(&state.db)
        .await
        {
            for (notification_id, user_id, task_id) in task_notice_rows {
                crate::realtime::publish_notification_event(
                    state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "concierge_task",
                        "entity_id": task_id,
                    }),
                )
                .await;
            }
        }
    }
    for appointment_id in appointment_ids {
        state.audit_sender.try_send(audit::domain_event(
            "update_appointment_status",
            Some(actor_user_id),
            "appointment",
            Some(*appointment_id),
            serde_json::json!({
                "to": "cancelled",
                "reason": reason,
                "order_id": order_id,
            }),
        ));
        crate::realtime::publish_appointment_event(
            state,
            Some(actor_user_id),
            "appointment.status_changed",
            *appointment_id,
            serde_json::json!({
                "status": "cancelled",
                "recurrence_scope": "single",
                "affected_count": 1,
                "reason": reason,
                "order_id": order_id,
            }),
        )
        .await;
    }
}

fn is_valid_checklist_phase(value: &str) -> bool {
    matches!(value, "preparation" | "execution" | "followup" | "done")
}

fn is_valid_recurrence_frequency(value: &str) -> bool {
    matches!(value, "daily" | "weekly" | "monthly")
}

fn parse_appointment_recurrence_scope(
    value: Option<&str>,
    recurrence_series_id: Option<Uuid>,
) -> Result<AppointmentRecurrenceScope, &'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None | Some("single") => Ok(AppointmentRecurrenceScope::Single),
        Some("following") => {
            if recurrence_series_id.is_some() {
                Ok(AppointmentRecurrenceScope::Following)
            } else {
                Err("Following scope is only available for recurring appointments")
            }
        }
        Some("series") => {
            if recurrence_series_id.is_some() {
                Ok(AppointmentRecurrenceScope::Series)
            } else {
                Err("Series scope is only available for recurring appointments")
            }
        }
        _ => Err("recurrence_scope must be single, following or series"),
    }
}

async fn recompute_appointment_series_metadata(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    series_id: Uuid,
) -> Result<(), axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, date
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY date, recurrence_index, created_at, id"#,
    )
    .bind(series_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, series_id = %series_id, "recompute appointment series metadata: load rows");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    if rows.is_empty() {
        return Ok(());
    }

    let recurrence_count = rows.len() as i32;
    let recurrence_until = rows
        .last()
        .and_then(|row| row.try_get::<chrono::NaiveDate, _>("date").ok())
        .ok_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?;

    for (index, row) in rows.iter().enumerate() {
        let appointment_id: Uuid = row
            .try_get("id")
            .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?;

        sqlx::query(
            r#"UPDATE appointments
               SET recurrence_index = $2,
                   recurrence_count = $3,
                   recurrence_until = $4
               WHERE id = $1"#,
        )
        .bind(appointment_id)
        .bind(index as i32)
        .bind(recurrence_count)
        .bind(recurrence_until)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, series_id = %series_id, "recompute appointment series metadata: update row");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    }

    Ok(())
}

async fn defer_appointment_schedule_constraints(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<(), axum::response::Response> {
    let statement = format!(
        "SET CONSTRAINTS {} DEFERRED",
        APPOINTMENT_SCHEDULE_CONSTRAINTS.join(", ")
    );
    sqlx::query(sqlx::AssertSqlSafe::<&str>(&statement))
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "defer appointment schedule constraints");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate appointment schedule",
            )
        })?;
    Ok(())
}

async fn load_active_recurring_scope_preview(
    state: &AppState,
    series_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    match sqlx::query(
        r#"SELECT a.id,
                  a.date,
                  a.status,
                  a.recurrence_index,
                  COALESCE(checklists.open_count, 0) AS open_checklist_count
           FROM appointments a
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE NOT c.is_completed) AS open_count
             FROM appointment_checklists c
             WHERE c.appointment_id = a.id
           ) checklists ON true
           WHERE a.recurrence_series_id = $1
             AND a.status NOT IN ('completed', 'cancelled')
           ORDER BY a.date, a.recurrence_index, a.created_at, a.id"#,
    )
    .bind(series_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Ok(rows
            .into_iter()
            .map(|row| {
                serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "date": row
                        .try_get::<chrono::NaiveDate, _>("date")
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "recurrence_index": row.try_get::<i32, _>("recurrence_index").unwrap_or(0),
                    "open_checklist_count": row.try_get::<i64, _>("open_checklist_count").unwrap_or_default() as i32,
                })
            })
            .collect()),
        Err(e) => {
            tracing::error!(error = %e, series_id = %series_id, "load recurring scope preview");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recurring scope preview",
            ))
        }
    }
}

async fn load_recurring_series_lineage_history(
    state: &AppState,
    series_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    match sqlx::query(
        r#"WITH RECURSIVE series_stats AS (
               SELECT recurrence_series_id AS series_id,
                      MIN(recurrence_parent_series_id::text)::uuid AS parent_series_id,
                      MIN(recurrence_split_from_appointment_id::text)::uuid AS split_from_appointment_id,
                      MIN(recurrence_split_from_index) AS split_from_index,
                      MIN(date) AS first_date,
                      MAX(date) AS last_date,
                      COUNT(*)::int AS total_occurrences,
                      COUNT(*) FILTER (WHERE status NOT IN ('completed', 'cancelled'))::int AS active_occurrences,
                      COUNT(*) FILTER (WHERE status = 'completed')::int AS completed_occurrences,
                      COUNT(*) FILTER (WHERE status = 'cancelled')::int AS cancelled_occurrences
               FROM appointments
               WHERE recurrence_series_id IS NOT NULL
               GROUP BY recurrence_series_id
           ),
           ancestors AS (
               SELECT series_id, parent_series_id, 0 AS depth, ARRAY[series_id] AS path
               FROM series_stats
               WHERE series_id = $1
               UNION ALL
               SELECT parent.series_id,
                      parent.parent_series_id,
                      ancestors.depth - 1,
                      ancestors.path || parent.series_id
               FROM ancestors
               JOIN series_stats parent ON parent.series_id = ancestors.parent_series_id
               WHERE NOT parent.series_id = ANY(ancestors.path)
                 AND ancestors.depth > -32
           ),
           descendants AS (
               SELECT series_id, parent_series_id, 0 AS depth, ARRAY[series_id] AS path
               FROM series_stats
               WHERE series_id = $1
               UNION ALL
               SELECT child.series_id,
                      child.parent_series_id,
                      descendants.depth + 1,
                      descendants.path || child.series_id
               FROM descendants
               JOIN series_stats child ON child.parent_series_id = descendants.series_id
               WHERE NOT child.series_id = ANY(descendants.path)
                 AND descendants.depth < 32
           ),
           related AS (
               SELECT series_id, MIN(depth) AS depth
               FROM (
                   SELECT series_id, depth FROM ancestors
                   UNION ALL
                   SELECT series_id, depth FROM descendants
               ) combined
               GROUP BY series_id
           )
           SELECT related.series_id,
                  stats.parent_series_id,
                  stats.split_from_appointment_id,
                  stats.split_from_index,
                  stats.first_date,
                  stats.last_date,
                  stats.total_occurrences,
                  stats.active_occurrences,
                  stats.completed_occurrences,
                  stats.cancelled_occurrences,
                  CASE
                      WHEN related.depth < 0 THEN 'ancestor'
                      WHEN related.depth = 0 THEN 'current'
                      ELSE 'descendant'
                  END AS relation,
                  ABS(related.depth)::int AS depth
           FROM related
           JOIN series_stats stats ON stats.series_id = related.series_id
           ORDER BY related.depth, stats.first_date, stats.series_id"#,
    )
    .bind(series_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Ok(rows
            .into_iter()
            .map(|row| {
                serde_json::json!({
                    "series_id": row.try_get::<Uuid, _>("series_id").unwrap_or_default(),
                    "parent_series_id": row.try_get::<Option<Uuid>, _>("parent_series_id").unwrap_or_default(),
                    "split_from_appointment_id": row.try_get::<Option<Uuid>, _>("split_from_appointment_id").unwrap_or_default(),
                    "split_from_index": row.try_get::<Option<i32>, _>("split_from_index").unwrap_or_default(),
                    "first_date": row.try_get::<chrono::NaiveDate, _>("first_date").map(|value| value.to_string()).unwrap_or_default(),
                    "last_date": row.try_get::<chrono::NaiveDate, _>("last_date").map(|value| value.to_string()).unwrap_or_default(),
                    "total_occurrences": row.try_get::<i32, _>("total_occurrences").unwrap_or_default(),
                    "active_occurrences": row.try_get::<i32, _>("active_occurrences").unwrap_or_default(),
                    "completed_occurrences": row.try_get::<i32, _>("completed_occurrences").unwrap_or_default(),
                    "cancelled_occurrences": row.try_get::<i32, _>("cancelled_occurrences").unwrap_or_default(),
                    "relation": row.try_get::<String, _>("relation").unwrap_or_else(|_| "current".to_string()),
                    "depth": row.try_get::<i32, _>("depth").unwrap_or_default(),
                })
            })
            .collect()),
        Err(e) => {
            tracing::error!(error = %e, series_id = %series_id, "load recurring lineage history");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recurring lineage history",
            ))
        }
    }
}

fn appointment_schedule_conflict_message_from_constraint(constraint: Option<&str>) -> &'static str {
    match constraint {
        Some(name) if name.contains("_interpreter_") => {
            "Appointment conflicts with an existing interpreter booking"
        }
        Some(name) if name.contains("_doctor_") => {
            "Appointment conflicts with an existing doctor booking"
        }
        Some(name) if name.contains("_patient_") => {
            "Appointment conflicts with an existing patient booking"
        }
        _ => "Appointment conflicts with an existing booking",
    }
}

fn appointment_schedule_conflict_from_db_error(
    error: &sqlx::Error,
) -> Option<axum::response::Response> {
    match error {
        sqlx::Error::Database(db_error) if db_error.code().as_deref() == Some("23P01") => {
            Some(err_with_details(
                StatusCode::CONFLICT,
                appointment_schedule_conflict_message_from_constraint(db_error.constraint()),
                serde_json::json!({
                    "conflicts": {
                        "patient_conflict_count": 0,
                        "interpreter_conflict_count": 0,
                        "doctor_conflict_count": 0,
                        "has_conflicts": true,
                        "patient_conflicts": [],
                        "interpreter_conflicts": [],
                        "doctor_conflicts": [],
                    }
                }),
            ))
        }
        _ => None,
    }
}

fn appointment_validation_from_db_error(error: &sqlx::Error) -> Option<axum::response::Response> {
    let sqlx::Error::Database(db_error) = error else {
        return None;
    };
    if db_error.code().as_deref() != Some("23514") {
        return None;
    }

    match db_error.constraint() {
        Some("appointments_time_pair_check") => Some(appointment_time_range_refusal(
            "time_start and time_end must be provided together",
        )),
        Some("appointments_time_order_check") => {
            Some(appointment_time_range_refusal(APPOINTMENT_TIME_INVERTED))
        }
        Some("appointments_terminal_status_transition_check") => Some(err(
            StatusCode::CONFLICT,
            "Appointment status cannot move backwards or reopen a terminal appointment",
        )),
        _ => None,
    }
}

fn appointment_write_error_response(error: &sqlx::Error) -> Option<axum::response::Response> {
    appointment_schedule_conflict_from_db_error(error)
        .or_else(|| appointment_validation_from_db_error(error))
}

#[allow(clippy::too_many_arguments)]
async fn insert_appointment_occurrence(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_id: Uuid,
    patient_id: Uuid,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    order_id: Option<Uuid>,
    appointment_type: &str,
    title: &str,
    date: chrono::NaiveDate,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    location: Option<&str>,
    category: Option<&str>,
    notes: Option<&str>,
    recurrence_series_id: Option<Uuid>,
    recurrence_frequency: Option<&str>,
    recurrence_interval: Option<i32>,
    recurrence_count: Option<i32>,
    recurrence_until: Option<chrono::NaiveDate>,
    recurrence_end_mode: Option<&str>,
    recurrence_index: i32,
    created_by: Uuid,
    interpreter_response: Option<&str>,
    care_path_kind: &str,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        // A new occurrence of a series is released to the portal when it has
        // no order, is internal, or when the series already is.
        "INSERT INTO appointments (id, patient_id, provider_id, doctor_id, owner_user_id, interpreter_id, order_id, appointment_type, title, date, time_start, time_end, location, category, notes, recurrence_series_id, recurrence_frequency, recurrence_interval, recurrence_count, recurrence_until, recurrence_end_mode, recurrence_index, created_by, interpreter_response, care_path_kind, portal_released_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,
                 CASE WHEN $7::uuid IS NULL OR $8 = 'internal' THEN now()
                      WHEN EXISTS (SELECT 1 FROM appointments series
                                   WHERE (series.recurrence_series_id = $16::uuid OR series.id = $16::uuid)
                                     AND series.portal_released_at IS NOT NULL) THEN now()
                 END)",
    )
    .bind(appointment_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(owner_user_id)
    .bind(interpreter_id)
    .bind(order_id)
    .bind(appointment_type)
    .bind(title)
    .bind(date)
    .bind(time_start)
    .bind(time_end)
    .bind(location)
    .bind(category)
    .bind(notes)
    .bind(recurrence_series_id)
    .bind(recurrence_frequency)
    .bind(recurrence_interval)
    .bind(recurrence_count)
    .bind(recurrence_until)
    .bind(recurrence_end_mode)
    .bind(recurrence_index)
    .bind(created_by)
    .bind(interpreter_response)
    .bind(care_path_kind)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| {
        if let Some(resp) = appointment_write_error_response(&e) {
            return resp;
        }
        tracing::error!(error = %e, appointment_id = %appointment_id, "insert appointment occurrence");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })
}

async fn split_appointment_series_from_occurrence(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    source_series_id: Uuid,
    new_series_id: Uuid,
    split_from_index: i32,
) -> Result<Option<Uuid>, axum::response::Response> {
    if split_from_index <= 0 || source_series_id == new_series_id {
        return Ok(None);
    }

    let rows_affected = sqlx::query(
        r#"UPDATE appointments
           SET recurrence_series_id = $2,
               recurrence_parent_series_id = $1,
               recurrence_split_from_appointment_id = $2,
               recurrence_split_from_index = $3
           WHERE recurrence_series_id = $1
             AND recurrence_index >= $3"#,
    )
    .bind(source_series_id)
    .bind(new_series_id)
    .bind(split_from_index)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            source_series_id = %source_series_id,
            new_series_id = %new_series_id,
            split_from_index,
            "split appointment series"
        );
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .rows_affected();

    if rows_affected == 0 {
        return Err(err(
            StatusCode::CONFLICT,
            "No appointments remain to split from this occurrence",
        ));
    }

    recompute_appointment_series_metadata(tx, source_series_id).await?;
    recompute_appointment_series_metadata(tx, new_series_id).await?;

    Ok(Some(new_series_id))
}

#[allow(clippy::result_large_err)]
fn parse_recurrence_from_fields(
    recurrence_frequency: Option<&str>,
    recurrence_interval: Option<i32>,
    recurrence_count: Option<i32>,
    recurrence_until: Option<&str>,
    start_date: chrono::NaiveDate,
) -> Result<Option<AppointmentRecurrence>, axum::response::Response> {
    let has_frequency = recurrence_frequency
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false);
    let has_other_fields = recurrence_interval.is_some()
        || recurrence_count.is_some()
        || recurrence_until
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false);

    if !has_frequency {
        if has_other_fields {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recurrence_frequency is required when recurrence fields are provided",
            ));
        }
        return Ok(None);
    }

    let frequency = recurrence_frequency
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if !is_valid_recurrence_frequency(&frequency) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence_frequency must be daily, weekly or monthly",
        ));
    }

    let interval = recurrence_interval.unwrap_or(1);
    if interval <= 0 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence_interval must be greater than 0",
        ));
    }

    let count = match recurrence_count {
        Some(value) if value < 2 => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recurrence_count must be at least 2 when recurrence is enabled",
            ));
        }
        Some(value) if value > 90 => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recurrence_count cannot exceed 90 appointments",
            ));
        }
        value => value,
    };

    let until = match recurrence_until {
        Some(raw) if !raw.trim().is_empty() => {
            match chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
                Ok(value) => {
                    if value <= start_date {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "recurrence_until must be later than the first appointment date",
                        ));
                    }
                    if value > start_date + chrono::Days::new(365) {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "recurrence_until cannot be more than 365 days after the first appointment",
                        ));
                    }
                    Some(value)
                }
                Err(_) => {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invalid recurrence_until (YYYY-MM-DD)",
                    ));
                }
            }
        }
        _ => None,
    };

    if count.is_none() && until.is_none() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence_count or recurrence_until is required when recurrence is enabled",
        ));
    }
    if count.is_some() && until.is_some() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Use exactly one recurrence end condition: recurrence_count or recurrence_until",
        ));
    }

    Ok(Some(AppointmentRecurrence {
        frequency,
        interval,
        count,
        until,
        end_mode: if count.is_some() {
            "count".to_string()
        } else {
            "until".to_string()
        },
    }))
}

#[allow(clippy::result_large_err)]
fn parse_appointment_recurrence(
    body: &CreateAppointment,
    start_date: chrono::NaiveDate,
) -> Result<Option<AppointmentRecurrence>, axum::response::Response> {
    parse_recurrence_from_fields(
        body.recurrence_frequency.as_deref(),
        body.recurrence_interval,
        body.recurrence_count,
        body.recurrence_until.as_deref(),
        start_date,
    )
}

fn advance_recurrence_date(
    value: chrono::NaiveDate,
    frequency: &str,
    interval: i32,
) -> Option<chrono::NaiveDate> {
    match frequency {
        "daily" => value.checked_add_days(chrono::Days::new(interval as u64)),
        "weekly" => value.checked_add_days(chrono::Days::new((interval as u64) * 7)),
        "monthly" => value.checked_add_months(chrono::Months::new(interval as u32)),
        _ => None,
    }
}

fn build_monthly_recurrence_date(
    start_date: chrono::NaiveDate,
    occurrence_index: i32,
    interval: i32,
) -> Option<chrono::NaiveDate> {
    let total_month_offset = occurrence_index.checked_mul(interval)?;
    let absolute_month = start_date.month0() as i32 + total_month_offset;
    let year = start_date.year() + absolute_month.div_euclid(12);
    let month0 = absolute_month.rem_euclid(12) as u32;
    let month = month0 + 1;
    // Validate (year, month): an out-of-range year yields None and propagates a proper error.
    chrono::NaiveDate::from_ymd_opt(year, month, 1)?;
    let next_month_start = if month == 12 {
        chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)?
    } else {
        chrono::NaiveDate::from_ymd_opt(year, month + 1, 1)?
    };
    let last_day = (next_month_start - chrono::Days::new(1)).day();
    chrono::NaiveDate::from_ymd_opt(year, month, start_date.day().min(last_day))
}

#[allow(clippy::result_large_err)]
fn build_recurrence_dates(
    start_date: chrono::NaiveDate,
    recurrence: Option<&AppointmentRecurrence>,
) -> Result<Vec<chrono::NaiveDate>, axum::response::Response> {
    const MAX_RECURRING_APPOINTMENTS: usize = 90;

    let Some(recurrence) = recurrence else {
        return Ok(vec![start_date]);
    };

    let mut dates = vec![start_date];
    let mut current = start_date;

    loop {
        if let Some(count) = recurrence.count
            && dates.len() >= count as usize
        {
            break;
        }

        let occurrence_index = dates.len() as i32;
        let Some(next_date) = (if recurrence.frequency == "monthly" {
            build_monthly_recurrence_date(start_date, occurrence_index, recurrence.interval)
        } else {
            advance_recurrence_date(current, &recurrence.frequency, recurrence.interval)
        }) else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Failed to calculate recurring appointment dates",
            ));
        };

        if let Some(until) = recurrence.until
            && next_date > until
        {
            break;
        }

        dates.push(next_date);
        current = next_date;

        if dates.len() > MAX_RECURRING_APPOINTMENTS {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Recurring appointment series cannot exceed 90 appointments",
            ));
        }
    }

    if dates.len() < 2 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Recurring appointment settings did not create any additional occurrences",
        ));
    }

    Ok(dates)
}

fn merge_conflict_items(
    target: &mut Vec<serde_json::Value>,
    seen_ids: &mut HashSet<String>,
    payload: &serde_json::Value,
) {
    let Some(items) = payload.as_array() else {
        return;
    };

    for item in items {
        let dedupe_key = item
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| item.to_string());
        if seen_ids.insert(dedupe_key) {
            target.push(item.clone());
        }
    }
}

fn merge_conflicts_payload(payloads: &[serde_json::Value]) -> serde_json::Value {
    let mut patient_conflicts = Vec::new();
    let mut interpreter_conflicts = Vec::new();
    let mut doctor_conflicts = Vec::new();
    let mut patient_seen = HashSet::new();
    let mut interpreter_seen = HashSet::new();
    let mut doctor_seen = HashSet::new();

    for payload in payloads {
        merge_conflict_items(
            &mut patient_conflicts,
            &mut patient_seen,
            &payload["patient_conflicts"],
        );
        merge_conflict_items(
            &mut interpreter_conflicts,
            &mut interpreter_seen,
            &payload["interpreter_conflicts"],
        );
        merge_conflict_items(
            &mut doctor_conflicts,
            &mut doctor_seen,
            &payload["doctor_conflicts"],
        );
    }

    let patient_conflict_count = patient_conflicts.len();
    let interpreter_conflict_count = interpreter_conflicts.len();
    let doctor_conflict_count = doctor_conflicts.len();

    serde_json::json!({
        "patient_conflict_count": patient_conflict_count,
        "interpreter_conflict_count": interpreter_conflict_count,
        "doctor_conflict_count": doctor_conflict_count,
        "has_conflicts": patient_conflict_count > 0
            || interpreter_conflict_count > 0
            || doctor_conflict_count > 0,
        "patient_conflicts": patient_conflicts,
        "interpreter_conflicts": interpreter_conflicts,
        "doctor_conflicts": doctor_conflicts,
    })
}

fn is_valid_communication_target(value: &str) -> bool {
    matches!(value, "clinic" | "doctor" | "service_provider")
}

fn is_valid_communication_direction(value: &str) -> bool {
    matches!(value, "outbound" | "inbound")
}

fn is_valid_communication_channel(value: &str) -> bool {
    matches!(
        value,
        "phone" | "email" | "portal" | "fax" | "whatsapp" | "other"
    )
}

fn is_valid_communication_status(value: &str) -> bool {
    matches!(
        value,
        "planned" | "sent" | "answered" | "closed" | "cancelled"
    )
}

fn parse_query_date(
    value: Option<String>,
    field: &'static str,
) -> Result<Option<chrono::NaiveDate>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::NaiveDate::parse_from_str(&raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| match field {
                "date_from" => "Invalid date_from (YYYY-MM-DD)",
                "date_to" => "Invalid date_to (YYYY-MM-DD)",
                _ => "Invalid date (YYYY-MM-DD)",
            }),
        _ => Ok(None),
    }
}

fn validate_query_date_range(
    date_from: Option<chrono::NaiveDate>,
    date_to: Option<chrono::NaiveDate>,
) -> Result<(), &'static str> {
    if let (Some(date_from), Some(date_to)) = (date_from, date_to)
        && date_to < date_from
    {
        return Err("date_to must be on or after date_from");
    }
    Ok(())
}

/// Longest date window (inclusive days) the scheduler loads as one calendar view.
const CALENDAR_WINDOW_MAX_DAYS: i64 = 62;
/// Safety cap for a calendar window; well above a busy month.
const CALENDAR_WINDOW_ROW_CAP: i64 = 2000;
/// Cap for open-ended lists, which show the newest appointments first.
const APPOINTMENT_LIST_ROW_CAP: i64 = 200;

/// A bounded date window is a calendar view: it must contain every appointment
/// in the window, in chronological order. Capping it at the newest rows dropped
/// the earliest days of a busy week. Other lists keep newest-first with the
/// smaller cap. Returns (calendar window, row cap).
fn appointment_list_window(
    date_from: Option<chrono::NaiveDate>,
    date_to: Option<chrono::NaiveDate>,
) -> (bool, i64) {
    match (date_from, date_to) {
        (Some(date_from), Some(date_to))
            if (date_to - date_from).num_days() < CALENDAR_WINDOW_MAX_DAYS =>
        {
            (true, CALENDAR_WINDOW_ROW_CAP)
        }
        _ => (false, APPOINTMENT_LIST_ROW_CAP),
    }
}

fn parse_optional_rfc3339(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::DateTime::parse_from_rfc3339(raw)
            .map(|value| Some(value.with_timezone(&chrono::Utc)))
            .map_err(|_| match field {
                "due_at" => "Invalid due_at (RFC3339)",
                _ => "Invalid datetime (RFC3339)",
            }),
        _ => Ok(None),
    }
}

async fn get_appointment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    // The CEO assistant reads what the appointment list shows him (RBAC
    // "reads everything, changes nothing", QA 2026-11-01 E7); his `can_edit`
    // stays false without `appointments.edit`.
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }

    match sqlx::query(
        r#"SELECT a.id, a.patient_id, a.provider_id, a.doctor_id, a.order_id, o.order_number, a.interpreter_id,
                  a.owner_user_id,
                  a.appointment_type, a.care_path_kind, a.followup_milestone, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.location,
                  a.category, a.status, a.interpreter_response, a.interpreter_response_comment,
                  a.checklist_phase,
                  a.preparation_notes, a.followup_notes, a.notes, a.patient_plan_text, a.patient_preparation_note, a.created_at,
                  -- The visit's own mark, else its order's planning
                  -- (access::APPOINTMENT_INTERPRETER_NEEDED_SQL).
                  COALESCE(
                      a.interpreter_needed,
                      EXISTS (
                          SELECT 1 FROM order_planning_preparation interpreter_need
                          WHERE interpreter_need.order_id = a.order_id
                            AND interpreter_need.interpreter_required
                      )
                  ) AS interpreter_needed,
                  a.recurrence_series_id, a.recurrence_frequency, a.recurrence_interval,
                  a.recurrence_count, a.recurrence_until, a.recurrence_end_mode, a.recurrence_index,
                  a.recurrence_parent_series_id, a.recurrence_split_from_appointment_id,
                  a.recurrence_split_from_index,
                  CASE
                      WHEN a.recurrence_series_id IS NULL THEN 1
                      ELSE (
                          SELECT COUNT(*)
                          FROM appointments series
                          WHERE series.recurrence_series_id = a.recurrence_series_id
                      )
                  END AS recurrence_series_size,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  -- When the interpreter was booked or answered last, from
                  -- the audit trail of this appointment: the timeline dates
                  -- the booking with it, not with the visit (QA D-17).
                  (SELECT max(trail.created_at)
                   FROM audit_log trail
                   WHERE trail.entity_type = 'appointment'
                     AND trail.entity_id = a.id
                     AND trail.action IN ('assign_interpreter', 'interpreter_response')
                  ) AS interpreter_state_at
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   COALESCE(
                       jsonb_agg(
                           jsonb_build_object(
                               'provider_id', adp.provider_id,
                               'provider_name', adp_provider.name,
                               'doctor_id', adp.doctor_id,
                               'doctor_name', adp_doctor.name
                           )
                           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                       ),
                       '[]'::jsonb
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
           LEFT JOIN orders o ON o.id = a.order_id
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           WHERE a.id = $1"#,
    )
    .bind(apt_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(a)) => {
            let appointment_id: Uuid = match a.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let patient_id: Uuid = match a.try_get("patient_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let interpreter_id: Option<Uuid> = match a.try_get("interpreter_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let owner_user_id: Option<Uuid> = match a.try_get("owner_user_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };

            match can_access_appointment(
                &state,
                &auth,
                appointment_id,
                Some(patient_id),
                interpreter_id,
                owner_user_id,
            )
            .await
            {
                Ok(true) => {}
                Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
                Err(resp) => return resp,
            }

            // The detail tells the client whether the change actions will be
            // accepted, so it does not offer an edit the server refuses (the
            // team lead's team context is read-only).
            let appointment_type: String = a.try_get("appointment_type").unwrap_or_default();
            let can_edit = if auth.can(Capability::AppointmentsEdit)
                && !is_blocked_slot(&auth, &appointment_type)
            {
                match can_change_appointment(
                    &state,
                    &auth,
                    appointment_id,
                    Some(patient_id),
                    interpreter_id,
                    owner_user_id,
                )
                .await
                {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            } else {
                false
            };

            let recurrence_series_id: Option<Uuid> = match a.try_get("recurrence_series_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            // An interpreter only sees its own booked occurrence, never sibling
            // occurrences or split series of the patient; a team lead in
            // read-only team context likewise does not see unbooked siblings.
            let expose_series_siblings = !is_blocked_slot(&auth, &appointment_type)
                && auth.role != Role::Interpreter
                && (auth.role != Role::TeamleadInterpreter || can_edit);
            let recurring_scope_preview = match (expose_series_siblings, recurrence_series_id) {
                (true, Some(series_id)) => {
                    match load_active_recurring_scope_preview(&state, series_id).await {
                        Ok(value) => value,
                        Err(resp) => return resp,
                    }
                }
                _ => Vec::new(),
            };
            let recurring_lineage_history = match (expose_series_siblings, recurrence_series_id) {
                (true, Some(series_id)) => {
                    match load_recurring_series_lineage_history(&state, series_id).await {
                        Ok(value) => value,
                        Err(resp) => return resp,
                    }
                }
                _ => Vec::new(),
            };

            // The team context shows visits of patients the caller cannot
            // open (no assignment): the client offers the patient card only
            // when the patient routes will admit the caller (QA D R-07).
            let can_open_patient = if auth.can(Capability::PatientsView) {
                match super::patients::has_patient_access(&state, &auth, patient_id).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            } else {
                false
            };

            let mut detail = build_appointment_detail_json(
                &auth,
                &a,
                appointment_id,
                patient_id,
                interpreter_id,
                recurring_scope_preview,
                recurring_lineage_history,
                can_edit,
            );
            detail["can_open_patient"] = serde_json::json!(can_open_patient);
            Json(detail).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, "get appointment");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn delete_appointment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::AppointmentsDelete) {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "begin appointment delete transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let current = match sqlx::query(
        r#"SELECT patient_id, owner_user_id, interpreter_id, order_id, title, date, status,
                  recurrence_series_id, recurrence_index,
                  (portal_released_at IS NOT NULL) AS portal_released
           FROM appointments
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "load appointment for delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let patient_id: Uuid = match current.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    let owner_user_id: Option<Uuid> = current.try_get("owner_user_id").unwrap_or_default();
    let interpreter_id: Option<Uuid> = current.try_get("interpreter_id").unwrap_or_default();
    let order_id: Option<Uuid> = current.try_get("order_id").unwrap_or_default();
    let title: String = current.try_get("title").unwrap_or_default();
    let date: chrono::NaiveDate = match current.try_get("date") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    let status: String = current.try_get("status").unwrap_or_default();
    let recurrence_series_id: Option<Uuid> =
        current.try_get("recurrence_series_id").unwrap_or_default();
    let recurrence_index: i32 = current.try_get("recurrence_index").unwrap_or_default();
    let portal_released: bool = current.try_get("portal_released").unwrap_or(false);

    match can_change_appointment(
        &state,
        &auth,
        apt_id,
        Some(patient_id),
        interpreter_id,
        owner_user_id,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    if matches!(status.as_str(), "in_progress" | "completed") {
        return err(
            StatusCode::CONFLICT,
            "In-progress or completed appointments cannot be deleted",
        );
    }
    // Deleting the appointment deletes its interpreter reports; a report that
    // waits for approval or was approved (and billed) is delivery evidence,
    // so such an appointment is cancelled instead.
    match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM interpreter_reports
               WHERE appointment_id = $1
                 AND approval_status IN ('pending', 'approved')
           )"#,
    )
    .bind(apt_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(false) => {}
        Ok(true) => {
            return err(
                StatusCode::CONFLICT,
                "An appointment with a submitted or approved interpreter report cannot be deleted; cancel it instead",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "check interpreter reports before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    }

    let replacement_series_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM appointments
           WHERE recurrence_series_id = $1
             AND id <> $1
           ORDER BY recurrence_index, date, id
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "select replacement appointment series root");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let recurrence_update_result = if let Some(replacement_id) = replacement_series_id {
        sqlx::query(
            r#"UPDATE appointments
               SET recurrence_series_id = CASE
                       WHEN recurrence_series_id = $1 THEN $2
                       ELSE recurrence_series_id
                   END,
                   recurrence_parent_series_id = CASE
                       WHEN recurrence_parent_series_id = $1 THEN $2
                       ELSE recurrence_parent_series_id
                   END,
                   recurrence_split_from_appointment_id = CASE
                       WHEN recurrence_split_from_appointment_id = $1 THEN NULL
                       ELSE recurrence_split_from_appointment_id
                   END
               WHERE recurrence_series_id = $1
                  OR recurrence_parent_series_id = $1
                  OR recurrence_split_from_appointment_id = $1"#,
        )
        .bind(apt_id)
        .bind(replacement_id)
        .execute(&mut *tx)
        .await
    } else {
        sqlx::query(
            r#"UPDATE appointments
               SET recurrence_series_id = CASE
                       WHEN recurrence_series_id = $1 THEN NULL
                       ELSE recurrence_series_id
                   END,
                   recurrence_parent_series_id = CASE
                       WHEN recurrence_parent_series_id = $1 THEN NULL
                       ELSE recurrence_parent_series_id
                   END,
                   recurrence_split_from_appointment_id = CASE
                       WHEN recurrence_split_from_appointment_id = $1 THEN NULL
                       ELSE recurrence_split_from_appointment_id
                   END
               WHERE recurrence_series_id = $1
                  OR recurrence_parent_series_id = $1
                  OR recurrence_split_from_appointment_id = $1"#,
        )
        .bind(apt_id)
        .execute(&mut *tx)
        .await
    };

    if let Err(error) = recurrence_update_result {
        tracing::error!(error = %error, appointment_id = %apt_id, "repair appointment recurrence links before delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete appointment",
        );
    }

    // Refuse to delete an appointment linked to an approved, delivered, or invoiced
    // order line; cancel it instead so billing reversal/credit-note safeguards apply.
    let has_active_or_invoiced_medical_line = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM order_leistungen ol
               WHERE ol.source_medical_appointment_id = $1
                 AND (
                     ol.status NOT IN ('planned', 'cancelled')
                     OR EXISTS (
                         SELECT 1
                         FROM invoice_order_line_allocations allocation
                         JOIN invoices i ON i.id = allocation.invoice_id
                         WHERE allocation.order_leistung_id = ol.id
                           AND i.status <> 'cancelled'
                     )
                     -- A line billed outside the estimate is linked only in
                     -- the invoice's own lines.
                     OR EXISTS (
                         SELECT 1
                         FROM invoices i
                         WHERE i.status <> 'cancelled'
                           AND i.line_items @> jsonb_build_array(
                               jsonb_build_object('source_order_leistung_id', ol.id::text)
                           )
                     )
                 )
           )"#,
    )
    .bind(apt_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "check active order lines before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    if has_active_or_invoiced_medical_line {
        return err(
            StatusCode::CONFLICT,
            "An appointment linked to a delivered, approved, or invoiced order service cannot be deleted; cancel it instead",
        );
    }

    if let Err(resp) = cancel_planned_medical_lines_for_cancelled_appointments_in_tx(
        &mut tx,
        &[apt_id],
        auth.user_id,
    )
    .await
    {
        return resp;
    }

    let closed_artifacts =
        match close_terminal_appointment_artifacts_in_tx(&mut tx, &[apt_id], auth.user_id).await {
            Ok(artifacts) => artifacts,
            Err(resp) => return resp,
        };

    let detached_documents = match sqlx::query(
        "UPDATE documents SET appointment_id = NULL WHERE appointment_id = $1",
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach documents before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let detached_tasks = match sqlx::query(
        "UPDATE tasks SET appointment_id = NULL WHERE appointment_id = $1",
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach tasks before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    let detached_billing_rows = match sqlx::query(
        "UPDATE order_leistungen SET source_medical_appointment_id = NULL WHERE source_medical_appointment_id = $1",
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach billing rows before appointment delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete appointment");
        }
    };

    if let Err(error) = sqlx::query(
        r#"DELETE FROM interpreter_report_invoiced_line_consumptions
           WHERE report_id IN (
               SELECT id FROM interpreter_reports WHERE appointment_id = $1
           )"#,
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, appointment_id = %apt_id, "clear interpreter invoiced consumptions before appointment delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete appointment",
        );
    }

    let detached_interpreter_billing_rows = match sqlx::query(
        r#"UPDATE order_leistungen
           SET source_interpreter_report_id = NULL
           WHERE source_interpreter_report_id IN (
               SELECT id
               FROM interpreter_reports
               WHERE appointment_id = $1
           )"#,
    )
    .bind(apt_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach interpreter billing rows before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    // Refuse to delete an appointment that has billed or settled concierge
    // services attached, and preserve order_id + flag active partner bookings
    // for concierge decision when detaching remaining services.
    let has_billed_concierge_service = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM concierge_services
               WHERE appointment_id = $1
                 AND billing_status IN ('billed', 'settled')
           )"#,
    )
    .bind(apt_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "check billed concierge services before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    if has_billed_concierge_service {
        return err(
            StatusCode::CONFLICT,
            "Cannot delete an appointment linked to a billed or settled concierge service",
        );
    }

    let flagged_concierge_services = match sqlx::query(
        r#"UPDATE concierge_services
           SET appointment_id = NULL,
               order_id = COALESCE(order_id, $2),
               booking_decision_required_at = CASE
                   WHEN status IN ('booked', 'confirmed', 'in_service')
                     THEN COALESCE(booking_decision_required_at, now())
                   ELSE booking_decision_required_at
               END,
               updated_at = now()
           WHERE appointment_id = $1
           RETURNING id, patient_id, title, assigned_concierge_id,
                     (status IN ('booked', 'confirmed', 'in_service')) AS needs_decision"#,
    )
    .bind(apt_id)
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "detach concierge services before appointment delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };
    let detached_concierge_services = flagged_concierge_services.len() as u64;
    let mut booking_decision_notifications = Vec::new();
    for svc in &flagged_concierge_services {
        if svc.try_get::<bool, _>("needs_decision").unwrap_or(false)
            && let Some(concierge_id) = svc
                .try_get::<Option<Uuid>, _>("assigned_concierge_id")
                .unwrap_or_default()
        {
            let svc_id: Uuid = svc.try_get("id").unwrap_or_default();
            let svc_title: String = svc.try_get("title").unwrap_or_default();
            if let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   VALUES ($1, 'concierge_booking_decision', $2, $3, 'concierge_service', $4)
                   RETURNING id"#,
            )
            .bind(concierge_id)
            .bind(format!("Booking decision needed: {svc_title}"))
            .bind(format!(
                "The linked appointment \"{title}\" was deleted. Confirm whether partner booking \"{svc_title}\" should remain or be cancelled."
            ))
            .bind(svc_id)
            .fetch_one(&mut *tx)
            .await
            {
                booking_decision_notifications.push(
                    crate::services::concierge_service_tasks::PendingBookingDecisionNotification {
                        id: notification_id,
                        user_id: concierge_id,
                        service_id: svc_id,
                    },
                );
            }
        }
    }

    // A booked interpreter learns that the visit is gone (a cancelled one was
    // announced when it was cancelled). The notification has no link.
    let mut booking_notifications = if status == "cancelled" {
        Vec::new()
    } else {
        let targets = match load_booked_interpreter_targets_in_tx(&mut tx, &[apt_id]).await {
            Ok(targets) => targets
                .into_iter()
                .map(|mut target| {
                    target.extra = serde_json::json!({ "deleted": true });
                    target
                })
                .collect::<Vec<_>>(),
            Err(error) => {
                tracing::error!(error = %error, appointment_id = %apt_id, "load booked interpreter before appointment delete");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete appointment",
                );
            }
        };
        match insert_interpreter_booking_notifications(
            &mut tx,
            InterpreterBookingNotice::AppointmentCancelled,
            &targets,
            auth.user_id,
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, appointment_id = %apt_id, "notify interpreter before appointment delete");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete appointment",
                );
            }
        }
    };
    // The patient learns that a visit shown in the portal is gone (a
    // cancelled one was announced when it was cancelled); no link either.
    if status != "cancelled" {
        match insert_patient_appointment_notifications(
            &mut tx,
            PatientAppointmentNotice::Cancelled,
            &[PatientAppointmentChange::new(apt_id)],
            auth.user_id,
            false,
        )
        .await
        {
            Ok(value) => booking_notifications.extend(value),
            Err(error) => {
                tracing::error!(error = %error, appointment_id = %apt_id, "notify patient before appointment delete");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete appointment",
                );
            }
        }
    }

    let deleted = match sqlx::query("DELETE FROM appointments WHERE id = $1")
        .bind(apt_id)
        .execute(&mut *tx)
        .await
    {
        Ok(result) => result.rows_affected(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %apt_id, "delete appointment");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete appointment",
            );
        }
    };

    if deleted != 1 {
        return err(StatusCode::NOT_FOUND, "Appointment not found");
    }

    if let Some(surviving_series_id) = replacement_series_id
        .or_else(|| recurrence_series_id.filter(|series_id| *series_id != apt_id))
        && let Err(resp) = recompute_appointment_series_metadata(&mut tx, surviving_series_id).await
    {
        return resp;
    }

    if let Some(interpreter_id) = interpreter_id
        && let Err(error) = booking_links::end_unbooked_in_tx(
            &mut tx,
            &[(patient_id, interpreter_id)],
            Some(auth.user_id),
            "delete_appointment",
        )
        .await
    {
        tracing::error!(error = %error, appointment_id = %apt_id, "end interpreter patient link after appointment delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete appointment",
        );
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, appointment_id = %apt_id, "commit appointment delete transaction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete appointment",
        );
    }
    closed_artifacts
        .publish(&state, auth.user_id, "appointment_deleted")
        .await;
    publish_appointment_notifications(&state, &booking_notifications).await;
    crate::services::concierge_service_tasks::publish_booking_decision_notifications(
        &state,
        &booking_decision_notifications,
    )
    .await;

    state.audit_sender.try_send(audit::domain_event(
        "delete_appointment",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "patient_id": patient_id,
            "title": title,
            "date": date,
            "status": status,
            "recurrence_series_id": recurrence_series_id,
            "recurrence_index": recurrence_index,
            "replacement_series_id": replacement_series_id,
            "detached_documents": detached_documents,
            "detached_tasks": detached_tasks,
            "detached_billing_rows": detached_billing_rows,
            "detached_interpreter_billing_rows": detached_interpreter_billing_rows,
            "detached_concierge_services": detached_concierge_services,
        }),
    ));

    crate::realtime::publish_deleted_appointment_event(
        &state,
        Some(auth.user_id),
        apt_id,
        patient_id,
        owner_user_id,
        interpreter_id,
        serde_json::json!({
            "appointment_id": apt_id,
            "replacement_series_id": replacement_series_id,
            "portal_released": portal_released,
            "owner_user_id": owner_user_id,
            "interpreter_id": interpreter_id,
        }),
    )
    .await;

    Json(serde_json::json!({
        "ok": true,
        "id": apt_id,
        "replacement_series_id": replacement_series_id,
    }))
    .into_response()
}

async fn update_appointment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(mut body): Json<UpdateAppointment>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsEdit) {
        return e;
    }

    let current = match sqlx::query(
        r#"SELECT patient_id, appointment_type, care_path_kind, status, checklist_phase, provider_id, doctor_id, owner_user_id,
                  interpreter_id, interpreter_needed, interpreter_response, title, date, end_date, time_start, time_end,
                  all_day, location, order_id, followup_milestone, category, notes, recurrence_series_id, recurrence_index,
                  recurrence_frequency, recurrence_interval, recurrence_count, recurrence_until,
                  recurrence_end_mode, updated_at
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(apt_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load appointment for update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let patient_id: Uuid = match current.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let current_type: String = current
        .try_get("appointment_type")
        .unwrap_or_else(|_| String::new());
    // The stored mark: NULL while the order's planning decides.
    let current_interpreter_needed: Option<bool> = current
        .try_get::<Option<bool>, _>("interpreter_needed")
        .unwrap_or_default();
    let current_care_path_kind: String = current
        .try_get("care_path_kind")
        .unwrap_or_else(|_| "regular".to_string());
    let current_status: String = current.try_get("status").unwrap_or_else(|_| String::new());
    let current_checklist_phase: String = current
        .try_get("checklist_phase")
        .unwrap_or_else(|_| "preparation".to_string());
    let current_provider_id: Option<Uuid> = current.try_get("provider_id").unwrap_or_default();
    let current_doctor_id: Option<Uuid> = current.try_get("doctor_id").unwrap_or_default();
    let current_owner_user_id: Option<Uuid> = current.try_get("owner_user_id").unwrap_or_default();
    let current_interpreter_id: Option<Uuid> =
        current.try_get("interpreter_id").unwrap_or_default();

    // Authorize before validating order links or recurrence fields so callers
    // without change access cannot probe arbitrary order IDs or billing links.
    match can_change_appointment(
        &state,
        &auth,
        apt_id,
        Some(patient_id),
        current_interpreter_id,
        current_owner_user_id,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if is_blocked_slot(&auth, &current_type) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let current_interpreter_response: Option<String> =
        current.try_get("interpreter_response").unwrap_or_default();
    let current_title: String = current.try_get("title").unwrap_or_else(|_| String::new());
    let current_date: chrono::NaiveDate = match current.try_get("date") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let current_end_date: Option<chrono::NaiveDate> =
        current.try_get("end_date").unwrap_or_default();
    let current_time_start: Option<chrono::NaiveTime> =
        current.try_get("time_start").unwrap_or_default();
    let current_time_end: Option<chrono::NaiveTime> =
        current.try_get("time_end").unwrap_or_default();
    let current_location: Option<String> = current.try_get("location").unwrap_or_default();
    let current_order_id: Option<Uuid> = current.try_get("order_id").unwrap_or_default();
    let current_followup_milestone: Option<String> =
        current.try_get("followup_milestone").unwrap_or_default();
    let followup_milestone = match body.followup_milestone.clone() {
        Some(value) => value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()),
        None => current_followup_milestone,
    };
    if followup_milestone
        .as_deref()
        .is_some_and(|v| !is_valid_followup_milestone(v))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid followup_milestone",
        );
    }
    let order_id = body.order_id.unwrap_or(current_order_id);
    if order_id != current_order_id {
        if let Some(next_order_id) = order_id
            && let Err(resp) =
                ensure_appointment_order_link_allowed(&state, &auth, patient_id, next_order_id)
                    .await
        {
            return resp;
        }
        if current_order_id.is_some() {
            let has_old_order_links = match sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1 FROM external_invoice_appointments WHERE appointment_id = $1
                   ) OR EXISTS(
                       SELECT 1 FROM order_leistungen
                       WHERE source_medical_appointment_id = $1
                         AND status <> 'cancelled'
                   ) OR EXISTS(
                       SELECT 1 FROM interpreter_reports
                       WHERE appointment_id = $1
                         AND approval_status IN ('pending', 'approved')
                         AND billing_reversed_at IS NULL
                   )"#,
            )
            .bind(apt_id)
            .fetch_one(&state.db)
            .await
            {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(error = %error, appointment_id = %apt_id, "check old order links before changing appointment order_id");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate appointment order change",
                    );
                }
            };
            if has_old_order_links {
                return err(
                    StatusCode::CONFLICT,
                    "Cannot change order while the appointment is linked to clinic invoices, active order services, or active interpreter reports",
                );
            }
        }
    }
    let current_category: Option<String> = current.try_get("category").unwrap_or_default();
    let current_notes: Option<String> = current.try_get("notes").unwrap_or_default();
    let current_recurrence_series_id: Option<Uuid> =
        current.try_get("recurrence_series_id").unwrap_or_default();
    let current_recurrence_index: i32 = current.try_get("recurrence_index").unwrap_or(0);
    let current_recurrence_frequency: Option<String> =
        current.try_get("recurrence_frequency").unwrap_or_default();
    let current_recurrence_interval: Option<i32> =
        current.try_get("recurrence_interval").unwrap_or_default();
    let current_recurrence_count: Option<i32> =
        current.try_get("recurrence_count").unwrap_or_default();
    let current_recurrence_until: Option<chrono::NaiveDate> =
        current.try_get("recurrence_until").unwrap_or_default();
    let current_recurrence_end_mode: Option<String> =
        current.try_get("recurrence_end_mode").unwrap_or_default();
    let current_updated_at: chrono::DateTime<chrono::Utc> = match current.try_get("updated_at") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let recurrence_fields_supplied = body.recurrence_frequency.is_some()
        || body.recurrence_interval.is_some()
        || body.recurrence_count.is_some()
        || body.recurrence_until.is_some();
    let recurrence_scope = match parse_appointment_recurrence_scope(
        body.recurrence_scope.as_deref(),
        current_recurrence_series_id,
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if recurrence_fields_supplied && current_recurrence_series_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence fields can only be updated for recurring appointments",
        );
    }
    if recurrence_fields_supplied && recurrence_scope == AppointmentRecurrenceScope::Single {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recurrence rule updates require following or series scope",
        );
    }

    let appointment_type = match body.appointment_type.clone() {
        Some(value) => value.trim().to_lowercase().replace('-', "_"),
        None => current_type.clone(),
    };
    if !is_valid_appointment_type(&appointment_type) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid appointment_type");
    }
    if appointment_type == "medical"
        && body.provider_id.is_none()
        && !body.skip_medical_provider_binding.unwrap_or(false)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medical appointments require a provider or explicit provider binding opt-out",
        );
    }
    if appointment_type != current_type
        && !(auth.role.has_full_access() || auth.role == Role::PatientManager)
    {
        return err(
            StatusCode::FORBIDDEN,
            "Only CEO, IT admin or patient manager can change appointment type",
        );
    }

    let checklist_phase = match body.checklist_phase.clone() {
        Some(value) => value.trim().to_lowercase().replace('-', "_"),
        None => current_checklist_phase.clone(),
    };
    if !is_valid_checklist_phase(&checklist_phase) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid checklist_phase");
    }
    if checklist_phase != current_checklist_phase
        && !(auth.role.has_full_access()
            || matches!(auth.role, Role::PatientManager | Role::Concierge))
    {
        return err(
            StatusCode::FORBIDDEN,
            "Only CEO, IT admin, patient manager or concierge can change checklist phase",
        );
    }

    if auth.role == Role::Concierge
        && !matches!(appointment_type.as_str(), "non_medical" | "internal")
    {
        return coded_err(
            StatusCode::FORBIDDEN,
            CONCIERGE_APPOINTMENT_TYPE_FORBIDDEN_CODE,
            "Concierge can only reschedule non-medical or internal appointments",
        );
    }
    let care_path_kind = match body.care_path_kind.clone() {
        Some(value) => normalize_care_path_kind_input(Some(value)),
        None => current_care_path_kind.clone(),
    };
    if let Err(message) =
        validate_care_path_kind_for_appointment_type(&appointment_type, &care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    if matches!(current_status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Completed or cancelled appointments cannot be rescheduled",
        );
    }

    let title = body.title.trim().to_string();
    if title.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "title is required");
    }

    if let Err(resp) = validate_provider_doctor_context(
        &state,
        body.provider_id,
        body.doctor_id,
        &appointment_type,
    )
    .await
    {
        return resp;
    }
    if body.provider_id != current_provider_id
        && let Err(resp) = ensure_provider_accepts_new_work(&state, body.provider_id).await
    {
        return resp;
    }
    let requested_additional_doctors = if appointment_type != "medical" {
        if body
            .additional_doctors
            .as_deref()
            .is_some_and(|list| !list.is_empty())
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Additional doctors are only allowed for medical appointments",
            );
        }
        Some(Vec::new())
    } else {
        match normalize_additional_doctors(
            &appointment_type,
            body.doctor_id,
            body.additional_doctors.as_deref(),
        ) {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    };
    if let Some(ref next_additional) = requested_additional_doctors
        && !next_additional.is_empty()
    {
        let mut existing_provider_ids: HashSet<Uuid> = match sqlx::query_scalar(
            "SELECT DISTINCT provider_id FROM appointment_doctor_participants WHERE appointment_id = $1",
        )
        .bind(apt_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(ids) => ids.into_iter().collect(),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "load existing appointment participant providers");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Some(provider_id) = current_provider_id {
            existing_provider_ids.insert(provider_id);
        }
        if let Err(resp) =
            validate_additional_doctors(&state, next_additional, &existing_provider_ids).await
        {
            return resp;
        }
    }

    if auth.role == Role::Concierge {
        if body.interpreter_id.is_some() && body.interpreter_id != current_interpreter_id {
            return err(
                StatusCode::FORBIDDEN,
                "Concierge cannot assign interpreters during rescheduling",
            );
        }
        // The concierge reschedules without touching the interpreter booking:
        // the edit form resends the booked interpreter, and leaving it out
        // keeps the booking instead of removing it.
        body.interpreter_id = current_interpreter_id;
    }
    if let Some(interpreter_id) = body.interpreter_id
        && body.interpreter_id != current_interpreter_id
    {
        match load_active_interpreter_role(&state, &auth, interpreter_id).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "interpreter_id must reference an active interpreter or teamlead interpreter",
                );
            }
            Err(resp) => return resp,
        }
    }

    let owner_user_id = resolve_owner_user_id_for_write(&auth, body.owner_user_id);
    if let Some(owner_user_id) = owner_user_id
        && Some(owner_user_id) != current_owner_user_id
    {
        match load_active_appointment_owner_role(&state, owner_user_id).await {
            Ok(Some(owner_role)) => {
                if let Err(resp) =
                    validate_owner_assignment_rules(&auth, owner_user_id, &owner_role)
                {
                    return resp;
                }
            }
            Ok(None) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, APPOINTMENT_OWNER_REFUSED);
            }
            Err(resp) => return resp,
        }
    }

    let date = match chrono::NaiveDate::parse_from_str(&body.date, "%Y-%m-%d") {
        Ok(d) => d,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid date (YYYY-MM-DD)",
            );
        }
    };

    let time_start = match parse_optional_time(body.time_start.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let time_end = match parse_optional_time(body.time_end.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let end_date = match body.end_date.as_ref() {
        Some(value) => match parse_optional_end_date(value.as_deref(), date) {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        },
        // A move that does not name the end (a drag in the calendar) keeps
        // the visit's length in days.
        None => current_end_date.and_then(|current_end| {
            date.checked_add_signed(current_end.signed_duration_since(current_date))
        }),
    };
    if let Err(message) = validate_appointment_time_range(time_start, time_end, end_date) {
        return appointment_time_range_refusal(message);
    }
    if end_date.is_some()
        && (current_recurrence_series_id.is_some()
            || recurrence_scope != AppointmentRecurrenceScope::Single)
    {
        return multi_day_recurrence_refused();
    }
    // A visit given times is never all-day (a drag into the time grid sends
    // times without the mark); one without times keeps its mark unless the
    // request names it.
    let all_day = if time_start.is_some() || time_end.is_some() {
        if body.all_day == Some(true) {
            return all_day_with_times_refused();
        }
        false
    } else {
        body.all_day
            .unwrap_or_else(|| current.try_get::<bool, _>("all_day").unwrap_or(false))
    };
    if all_day
        && (current_recurrence_series_id.is_some()
            || recurrence_scope != AppointmentRecurrenceScope::Single)
    {
        return all_day_recurrence_refused();
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if recurrence_scope != AppointmentRecurrenceScope::Single {
        let Some(series_id) = current_recurrence_series_id else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Appointment is not recurring",
            );
        };
        if let Err(resp) = acquire_appointment_series_lock(&mut tx, series_id).await {
            return resp;
        }
    }
    let locked_current = match sqlx::query(
        "SELECT status, recurrence_series_id, updated_at FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let locked_status: String = locked_current.try_get("status").unwrap_or_default();
    let locked_recurrence_series_id: Option<Uuid> = locked_current
        .try_get("recurrence_series_id")
        .unwrap_or_default();
    let locked_updated_at: chrono::DateTime<chrono::Utc> =
        match locked_current.try_get("updated_at") {
            Ok(value) => value,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
        };
    if locked_updated_at != current_updated_at
        || locked_status != current_status
        || locked_recurrence_series_id != current_recurrence_series_id
    {
        return err(
            StatusCode::CONFLICT,
            "Appointment changed while it was being edited; reload and retry",
        );
    }
    if matches!(locked_status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Completed or cancelled appointments cannot be rescheduled",
        );
    }
    if recurrence_scope != AppointmentRecurrenceScope::Single
        && let Err(resp) = defer_appointment_schedule_constraints(&mut tx).await
    {
        return resp;
    }
    let location = match body.location.clone() {
        Some(value) => normalize_optional_text(value),
        None => current_location.clone(),
    };
    let category = match body.category.clone() {
        Some(value) => normalize_optional_text(value),
        None => current_category.clone(),
    };
    let notes = match body.notes.clone() {
        Some(value) => normalize_optional_text(value),
        None => current_notes.clone(),
    };
    let shift_days = date.signed_duration_since(current_date).num_days();
    let mut effective_series_id = current_recurrence_series_id;
    let split_performed = if recurrence_scope == AppointmentRecurrenceScope::Following {
        match current_recurrence_series_id {
            Some(series_id) => match split_appointment_series_from_occurrence(
                &mut tx,
                series_id,
                apt_id,
                current_recurrence_index,
            )
            .await
            {
                Ok(Some(new_series_id)) => {
                    effective_series_id = Some(new_series_id);
                    true
                }
                Ok(None) => false,
                Err(resp) => return resp,
            },
            None => false,
        }
    } else {
        false
    };
    let targets = if recurrence_scope != AppointmentRecurrenceScope::Single {
        let series_id = match effective_series_id {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Series scope is only available for recurring appointments",
                );
            }
        };
        let rows = match sqlx::query(
            r#"SELECT id, patient_id, recurrence_index, provider_id, doctor_id,
                      interpreter_id, interpreter_response, title, date, end_date, time_start, time_end,
                      location
               FROM appointments
               WHERE recurrence_series_id = $1
                 AND status NOT IN ('completed', 'cancelled')
               ORDER BY date, recurrence_index, created_at"#,
        )
        .bind(series_id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, series_id = %series_id, "load appointment series for update");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if rows.is_empty() {
            return err(
                StatusCode::CONFLICT,
                "No active appointments remain in this series",
            );
        }
        let mut parsed = Vec::with_capacity(rows.len());
        for row in rows {
            let id: Uuid = match row.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let target_patient_id: Uuid = match row.try_get("patient_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let row_date: chrono::NaiveDate = match row.try_get("date") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            parsed.push(AppointmentUpdateTarget {
                id,
                patient_id: target_patient_id,
                provider_id: row.try_get("provider_id").unwrap_or_default(),
                doctor_id: row.try_get("doctor_id").unwrap_or_default(),
                interpreter_id: row.try_get("interpreter_id").unwrap_or_default(),
                interpreter_response: row.try_get("interpreter_response").unwrap_or_default(),
                date: row_date,
                end_date: row.try_get("end_date").unwrap_or_default(),
                time_start: row.try_get("time_start").unwrap_or_default(),
                time_end: row.try_get("time_end").unwrap_or_default(),
                location: row.try_get("location").unwrap_or_default(),
            });
        }
        parsed
    } else {
        vec![AppointmentUpdateTarget {
            id: apt_id,
            patient_id,
            provider_id: current_provider_id,
            doctor_id: current_doctor_id,
            interpreter_id: current_interpreter_id,
            interpreter_response: current_interpreter_response.clone(),
            date: current_date,
            end_date: current_end_date,
            time_start: current_time_start,
            time_end: current_time_end,
            location: current_location.clone(),
        }]
    };
    let terminal_occurrence_count = if recurrence_scope != AppointmentRecurrenceScope::Single {
        let series_id = match effective_series_id {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Appointment is not recurring",
                );
            }
        };
        match sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)::bigint
               FROM appointments
               WHERE recurrence_series_id = $1
                 AND status IN ('completed', 'cancelled')"#,
        )
        .bind(series_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(value) => value as usize,
            Err(e) => {
                tracing::error!(error = %e, series_id = %series_id, "count terminal recurring appointments");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        0
    };
    let recurrence_anchor_date = if recurrence_scope == AppointmentRecurrenceScope::Series {
        match targets.first().and_then(|target| {
            target
                .date
                .checked_add_signed(chrono::Duration::days(shift_days))
        }) {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Failed to calculate recurring appointment dates",
                );
            }
        }
    } else {
        date
    };
    let explicit_recurrence_end_supplied =
        body.recurrence_count.is_some() || body.recurrence_until.is_some();
    let (requested_recurrence_count, requested_recurrence_until) =
        if explicit_recurrence_end_supplied {
            (
                body.recurrence_count.unwrap_or(None),
                body.recurrence_until.clone().unwrap_or(None),
            )
        } else {
            match current_recurrence_end_mode.as_deref() {
                Some("until") => (
                    None,
                    current_recurrence_until.map(|value| value.to_string()),
                ),
                _ => (current_recurrence_count, None),
            }
        };
    let recurrence_rule =
        if recurrence_scope != AppointmentRecurrenceScope::Single && recurrence_fields_supplied {
            match parse_recurrence_from_fields(
                body.recurrence_frequency
                    .as_deref()
                    .or(current_recurrence_frequency.as_deref()),
                body.recurrence_interval.or(current_recurrence_interval),
                requested_recurrence_count,
                requested_recurrence_until.as_deref(),
                recurrence_anchor_date,
            ) {
                Ok(Some(value)) => Some(value),
                Ok(None) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "recurrence rule updates require recurring settings",
                    );
                }
                Err(resp) => return resp,
            }
        } else {
            None
        };
    let recurrence_dates = if let Some(ref recurrence) = recurrence_rule {
        if let Some(total_count) = recurrence.count {
            let desired_active_count =
                (total_count as usize).saturating_sub(terminal_occurrence_count);
            if desired_active_count == 0 {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "recurrence_count must include at least one non-terminal occurrence",
                );
            }
            if desired_active_count == 1 {
                vec![recurrence_anchor_date]
            } else {
                let mut active_rule = recurrence.clone();
                active_rule.count = Some(desired_active_count as i32);
                active_rule.until = None;
                match build_recurrence_dates(recurrence_anchor_date, Some(&active_rule)) {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
        } else {
            match build_recurrence_dates(recurrence_anchor_date, Some(recurrence)) {
                Ok(value) => value,
                Err(resp) => return resp,
            }
        }
    } else {
        Vec::new()
    };
    let resolved_recurrence_frequency = recurrence_rule
        .as_ref()
        .map(|value| value.frequency.as_str())
        .or(current_recurrence_frequency.as_deref());
    let resolved_recurrence_interval = recurrence_rule
        .as_ref()
        .map(|value| value.interval)
        .or(current_recurrence_interval);
    let resolved_recurrence_count = if let Some(ref recurrence) = recurrence_rule {
        recurrence.count
    } else {
        current_recurrence_count
    };
    let resolved_recurrence_until_date = if let Some(ref recurrence) = recurrence_rule {
        recurrence.until
    } else {
        current_recurrence_until
    };
    let resolved_recurrence_end_mode = recurrence_rule
        .as_ref()
        .map(|value| value.end_mode.as_str())
        .or(current_recurrence_end_mode.as_deref());

    let keep_count = if recurrence_dates.is_empty() {
        targets.len()
    } else {
        recurrence_dates.len().min(targets.len())
    };
    let mut booked_pairs: Vec<booking_links::BookingPair> = Vec::new();
    let mut updated_targets = Vec::new();
    let mut created_targets = Vec::new();
    let mut cancelled_target_ids = Vec::new();
    let mut rescheduled_target_ids = Vec::new();
    let mut archived_series_id = None;
    // Interpreter notifications (owner decision 2026-09-28), written after the
    // changes in this transaction and published after commit.
    let mut notifications = Vec::new();
    let mut booked_notices: Vec<BookingNoticeTarget> = Vec::new();
    let mut unbooked_notices: Vec<BookingNoticeTarget> = Vec::new();
    let mut rescheduled_notices: Vec<BookingNoticeTarget> = Vec::new();
    let target_ids: Vec<Uuid> = targets.iter().map(|target| target.id).collect();
    let existing_additional_by_target =
        match load_appointments_additional_doctors_in_tx(&mut tx, &target_ids).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let mut current_additional_doctors_changed = false;
    let mut effective_additional_by_target: HashMap<Uuid, Vec<AdditionalAppointmentDoctorInput>> =
        HashMap::with_capacity(targets.len());
    // Visits the patient saw in the portal before this save. A move of one of
    // them is announced to the patient; a visit that the portal shows only
    // after this save (taken out of its order, or new in the series) is
    // announced as a new one.
    let portal_visible_before: HashSet<Uuid> = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM appointments
           WHERE id = ANY($1)
             AND appointment_type <> 'internal'
             AND portal_released_at IS NOT NULL"#,
    )
    .bind(&target_ids)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows.into_iter().collect(),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load portal-visible appointment targets");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let mut patient_moved: Vec<PatientAppointmentChange> = Vec::new();
    let mut patient_added: Vec<PatientAppointmentChange> = Vec::new();
    // Completed appointments cannot be rescheduled at all. One with a
    // submitted or approved interpreter report counts as delivered too; moving
    // it to a day that has not come yet would undo the report date rule.
    let reported_target_ids: std::collections::HashSet<Uuid> = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT DISTINCT report.appointment_id
           FROM interpreter_reports report
           WHERE report.appointment_id = ANY($1)
             AND report.approval_status IN ('pending', 'approved')"#,
    )
    .bind(&target_ids)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows.into_iter().collect(),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load reported appointment targets");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let today = berlin_today();
    for (index, target) in targets.iter().take(keep_count).enumerate() {
        let target_date = if let Some(value) = recurrence_dates.get(index).copied() {
            value
        } else if recurrence_scope != AppointmentRecurrenceScope::Single {
            match target
                .date
                .checked_add_signed(chrono::Duration::days(shift_days))
            {
                Some(value) => value,
                None => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Failed to calculate recurring appointment dates",
                    );
                }
            }
        } else {
            date
        };
        // The report rule counts from the visit's last day.
        if (target_date != target.date || end_date != target.end_date)
            && reported_target_ids.contains(&target.id)
            && completion_precedes_appointment_date(
                appointment_last_day(target_date, end_date),
                today,
            )
        {
            return err_with_details(
                StatusCode::UNPROCESSABLE_ENTITY,
                "An appointment with an interpreter report cannot be moved to a future date",
                serde_json::json!({
                    "code": APPOINTMENT_REPORTED_FUTURE_DATE_CODE,
                    "appointment_id": target.id,
                    "appointment_date": appointment_last_day(target_date, end_date),
                    "today": today,
                }),
            );
        }
        let target_existing_additional = existing_additional_by_target
            .get(&target.id)
            .cloned()
            .unwrap_or_default();
        let target_next_additional: Vec<AdditionalAppointmentDoctorInput> =
            match &requested_additional_doctors {
                Some(list) => list.clone(),
                None => target_existing_additional
                    .iter()
                    .filter(|item| Some(item.doctor_id) != body.doctor_id)
                    .cloned()
                    .collect(),
            };
        let additional_doctors_changed = target_existing_additional != target_next_additional;
        if target.id == apt_id {
            current_additional_doctors_changed = additional_doctors_changed;
        }
        let target_doctor_ids =
            collect_appointment_doctor_ids(body.doctor_id, &target_next_additional);
        let schedule_changed = target.provider_id != body.provider_id
            || target.doctor_id != body.doctor_id
            || additional_doctors_changed
            || target.date != target_date
            || target.end_date != end_date
            || target.time_start != time_start
            || target.time_end != time_end
            || target.location != location
            || recurrence_rule.is_some();
        let interpreter_changed = target.interpreter_id != body.interpreter_id;
        if interpreter_changed && target.interpreter_id.is_some() {
            match sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1 FROM interpreter_reports r
                       WHERE r.appointment_id = $1
                         AND r.approval_status = 'approved'
                         AND r.billing_reversed_at IS NULL
                   )"#,
            )
            .bind(target.id)
            .fetch_one(&mut *tx)
            .await
            {
                Ok(false) => {}
                Ok(true) => {
                    return err(
                        StatusCode::CONFLICT,
                        "An approved interpreter report already exists for this appointment; reverse its billing before changing the interpreter",
                    );
                }
                Err(e) => {
                    tracing::error!(error = %e, appointment_id = %target.id, "check approved interpreter reports before changing interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        let reported = reported_target_ids.contains(&target.id);
        let interpreter_response = match body.interpreter_id {
            // A submitted or approved report already shows that the booked
            // interpreter took the visit; moving it does not ask again.
            Some(_) if !interpreter_changed && reported => target.interpreter_response.as_deref(),
            // An interpreter who already declined stays declined when the visit
            // schedule/location is edited without changing the interpreter.
            Some(_)
                if !interpreter_changed
                    && target.interpreter_response.as_deref() == Some("declined") =>
            {
                Some("declined")
            }
            Some(id) if interpreter_changed || schedule_changed => {
                initial_interpreter_response(&auth, Some(id))
            }
            Some(_) => target.interpreter_response.as_deref(),
            None => None,
        };
        // A booking that stays declined does not hold the interpreter's slot.
        let overlap_interpreter_id = if interpreter_response == Some("declined") {
            None
        } else {
            body.interpreter_id
        };

        if let Err(resp) = acquire_appointment_schedule_locks(
            &mut tx,
            target.patient_id,
            body.interpreter_id,
            &target_doctor_ids,
            target_date,
            end_date,
        )
        .await
        {
            return resp;
        }
        if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
            &mut tx,
            &auth,
            target.patient_id,
            overlap_interpreter_id,
            &target_doctor_ids,
            target_date,
            end_date,
            time_start,
            time_end,
            &target_ids,
            all_day,
        )
        .await
        {
            return resp;
        }

        match sqlx::query(
            r#"UPDATE appointments
               SET provider_id = $2,
                   doctor_id = $3,
                   owner_user_id = $4,
                   interpreter_id = $5,
                   title = $6,
                   date = $7,
                   time_start = $8,
                   time_end = $9,
                   location = $10,
                   interpreter_response = $11,
                   interpreter_response_comment = CASE
                       WHEN $11::text IS DISTINCT FROM interpreter_response THEN NULL
                       ELSE interpreter_response_comment
                   END,
                   care_path_kind = $12,
                   recurrence_frequency = $13,
                   recurrence_interval = $14,
                   recurrence_count = $15,
                   recurrence_until = $16,
                   recurrence_end_mode = $17,
                   appointment_type = $18,
                   checklist_phase = $19,
                   category = $20,
                   notes = $21,
                   order_id = $22,
                   followup_milestone = $23,
                   end_date = $24,
                   all_day = $26,
                   -- «Подтверждён» means the clinic confirmed this slot: a
                   -- visit moved to another day, time, clinic or doctor is
                   -- planned again (owner rule, QA 2026-11-30 D-6).
                   status = CASE
                       WHEN $25 AND status = 'confirmed' THEN 'planned'
                       ELSE status
                   END,
                   -- Out of an order (or internal) there is no plan to
                   -- release: an unreleased visit becomes visible as any other.
                   portal_released_at = CASE
                       WHEN portal_released_at IS NULL
                            AND ($22::uuid IS NULL OR $18 = 'internal') THEN now()
                       ELSE portal_released_at
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(target.id)
        .bind(body.provider_id)
        .bind(body.doctor_id)
        .bind(owner_user_id)
        .bind(body.interpreter_id)
        .bind(&title)
        .bind(target_date)
        .bind(time_start)
        .bind(time_end)
        .bind(&location)
        .bind(interpreter_response)
        .bind(&care_path_kind)
        .bind(resolved_recurrence_frequency)
        .bind(resolved_recurrence_interval)
        .bind(resolved_recurrence_count)
        .bind(resolved_recurrence_until_date)
        .bind(resolved_recurrence_end_mode)
        .bind(&appointment_type)
        .bind(&checklist_phase)
        .bind(&category)
        .bind(&notes)
        .bind(order_id)
        .bind(&followup_milestone)
        .bind(end_date)
        .bind(
            target.date != target_date
                || target.end_date != end_date
                || target.time_start != time_start
                || target.time_end != time_end
                || target.provider_id != body.provider_id
                || target.doctor_id != body.doctor_id
                || additional_doctors_changed,
        )
        .bind(all_day)
        .execute(&mut *tx)
        .await
        {
            Ok(result) if result.rows_affected() > 0 => {}
            Ok(_) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
            Err(e) => {
                if let Some(resp) = appointment_write_error_response(&e) {
                    return resp;
                }
                tracing::error!(error = %e, appointment_id = %target.id, "update appointment");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
        if (requested_additional_doctors.is_some() || additional_doctors_changed)
            && let Err(resp) = replace_appointment_additional_doctors_in_tx(
                &mut tx,
                target.id,
                &target_next_additional,
                auth.user_id,
            )
            .await
        {
            return resp;
        }
        effective_additional_by_target.insert(target.id, target_next_additional);

        // The previous interpreter's report waiting for approval cannot be
        // approved any more, exactly as when the interpreter is reassigned.
        if interpreter_changed && let Some(previous_interpreter_id) = target.interpreter_id {
            match reject_pending_reports_in_tx(
                &mut tx,
                &[target.id],
                auth.user_id,
                ReportAutoRejection::InterpreterChanged,
            )
            .await
            {
                Ok(value) => notifications.extend(value),
                Err(resp) => return resp,
            }
            if let Err(resp) = close_unbooked_interpreter_reminders_in_tx(
                &mut tx,
                target.id,
                previous_interpreter_id,
            )
            .await
            {
                return resp;
            }
            if target.interpreter_response.as_deref() != Some("declined") {
                unbooked_notices.push(BookingNoticeTarget::new(target.id, previous_interpreter_id));
            }
        }
        if let Some(interpreter_id) = body.interpreter_id {
            if interpreter_changed {
                booked_notices.push(BookingNoticeTarget::new(target.id, interpreter_id));
            } else if interpreter_response != Some("declined")
                && (target.date != target_date
                    || target.end_date != end_date
                    || target.time_start != time_start
                    || target.time_end != time_end
                    || target.location != location
                    || target.provider_id != body.provider_id
                    || target.doctor_id != body.doctor_id
                    || additional_doctors_changed)
            {
                rescheduled_notices.push(BookingNoticeTarget {
                    appointment_id: target.id,
                    interpreter_id,
                    extra: serde_json::json!({
                        "previous_date": target.date,
                        "previous_end_date": target.end_date,
                        "previous_time_start": target.time_start.map(|value| value.format("%H:%M").to_string()),
                        "previous_time_end": target.time_end.map(|value| value.format("%H:%M").to_string()),
                        "previous_location": target.location,
                        "response_reset": interpreter_response == Some("pending")
                            && target.interpreter_response.as_deref() != Some("pending"),
                    }),
                });
            }
        }
        if let Some(interpreter_id) = body.interpreter_id
            && (interpreter_changed || schedule_changed)
            && interpreter_response != Some("declined")
        {
            booked_pairs.push((target.patient_id, interpreter_id));
        }
        if !portal_visible_before.contains(&target.id) {
            // Kept only if the portal shows the visit after this save.
            patient_added.push(PatientAppointmentChange::new(target.id));
        } else if target.date != target_date || target.time_start != time_start {
            patient_moved.push(PatientAppointmentChange {
                appointment_id: target.id,
                previous: Some((target.date, target.time_start)),
            });
        }
        if schedule_changed {
            rescheduled_target_ids.push(target.id);
        }
        updated_targets.push((target.id, target.patient_id, target_date));
    }
    if !recurrence_dates.is_empty() && recurrence_dates.len() > targets.len() {
        let recurrence_series_id = match effective_series_id {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Series scope is only available for recurring appointments",
                );
            }
        };
        // Extending a series adds new visits: a paused order takes none
        // (QA T2-34).
        if let Some(series_order_id) = order_id {
            let paused = match sqlx::query_scalar::<_, bool>(
                "SELECT status = 'paused' FROM orders WHERE id = $1",
            )
            .bind(series_order_id)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(value) => value.unwrap_or(false),
                Err(e) => {
                    tracing::error!(error = %e, order_id = %series_order_id, "Failed to load order status for series extension");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate appointment order",
                    );
                }
            };
            if paused {
                return crate::routes::orders::order_paused_for_new_work();
            }
        }
        let extension_additional: Vec<AdditionalAppointmentDoctorInput> =
            match &requested_additional_doctors {
                Some(list) => list.clone(),
                None => existing_additional_by_target
                    .get(&apt_id)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|item| Some(item.doctor_id) != body.doctor_id)
                    .collect(),
            };
        let extension_doctor_ids =
            collect_appointment_doctor_ids(body.doctor_id, &extension_additional);
        for target_date in recurrence_dates.iter().skip(targets.len()).copied() {
            if let Err(resp) = acquire_appointment_schedule_locks(
                &mut tx,
                patient_id,
                body.interpreter_id,
                &extension_doctor_ids,
                target_date,
                None,
            )
            .await
            {
                return resp;
            }
            if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
                &mut tx,
                &auth,
                patient_id,
                body.interpreter_id,
                &extension_doctor_ids,
                target_date,
                None,
                time_start,
                time_end,
                &[],
                false,
            )
            .await
            {
                return resp;
            }

            let appointment_id = Uuid::new_v4();
            if let Err(resp) = insert_appointment_occurrence(
                &mut tx,
                appointment_id,
                patient_id,
                body.provider_id,
                body.doctor_id,
                owner_user_id,
                body.interpreter_id,
                order_id,
                &appointment_type,
                &title,
                target_date,
                time_start,
                time_end,
                location.as_deref(),
                category.as_deref(),
                notes.as_deref(),
                Some(recurrence_series_id),
                resolved_recurrence_frequency,
                resolved_recurrence_interval,
                resolved_recurrence_count,
                resolved_recurrence_until_date,
                resolved_recurrence_end_mode,
                0,
                auth.user_id,
                initial_interpreter_response(&auth, body.interpreter_id),
                &care_path_kind,
            )
            .await
            {
                return resp;
            }
            if !extension_additional.is_empty()
                && let Err(resp) = replace_appointment_additional_doctors_in_tx(
                    &mut tx,
                    appointment_id,
                    &extension_additional,
                    auth.user_id,
                )
                .await
            {
                return resp;
            }
            effective_additional_by_target.insert(appointment_id, extension_additional.clone());
            if let Some(interpreter_id) = body.interpreter_id {
                booked_pairs.push((patient_id, interpreter_id));
                booked_notices.push(BookingNoticeTarget::new(appointment_id, interpreter_id));
            }
            patient_added.push(PatientAppointmentChange::new(appointment_id));
            updated_targets.push((appointment_id, patient_id, target_date));
            created_targets.push((appointment_id, patient_id, target_date));
        }
    }
    if !recurrence_dates.is_empty() && recurrence_dates.len() < targets.len() {
        let trimmed_targets = &targets[recurrence_dates.len()..];
        let trimmed_ids: Vec<Uuid> = trimmed_targets.iter().map(|target| target.id).collect();
        if let Err(resp) = ensure_no_billed_reports_before_cancel_in_tx(&mut tx, &trimmed_ids).await
        {
            return resp;
        }
        if let Some(root) = trimmed_targets.first() {
            let archive_root_id = root.id;
            archived_series_id = Some(archive_root_id);
            for target in trimmed_targets {
                cancelled_target_ids.push(target.id);
                match sqlx::query(
                    r#"UPDATE appointments
                       SET status = 'cancelled',
                           recurrence_series_id = $2,
                           recurrence_parent_series_id = $3,
                           recurrence_split_from_appointment_id = $4,
                           recurrence_split_from_index = $5,
                           recurrence_frequency = $6,
                           recurrence_interval = $7,
                           recurrence_count = $8,
                           recurrence_until = $9,
                           recurrence_end_mode = $10
                       WHERE id = $1"#,
                )
                .bind(target.id)
                .bind(archive_root_id)
                .bind(effective_series_id)
                .bind(archive_root_id)
                .bind(recurrence_dates.len() as i32)
                .bind(resolved_recurrence_frequency)
                .bind(resolved_recurrence_interval)
                .bind(resolved_recurrence_count)
                .bind(resolved_recurrence_until_date)
                .bind(resolved_recurrence_end_mode)
                .execute(&mut *tx)
                .await
                {
                    Ok(result) if result.rows_affected() > 0 => {}
                    Ok(_) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
                    Err(e) => {
                        if let Some(resp) = appointment_write_error_response(&e) {
                            return resp;
                        }
                        tracing::error!(error = %e, appointment_id = %target.id, "archive trimmed recurring appointment tail");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                }
            }
        }
    }
    let mut closed_artifacts = ClosedAppointmentArtifacts::default();
    if !cancelled_target_ids.is_empty() {
        match reject_pending_reports_for_cancelled_appointments_in_tx(
            &mut tx,
            &cancelled_target_ids,
            auth.user_id,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
        match notify_interpreters_of_cancellation_in_tx(
            &mut tx,
            &cancelled_target_ids,
            auth.user_id,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
        match close_terminal_appointment_artifacts_in_tx(
            &mut tx,
            &cancelled_target_ids,
            auth.user_id,
        )
        .await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
        match close_auto_concierge_artifacts_in_tx(&mut tx, &cancelled_target_ids, auth.user_id)
            .await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
        if let Err(resp) = cancel_planned_medical_lines_for_cancelled_appointments_in_tx(
            &mut tx,
            &cancelled_target_ids,
            auth.user_id,
        )
        .await
        {
            return resp;
        }
    }
    let updated_target_ids: Vec<Uuid> = updated_targets.iter().map(|(id, _, _)| *id).collect();
    let mut booking_decision_notifications = Vec::new();
    if current_type == "non_medical" && appointment_type != "non_medical" {
        match close_auto_concierge_artifacts_in_tx(&mut tx, &updated_target_ids, auth.user_id).await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
    } else if appointment_type == "non_medical" {
        let reactivate_service = current_type != "non_medical";
        for (target_id, _, target_date) in &updated_targets {
            if let Err(resp) = reconcile_auto_concierge_schedule_in_tx(
                &mut tx,
                *target_id,
                body.provider_id,
                &title,
                *target_date,
                end_date,
                time_start,
                time_end,
                reactivate_service,
                auth.user_id,
            )
            .await
            {
                return resp;
            }
        }
    }
    if !rescheduled_target_ids.is_empty() {
        match sqlx::query(
            r#"UPDATE concierge_services
               SET booking_decision_required_at = now(),
                   updated_at = now()
               WHERE appointment_id = ANY($1)
                 AND status IN ('booked', 'confirmed', 'in_service')
                 AND booking_decision_required_at IS NULL
               RETURNING id, patient_id, title, assigned_concierge_id"#,
        )
        .bind(&rescheduled_target_ids)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(flagged_rows) => {
                for svc in flagged_rows {
                    if let Some(concierge_id) = svc
                        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
                        .unwrap_or_default()
                    {
                        let svc_id: Uuid = svc.try_get("id").unwrap_or_default();
                        let svc_patient_id: Option<Uuid> =
                            svc.try_get("patient_id").unwrap_or_default();
                        let svc_title: String = svc.try_get("title").unwrap_or_default();
                        if let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
                            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id)
                               VALUES ($1, 'concierge_booking_decision', $2, $3, 'concierge_service', $4, $5)
                               RETURNING id"#,
                        )
                        .bind(concierge_id)
                        .bind(format!("Booking decision needed: {svc_title}"))
                        .bind(format!(
                            "The linked appointment \"{title}\" was rescheduled. Review partner booking \"{svc_title}\" to confirm or adjust dates."
                        ))
                        .bind(svc_id)
                        .bind(svc_patient_id)
                        .fetch_one(&mut *tx)
                        .await
                        {
                            booking_decision_notifications.push(
                                crate::services::concierge_service_tasks::PendingBookingDecisionNotification {
                                    id: notification_id,
                                    user_id: concierge_id,
                                    service_id: svc_id,
                                },
                            );
                        }
                    }
                }
            }
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "flag booked concierge services on appointment reschedule");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let mut impacted_series_ids = Vec::new();
    if let Some(series_id) = effective_series_id {
        impacted_series_ids.push(series_id);
    }
    if let Some(series_id) = archived_series_id
        && !impacted_series_ids.contains(&series_id)
    {
        impacted_series_ids.push(series_id);
    }
    if split_performed
        && let Some(series_id) = current_recurrence_series_id
        && !impacted_series_ids.contains(&series_id)
    {
        impacted_series_ids.push(series_id);
    }
    for series_id in impacted_series_ids {
        if let Err(resp) = recompute_appointment_series_metadata(&mut tx, series_id).await {
            return resp;
        }
    }
    // A newly booked or rescheduled interpreter is linked to the patient; an
    // interpreter taken off these visits keeps the link only through another
    // booking of the patient.
    let previous_pairs: Vec<booking_links::BookingPair> = targets
        .iter()
        .filter_map(|target| target.interpreter_id.map(|id| (target.patient_id, id)))
        .collect();
    if let Err(e) =
        booking_links::grant_in_tx(&mut tx, &booked_pairs, auth.user_id, "update_appointment").await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: link booked interpreter");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = booking_links::end_unbooked_in_tx(
        &mut tx,
        &previous_pairs,
        Some(auth.user_id),
        "update_appointment",
    )
    .await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: end interpreter patient links");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    for (notice, targets) in [
        (InterpreterBookingNotice::Unbooked, unbooked_notices),
        (InterpreterBookingNotice::Booked, booked_notices),
        (InterpreterBookingNotice::Rescheduled, rescheduled_notices),
    ] {
        match insert_interpreter_booking_notifications(
            &mut tx,
            notice,
            &one_notice_per_interpreter(targets),
            auth.user_id,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, notice = notice.kind(), "update appointment: notify interpreters");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    // One notification for the patient per save: a moved visit first, then
    // the cancelled tail of a shortened series, then visits that are new in
    // the portal. Title, place, notes or the interpreter notify nobody.
    let patient_notice: Option<(PatientAppointmentNotice, Vec<PatientAppointmentChange>)> =
        if !patient_moved.is_empty() {
            Some((PatientAppointmentNotice::Rescheduled, patient_moved))
        } else if !cancelled_target_ids.is_empty() {
            Some((
                PatientAppointmentNotice::Cancelled,
                cancelled_target_ids
                    .iter()
                    .map(|id| PatientAppointmentChange::new(*id))
                    .collect(),
            ))
        } else if !patient_added.is_empty() {
            Some((PatientAppointmentNotice::Added, patient_added))
        } else {
            None
        };
    let requested_interpreter_needed = if body.interpreter_id.is_some() {
        Some(true)
    } else {
        body.interpreter_needed
    };
    // Extended recurring occurrences inherit followup_milestone and the
    // existing interpreter_needed mark when body.interpreter_needed is omitted.
    if !created_targets.is_empty() {
        let created_ids: Vec<Uuid> = created_targets.iter().map(|(id, _, _)| *id).collect();
        let inherited_interpreter_needed =
            requested_interpreter_needed.or(current_interpreter_needed);
        if (followup_milestone.is_some() || inherited_interpreter_needed.is_some())
            && let Err(e) = sqlx::query(
                "UPDATE appointments
                 SET followup_milestone = $2,
                     interpreter_needed = COALESCE($3, interpreter_needed)
                 WHERE id = ANY($1)",
            )
            .bind(&created_ids)
            .bind(&followup_milestone)
            .bind(inherited_interpreter_needed)
            .execute(&mut *tx)
            .await
        {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: propagate extended series metadata");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    // The visit's own mark «an interpreter is needed», for every visit this
    // save touched; absent keeps what is stored.
    if let Some(interpreter_needed) = requested_interpreter_needed {
        let marked_ids: Vec<Uuid> = updated_targets
            .iter()
            .map(|(target_id, _, _)| *target_id)
            .collect();
        if let Err(e) =
            sqlx::query("UPDATE appointments SET interpreter_needed = $2 WHERE id = ANY($1)")
                .bind(&marked_ids)
                .bind(interpreter_needed)
                .execute(&mut *tx)
                .await
        {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: interpreter needed mark");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    // The patient's plan texts belong to this one visit, never to its series;
    // absent keeps what is stored.
    if body.patient_plan_text.is_some() || body.patient_preparation_note.is_some() {
        let set_plan_text = body.patient_plan_text.is_some();
        let plan_text = normalize_optional_text(body.patient_plan_text.clone().flatten());
        let set_preparation_note = body.patient_preparation_note.is_some();
        let preparation_note =
            normalize_optional_text(body.patient_preparation_note.clone().flatten());
        if let Err(e) = sqlx::query(
            r#"UPDATE appointments
               SET patient_plan_text = CASE WHEN $2 THEN $3 ELSE patient_plan_text END,
                   patient_preparation_note = CASE WHEN $4 THEN $5 ELSE patient_preparation_note END
               WHERE id = $1"#,
        )
        .bind(apt_id)
        .bind(set_plan_text)
        .bind(plan_text)
        .bind(set_preparation_note)
        .bind(preparation_note)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: patient plan texts");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Some((patient_notice, patient_changes)) = patient_notice {
        match insert_patient_appointment_notifications(
            &mut tx,
            patient_notice,
            &patient_changes,
            auth.user_id,
            true,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, notice = patient_notice.kind(), "update appointment: notify patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, "update appointment: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    closed_artifacts
        .publish(&state, auth.user_id, "appointment_updated")
        .await;
    publish_appointment_notifications(&state, &notifications).await;
    crate::services::concierge_service_tasks::publish_booking_decision_notifications(
        &state,
        &booking_decision_notifications,
    )
    .await;
    if appointment_type == "non_medical" {
        let created_ids: HashSet<Uuid> = created_targets.iter().map(|(id, _, _)| *id).collect();
        for (appointment_id, target_patient_id, target_date) in &updated_targets {
            if current_type == "non_medical" && !created_ids.contains(appointment_id) {
                continue;
            }
            if let Err(resp) = bootstrap_non_medical_artifacts(
                &state,
                auth.user_id,
                *appointment_id,
                *target_patient_id,
                body.provider_id,
                &title,
                *target_date,
                end_date,
                time_start,
                time_end,
                current_type != "non_medical",
            )
            .await
            {
                tracing::error!(
                    appointment_id = %appointment_id,
                    status = ?resp.status(),
                    "post-update concierge artifact bootstrap failed"
                );
            }
        }
    }
    let appointment_is_terminal = matches!(current_status.as_str(), "completed" | "cancelled");
    let effective_interpreter_needed = if appointment_is_terminal {
        false
    } else {
        requested_interpreter_needed
            .or(current_interpreter_needed)
            .unwrap_or(false)
    };
    for (target_id, target_patient_id, target_date) in &updated_targets {
        sync_interpreter_assignment_task(
            &state,
            *target_id,
            *target_patient_id,
            None,
            &title,
            *target_date,
            effective_interpreter_needed,
            body.interpreter_id,
            auth.user_id,
        )
        .await;
    }
    let mut conflict_payloads = Vec::with_capacity(updated_targets.len());
    for (target_id, target_patient_id, target_date) in &updated_targets {
        let target_additional = effective_additional_by_target
            .get(target_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let target_doctor_ids = collect_appointment_doctor_ids(body.doctor_id, target_additional);
        let conflicts = match build_conflicts_payload(
            &state,
            &auth,
            *target_patient_id,
            body.interpreter_id,
            &target_doctor_ids,
            *target_date,
            end_date,
            time_start,
            time_end,
            Some(*target_id),
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => {
                tracing::error!(
                    appointment_id = %target_id,
                    status = ?resp.status(),
                    "post-update conflict projection failed"
                );
                serde_json::json!({
                    "patient_conflict_count": 0,
                    "interpreter_conflict_count": 0,
                    "doctor_conflict_count": 0,
                    "has_conflicts": false,
                    "patient_conflicts": [],
                    "interpreter_conflicts": [],
                    "doctor_conflicts": [],
                })
            }
        };
        conflict_payloads.push(conflicts);
    }
    let conflicts = merge_conflicts_payload(&conflict_payloads);

    state.audit_sender.try_send(audit::domain_event(
        "update_appointment",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "recurrence_scope": match recurrence_scope {
                AppointmentRecurrenceScope::Single => "single",
                AppointmentRecurrenceScope::Following => "following",
                AppointmentRecurrenceScope::Series => "series",
            },
            "split_performed": split_performed,
            "previous_series_id": current_recurrence_series_id,
            "effective_series_id": effective_series_id,
            "affected_count": updated_targets.len(),
            "created_occurrence_count": created_targets.len(),
            "archived_tail_series_id": archived_series_id,
            "starting_recurrence_index": if recurrence_scope == AppointmentRecurrenceScope::Single { None::<i32> } else { Some(current_recurrence_index) },
            "series_shift_days": if recurrence_scope == AppointmentRecurrenceScope::Single { None::<i64> } else { Some(shift_days) },
            "previous_provider_id": current_provider_id,
            "previous_doctor_id": current_doctor_id,
            "previous_owner_user_id": current_owner_user_id,
            "previous_interpreter_id": current_interpreter_id,
            "previous_interpreter_needed": current_interpreter_needed,
            "previous_date": current_date,
            "previous_end_date": current_end_date,
            "previous_time_start": current_time_start,
            "previous_time_end": current_time_end,
            "previous_location": current_location,
            "previous_category": current_category,
            "previous_notes": current_notes,
            "previous_title": current_title,
            "previous_appointment_type": current_type,
            "previous_care_path_kind": current_care_path_kind,
            "previous_checklist_phase": current_checklist_phase,
            "previous_status": current_status,
            // A moved confirmed visit is planned again (QA 2026-11-30 D-6).
            "confirmation_reset": current_status == "confirmed"
                && (current_date != date
                    || current_end_date != end_date
                    || current_time_start != time_start
                    || current_time_end != time_end
                    || current_provider_id != body.provider_id
                    || current_doctor_id != body.doctor_id
                    || current_additional_doctors_changed),
            "provider_id": body.provider_id,
            "doctor_id": body.doctor_id,
            "additional_doctors": effective_additional_by_target.get(&apt_id).cloned().unwrap_or_default(),
            "owner_user_id": owner_user_id,
            "interpreter_id": body.interpreter_id,
            "interpreter_needed": requested_interpreter_needed.or(current_interpreter_needed),
            "date": date,
            "end_date": end_date,
            "time_start": time_start,
            "time_end": time_end,
            "location": location,
            "category": category,
            "notes": notes,
            "title": title,
            "appointment_type": appointment_type,
            "care_path_kind": care_path_kind,
            "checklist_phase": checklist_phase,
            "recurrence_frequency": resolved_recurrence_frequency,
            "recurrence_interval": resolved_recurrence_interval,
            "recurrence_count": resolved_recurrence_count,
            "recurrence_until": resolved_recurrence_until_date,
        }),
    ));

    for (target_id, _, _) in &updated_targets {
        crate::realtime::publish_appointment_event(
            &state,
            Some(auth.user_id),
            "appointment.updated",
            *target_id,
            serde_json::json!({
                "recurrence_scope": match recurrence_scope {
                    AppointmentRecurrenceScope::Single => "single",
                    AppointmentRecurrenceScope::Following => "following",
                    AppointmentRecurrenceScope::Series => "series",
                },
                "split_performed": split_performed,
                "affected_count": updated_targets.len(),
                "created_occurrence_count": created_targets.len(),
            }),
        )
        .await;
    }

    Json(serde_json::json!({
        "ok": true,
        "owner_user_id": owner_user_id,
        "conflicts": conflicts,
        "recurrence_scope": match recurrence_scope {
            AppointmentRecurrenceScope::Single => "single",
            AppointmentRecurrenceScope::Following => "following",
            AppointmentRecurrenceScope::Series => "series",
        },
        "split_performed": split_performed,
        "affected_count": updated_targets.len(),
        "created_occurrence_count": created_targets.len(),
        "archived_tail_series_id": archived_series_id,
    }))
    .into_response()
}

async fn update_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<StatusUpdate>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsStatus) {
        return e;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if !is_valid_appointment_status(&body.status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let needs_series_lock = match body
        .recurrence_scope
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None | Some("single") => false,
        Some("following" | "series") => true,
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recurrence_scope must be single, following or series",
            );
        }
    };
    let prelocked_series_id = if needs_series_lock {
        let series_id = match sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT recurrence_series_id FROM appointments WHERE id = $1",
        )
        .bind(apt_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(Some(value))) => value,
            Ok(Some(None)) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Appointment is not recurring",
                );
            }
            Ok(None) => return err(StatusCode::NOT_FOUND, "Not found"),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "load appointment series before status update");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Err(resp) = acquire_appointment_series_lock(&mut tx, series_id).await {
            return resp;
        }
        Some(series_id)
    } else {
        None
    };
    let appointment_ctx = match sqlx::query(
        r#"SELECT recurrence_series_id, recurrence_index, status,
                  COALESCE(end_date, date) AS date
           FROM appointments
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for status update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let recurrence_series_id: Option<Uuid> = appointment_ctx
        .try_get("recurrence_series_id")
        .unwrap_or_default();
    if prelocked_series_id.is_some() && prelocked_series_id != recurrence_series_id {
        return err(
            StatusCode::CONFLICT,
            "Appointment series changed while it was being updated; reload and retry",
        );
    }
    let current_recurrence_index: i32 = appointment_ctx.try_get("recurrence_index").unwrap_or(0);
    let current_status: String = appointment_ctx.try_get("status").unwrap_or_default();
    let current_date: chrono::NaiveDate = match appointment_ctx.try_get("date") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let recurrence_scope = match parse_appointment_recurrence_scope(
        body.recurrence_scope.as_deref(),
        recurrence_series_id,
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut effective_series_id = recurrence_series_id;
    let split_performed = if recurrence_scope == AppointmentRecurrenceScope::Following {
        match recurrence_series_id {
            Some(series_id) => match split_appointment_series_from_occurrence(
                &mut tx,
                series_id,
                apt_id,
                current_recurrence_index,
            )
            .await
            {
                Ok(Some(new_series_id)) => {
                    effective_series_id = Some(new_series_id);
                    true
                }
                Ok(None) => false,
                Err(resp) => return resp,
            },
            None => false,
        }
    } else {
        false
    };

    let target_rows = if recurrence_scope == AppointmentRecurrenceScope::Single {
        vec![(apt_id, current_status, current_date)]
    } else {
        let series_id = match effective_series_id {
            Some(value) => value,
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Appointment is not recurring",
                );
            }
        };
        let rows = match sqlx::query(
            r#"SELECT id, status, COALESCE(end_date, date) AS date
               FROM appointments
               WHERE recurrence_series_id = $1
                 AND status NOT IN ('completed', 'cancelled')
               ORDER BY appointments.date, recurrence_index, created_at
               FOR UPDATE"#,
        )
        .bind(series_id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, series_id = %series_id, "load recurring appointment status targets");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if rows.is_empty() {
            return err(
                StatusCode::CONFLICT,
                "No active appointments remain in this series",
            );
        }
        let mut targets = Vec::with_capacity(rows.len());
        for row in rows {
            let target_id: Uuid = match row.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let status: String = row.try_get("status").unwrap_or_default();
            let date: chrono::NaiveDate = match row.try_get("date") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            targets.push((target_id, status, date));
        }
        targets
    };
    for (target_id, current_status, _) in &target_rows {
        if !is_allowed_appointment_status_transition(current_status, &body.status) {
            return err_with_details(
                StatusCode::CONFLICT,
                "Appointment status cannot move backwards or reopen a terminal appointment",
                serde_json::json!({
                    "appointment_id": target_id,
                    "current_status": current_status,
                    "requested_status": body.status,
                }),
            );
        }
    }
    let target_ids: Vec<Uuid> = target_rows.iter().map(|(id, _, _)| *id).collect();

    let mut billing_reversal_reason = None;
    if body.status == "cancelled" {
        if body.reverse_billing.unwrap_or(false) {
            let reason = body
                .billing_reversal_reason
                .as_deref()
                .map(str::trim)
                .unwrap_or_default();
            if !crate::routes::invoices::service_reversal::is_valid_reason(reason) {
                return err_with_details(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "A billing reversal reason of 3 to 1000 characters is required",
                    serde_json::json!({ "code": "appointment_billing_reversal_reason" }),
                );
            }
            billing_reversal_reason = Some(reason.to_string());
        } else if let Err(resp) =
            ensure_no_billed_reports_before_cancel_in_tx(&mut tx, &target_ids).await
        {
            return resp;
        }
    }

    let requires_completion_gate = body.status == "completed"
        && target_rows
            .iter()
            .any(|(_, current_status, _)| current_status != "completed");
    if requires_completion_gate {
        let today = berlin_today();
        if let Some((target_id, _, target_date)) =
            target_rows.iter().find(|(_, current_status, date)| {
                current_status != "completed" && completion_precedes_appointment_date(*date, today)
            })
        {
            return err_with_details(
                StatusCode::UNPROCESSABLE_ENTITY,
                if target_rows.len() == 1 {
                    "Appointment cannot be completed before its date"
                } else {
                    "At least one targeted appointment is dated after today and cannot be completed before its date"
                },
                serde_json::json!({
                    "code": APPOINTMENT_COMPLETION_BEFORE_DATE_CODE,
                    "appointment_id": target_id,
                    "appointment_date": target_date,
                    "today": today,
                }),
            );
        }

        // The open items are named in the answer, so the quick action can say
        // what is still to tick instead of a bare "could not change the
        // status" (QA 2026-11-11 L2).
        let open_items = match sqlx::query_as::<_, (Uuid, String)>(
            r#"SELECT appointment_id, item_text
               FROM appointment_checklists
               WHERE appointment_id = ANY($1)
                 AND NOT is_completed
               ORDER BY appointment_id, sort_order, created_at, id
               LIMIT 20"#,
        )
        .bind(&target_ids)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "check open appointment checklist items");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };

        if !open_items.is_empty() {
            let items = open_items
                .iter()
                .map(|(appointment_id, item_text)| {
                    serde_json::json!({
                        "appointment_id": appointment_id,
                        "item_text": item_text,
                    })
                })
                .collect::<Vec<_>>();
            return err_with_details(
                StatusCode::UNPROCESSABLE_ENTITY,
                "At least one targeted appointment has open checklist items and cannot be completed",
                serde_json::json!({
                    "code": APPOINTMENT_COMPLETION_OPEN_CHECKLIST_CODE,
                    "open_checklist_items": items,
                }),
            );
        }
    }

    let changed_target_ids: Vec<Uuid> = target_rows
        .iter()
        .filter(|(_, previous_status, _)| previous_status != &body.status)
        .map(|(id, _, _)| *id)
        .collect();

    if changed_target_ids.is_empty() {
        let _ = tx.rollback().await;
        return Json(serde_json::json!({
            "ok": true,
            "status": body.status,
            "recurrence_scope": match recurrence_scope {
                AppointmentRecurrenceScope::Single => "single",
                AppointmentRecurrenceScope::Following => "following",
                AppointmentRecurrenceScope::Series => "series",
            },
            "split_performed": false,
            "affected_count": 0,
            "billing_reversals": Vec::<serde_json::Value>::new(),
            "auto_preparation_documents": {
                "templates_matched": 0,
                "documents_created": 0,
                "documents_reused": 0,
                "portal_shares_created": 0,
                "orders_marked_sent": 0,
                "error_count": 0,
            },
        }))
        .into_response();
    }

    let rows_affected = match sqlx::query(
        "UPDATE appointments SET status = $2, updated_at = now() WHERE id = ANY($1)",
    )
    .bind(&changed_target_ids)
    .bind(&body.status)
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result.rows_affected(),
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return resp;
            }
            tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if rows_affected == 0 {
        return err(StatusCode::NOT_FOUND, "Not found");
    }
    let mut notifications = Vec::new();
    if body.status == "cancelled" {
        match reject_pending_reports_for_cancelled_appointments_in_tx(
            &mut tx,
            &changed_target_ids,
            auth.user_id,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
        match notify_interpreters_of_cancellation_in_tx(&mut tx, &changed_target_ids, auth.user_id)
            .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
    }
    // The patient is told that a visit of the own schedule was confirmed or
    // cancelled: once per save, also for a series.
    let patient_notice = match body.status.as_str() {
        "confirmed" => Some(PatientAppointmentNotice::Confirmed),
        "cancelled" => Some(PatientAppointmentNotice::Cancelled),
        _ => None,
    };
    if let Some(patient_notice) = patient_notice {
        let patient_changes: Vec<PatientAppointmentChange> = changed_target_ids
            .iter()
            .map(|target_id| PatientAppointmentChange::new(*target_id))
            .collect();
        match insert_patient_appointment_notifications(
            &mut tx,
            patient_notice,
            &patient_changes,
            auth.user_id,
            true,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status: notify patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let mut closed_artifacts = ClosedAppointmentArtifacts::default();
    if body.status == "cancelled" {
        match close_terminal_appointment_artifacts_in_tx(&mut tx, &changed_target_ids, auth.user_id)
            .await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
        match close_auto_concierge_artifacts_in_tx(&mut tx, &changed_target_ids, auth.user_id).await
        {
            Ok(artifacts) => closed_artifacts.extend(artifacts),
            Err(resp) => return resp,
        }
        if let Err(resp) =
            end_interpreter_links_of_cancelled_in_tx(&mut tx, &changed_target_ids, auth.user_id)
                .await
        {
            return resp;
        }
        if let Err(resp) = cancel_planned_medical_lines_for_cancelled_appointments_in_tx(
            &mut tx,
            &changed_target_ids,
            auth.user_id,
        )
        .await
        {
            return resp;
        }
    }

    // Last step before the commit: the credit-note PDFs it archives are
    // discarded only when this commit fails.
    let mut billing_reversals = Vec::new();
    if let Some(reason) = billing_reversal_reason.as_deref() {
        match reverse_billed_reports_in_tx(&mut tx, &changed_target_ids, &auth, reason).await {
            Ok(value) => billing_reversals = value,
            Err(resp) => return resp,
        }
        let mut synced_orders = std::collections::BTreeSet::new();
        for reversal in &billing_reversals {
            if synced_orders.insert(reversal.order_id)
                && let Err(error) =
                    crate::routes::orders::sync_order_total_estimated(&mut tx, reversal.order_id)
                        .await
            {
                tracing::error!(error = %error, order_id = %reversal.order_id, "sync order total after report billing reversal");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, "update appointment status: commit");
        for reversal in &mut billing_reversals {
            reversal.discard_documents().await;
        }
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    for reversal in &billing_reversals {
        reversal.publish(&state, auth.user_id).await;
    }
    closed_artifacts
        .publish(&state, auth.user_id, "appointment_cancelled")
        .await;
    publish_appointment_notifications(&state, &notifications).await;

    if body.status == "completed" {
        for appointment_id in &changed_target_ids {
            if let Err(error) =
                sync_completed_medical_appointment_to_billing(&state, auth.user_id, *appointment_id)
                    .await
            {
                tracing::error!(
                    error = %error,
                    appointment_id = %appointment_id,
                    "sync completed medical appointment to billing"
                );
            }
            let _ = crate::routes::concierge_services::mark_services_ready_for_billing(
                &state,
                auth.user_id,
                *appointment_id,
            )
            .await;
            let _ = bootstrap_billing_handoff(&state, auth.user_id, *appointment_id).await;
        }
    }

    let mut auto_preparation_templates_matched = 0usize;
    let mut auto_preparation_documents_created = 0usize;
    let mut auto_preparation_documents_reused = 0usize;
    let mut auto_preparation_portal_shares_created = 0usize;
    let mut auto_preparation_marked_sent_count = 0usize;
    let mut auto_preparation_error_count = 0usize;
    if body.status == "confirmed" {
        for appointment_id in &changed_target_ids {
            match crate::routes::documents::auto_send_provider_preparation_documents_for_confirmed_appointment(
                &state,
                auth.user_id,
                *appointment_id,
            )
            .await
            {
                Ok(result) => {
                    auto_preparation_templates_matched += result.template_count;
                    auto_preparation_documents_created += result.generated_document_count;
                    auto_preparation_documents_reused += result.reused_document_count;
                    auto_preparation_portal_shares_created += result.portal_release_count;
                    if result.marked_sent {
                        auto_preparation_marked_sent_count += 1;
                    }
                }
                Err(error_response) => {
                    auto_preparation_error_count += 1;
                    tracing::error!(
                        appointment_id = %appointment_id,
                        body = ?body.status,
                        status = ?error_response.status(),
                        "auto-send preparation documents after appointment confirmation failed"
                    );
                }
            }
        }
    }

    // One audit row per changed appointment with the old and the new status;
    // the request row of the middleware only names the route.
    let recurrence_scope_key = match recurrence_scope {
        AppointmentRecurrenceScope::Single => "single",
        AppointmentRecurrenceScope::Following => "following",
        AppointmentRecurrenceScope::Series => "series",
    };
    for (target_id, previous_status, _) in &target_rows {
        if previous_status == &body.status {
            continue;
        }
        state.audit_sender.try_send(audit::domain_event(
            "update_appointment_status",
            Some(auth.user_id),
            "appointment",
            Some(*target_id),
            serde_json::json!({
                "from": previous_status,
                "to": body.status,
                "recurrence_scope": recurrence_scope_key,
            }),
        ));
    }
    if recurrence_scope != AppointmentRecurrenceScope::Single {
        state.audit_sender.try_send(audit::domain_event(
            "update_appointment_series_status",
            Some(auth.user_id),
            "appointment",
            Some(apt_id),
            serde_json::json!({
                "status": body.status,
                "recurrence_scope": match recurrence_scope {
                    AppointmentRecurrenceScope::Single => "single",
                    AppointmentRecurrenceScope::Following => "following",
                    AppointmentRecurrenceScope::Series => "series",
                },
                "split_performed": split_performed,
                "previous_series_id": recurrence_series_id,
                "effective_series_id": effective_series_id,
                "starting_recurrence_index": if recurrence_scope == AppointmentRecurrenceScope::Following { Some(current_recurrence_index) } else { None::<i32> },
                "affected_count": rows_affected,
            }),
        ));
    }

    for appointment_id in &changed_target_ids {
        crate::realtime::publish_appointment_event(
            &state,
            Some(auth.user_id),
            "appointment.status_changed",
            *appointment_id,
            serde_json::json!({
                "status": body.status,
                "recurrence_scope": match recurrence_scope {
                    AppointmentRecurrenceScope::Single => "single",
                    AppointmentRecurrenceScope::Following => "following",
                    AppointmentRecurrenceScope::Series => "series",
                },
                "affected_count": rows_affected,
            }),
        )
        .await;
    }

    Json(serde_json::json!({
        "ok": true,
        "status": body.status,
        "recurrence_scope": match recurrence_scope {
            AppointmentRecurrenceScope::Single => "single",
            AppointmentRecurrenceScope::Following => "following",
            AppointmentRecurrenceScope::Series => "series",
        },
        "split_performed": split_performed,
        "affected_count": rows_affected,
        "billing_reversals": billing_reversals
            .iter()
            .map(|reversal| reversal.to_json())
            .collect::<Vec<_>>(),
        "auto_preparation_documents": {
            "templates_matched": auto_preparation_templates_matched,
            "documents_created": auto_preparation_documents_created,
            "documents_reused": auto_preparation_documents_reused,
            "portal_shares_created": auto_preparation_portal_shares_created,
            "orders_marked_sent": auto_preparation_marked_sent_count,
            "error_count": auto_preparation_error_count,
        },
    }))
    .into_response()
}

async fn assign_interpreter(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<AssignInterpreter>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsAssignInterpreter) {
        return e;
    }
    // The interpreter team lead plans the team: it books or replaces the
    // interpreter of every appointment of the team's scope (the appointments
    // it can open), without the right to change anything else there (owner
    // decision 2026-11-10). Everybody else needs the change scope.
    let in_scope = if auth.role == Role::TeamleadInterpreter {
        can_access_appointment(&state, &auth, apt_id, None, None, None).await
    } else {
        can_change_appointment(&state, &auth, apt_id, None, None, None).await
    };
    match in_scope {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    // A CEO somebody else sends is accepted only where the CEO already holds
    // the visit (checked below, on the locked row).
    let mut kept_ceo_interpreter = false;
    if let Some(target_interpreter_id) = body.interpreter_id {
        match load_active_interpreter_role(&state, &auth, target_interpreter_id).await {
            Ok(Some(_)) => {}
            Ok(None) => match is_active_ceo(&state, target_interpreter_id).await {
                Ok(true) => kept_ceo_interpreter = true,
                Ok(false) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Interpreter must be an active interpreter or teamlead interpreter",
                    );
                }
                Err(resp) => return resp,
            },
            Err(resp) => return resp,
        }
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let appointment_ctx = match sqlx::query(
        r#"SELECT patient_id, order_id, doctor_id, title, date, end_date, time_start, time_end,
                  all_day, interpreter_id, interpreter_needed, interpreter_response, status
           FROM appointments
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for interpreter assignment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let status: String = appointment_ctx.try_get("status").unwrap_or_default();
    if matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Interpreter cannot be assigned to a completed or cancelled appointment",
        );
    }
    let patient_id: Uuid = match appointment_ctx.try_get("patient_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let order_id: Option<Uuid> = appointment_ctx.try_get("order_id").unwrap_or_default();
    let doctor_id: Option<Uuid> = appointment_ctx.try_get("doctor_id").unwrap_or_default();
    let title: String = appointment_ctx.try_get("title").unwrap_or_default();
    let date: chrono::NaiveDate = match appointment_ctx.try_get("date") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let time_start: Option<chrono::NaiveTime> =
        appointment_ctx.try_get("time_start").unwrap_or_default();
    let time_end: Option<chrono::NaiveTime> =
        appointment_ctx.try_get("time_end").unwrap_or_default();
    let end_date: Option<chrono::NaiveDate> =
        appointment_ctx.try_get("end_date").unwrap_or_default();
    let previous_interpreter_id: Option<Uuid> = appointment_ctx
        .try_get("interpreter_id")
        .unwrap_or_default();
    let interpreter_needed: Option<bool> = appointment_ctx
        .try_get("interpreter_needed")
        .unwrap_or_default();
    let previous_response: Option<String> = appointment_ctx
        .try_get("interpreter_response")
        .unwrap_or_default();
    if kept_ceo_interpreter && previous_interpreter_id != body.interpreter_id {
        return err_with_details(
            StatusCode::UNPROCESSABLE_ENTITY,
            CEO_INTERPRETER_SELF_ONLY_MESSAGE,
            serde_json::json!({ "code": CEO_INTERPRETER_SELF_ONLY_CODE }),
        );
    }

    if previous_interpreter_id.is_some() && previous_interpreter_id != body.interpreter_id {
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM interpreter_reports r
                   WHERE r.appointment_id = $1
                     AND r.approval_status = 'approved'
                     AND r.billing_reversed_at IS NULL
               )"#,
        )
        .bind(apt_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(false) => {}
            Ok(true) => {
                return err(
                    StatusCode::CONFLICT,
                    "An approved interpreter report already exists for this appointment; reverse its billing before changing the interpreter",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "check approved interpreter reports before reassigning interpreter");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    if body.interpreter_id.is_some() {
        let existing_additional =
            match load_appointments_additional_doctors_in_tx(&mut tx, &[apt_id]).await {
                Ok(mut map) => map.remove(&apt_id).unwrap_or_default(),
                Err(resp) => return resp,
            };
        let all_doctor_ids = collect_appointment_doctor_ids(doctor_id, &existing_additional);
        if let Err(resp) = acquire_appointment_schedule_locks(
            &mut tx,
            patient_id,
            body.interpreter_id,
            &all_doctor_ids,
            date,
            end_date,
        )
        .await
        {
            return resp;
        }
        if let Err(resp) = ensure_no_overlapping_appointments_in_tx(
            &mut tx,
            &auth,
            patient_id,
            body.interpreter_id,
            &all_doctor_ids,
            date,
            end_date,
            time_start,
            time_end,
            &[apt_id],
            appointment_ctx
                .try_get::<bool, _>("all_day")
                .unwrap_or(false),
        )
        .await
        {
            return resp;
        }
    }

    // Booking another interpreter, or booking again the interpreter who
    // declined, asks for a new answer; re-assigning an interpreter who has
    // accepted or asked for clarification keeps that answer. When the CEO
    // books themselves as interpreter, the booking is immediately accepted.
    // Unbooking (`interpreter_id = NULL`) clears response and comment.
    let target_response = initial_interpreter_response(&auth, body.interpreter_id);
    let result = sqlx::query(
        "UPDATE appointments
            SET interpreter_id = $2,
                interpreter_needed = CASE
                    WHEN $2::uuid IS NOT NULL THEN true
                    ELSE interpreter_needed
                END,
                interpreter_response = CASE
                    WHEN $2::uuid IS NULL THEN NULL
                    WHEN interpreter_id IS DISTINCT FROM $2
                      OR interpreter_response IS NULL
                      OR interpreter_response = 'declined' THEN $3
                    WHEN $3 = 'accepted' AND interpreter_response IS DISTINCT FROM 'accepted' THEN 'accepted'
                    ELSE interpreter_response
                END,
                interpreter_response_comment = CASE
                    WHEN $2::uuid IS NULL THEN NULL
                    WHEN interpreter_id IS DISTINCT FROM $2
                      OR interpreter_response = 'declined'
                      OR $3 = 'accepted' THEN NULL
                    ELSE interpreter_response_comment
                END,
                updated_at = now()
          WHERE id = $1",
    )
    .bind(apt_id)
    .bind(body.interpreter_id)
    .bind(target_response)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            if let Some(resp) = appointment_write_error_response(&e) {
                return resp;
            }
            tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let mut notifications = Vec::new();
    if let Some(previous_interpreter_id) = previous_interpreter_id
        && Some(previous_interpreter_id) != body.interpreter_id
    {
        match reject_pending_reports_in_tx(
            &mut tx,
            &[apt_id],
            auth.user_id,
            ReportAutoRejection::InterpreterChanged,
        )
        .await
        {
            Ok(value) => notifications.extend(value),
            Err(resp) => return resp,
        }
        if let Err(resp) =
            close_unbooked_interpreter_reminders_in_tx(&mut tx, apt_id, previous_interpreter_id)
                .await
        {
            return resp;
        }
        // An interpreter who declined asked to be taken off; the others learn
        // that they are no longer booked.
        if previous_response.as_deref() != Some("declined") {
            match insert_interpreter_booking_notifications(
                &mut tx,
                InterpreterBookingNotice::Unbooked,
                &[BookingNoticeTarget::new(apt_id, previous_interpreter_id)],
                auth.user_id,
            )
            .await
            {
                Ok(value) => notifications.extend(value),
                Err(e) => {
                    tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: notify unbooked interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
    }
    // A new booking (also of an interpreter who declined before) is news for
    // the interpreter; re-confirming a standing booking is not.
    if let Some(target_interpreter_id) = body.interpreter_id {
        let newly_booked = previous_interpreter_id != Some(target_interpreter_id)
            || matches!(previous_response.as_deref(), None | Some("declined"));
        if newly_booked {
            match insert_interpreter_booking_notifications(
                &mut tx,
                InterpreterBookingNotice::Booked,
                &[BookingNoticeTarget::new(apt_id, target_interpreter_id)],
                auth.user_id,
            )
            .await
            {
                Ok(value) => notifications.extend(value),
                Err(e) => {
                    tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: notify booked interpreter");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        if let Err(e) = booking_links::grant_in_tx(
            &mut tx,
            &[(patient_id, target_interpreter_id)],
            auth.user_id,
            "assign_interpreter",
        )
        .await
        {
            tracing::error!(error = %e, appointment_id = %apt_id, interpreter_id = %target_interpreter_id, "assign interpreter: link interpreter to patient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Some(previous_interpreter_id) = previous_interpreter_id
        && Some(previous_interpreter_id) != body.interpreter_id
        && let Err(e) = booking_links::end_unbooked_in_tx(
            &mut tx,
            &[(patient_id, previous_interpreter_id)],
            Some(auth.user_id),
            "assign_interpreter",
        )
        .await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: end previous interpreter patient link");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if body.interpreter_id.is_some()
        && let Err(e) = complete_interpreter_assignment_tasks_in_tx(&mut tx, &[apt_id]).await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: complete interpreter assignment tasks");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, "assign interpreter: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if body.interpreter_id.is_none() {
        sync_interpreter_assignment_task(
            &state,
            apt_id,
            patient_id,
            order_id,
            &title,
            date,
            interpreter_needed.unwrap_or(false),
            None,
            auth.user_id,
        )
        .await;
    }
    publish_appointment_notifications(&state, &notifications).await;
    crate::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "assign_interpreter",
            "interpreter_id": body.interpreter_id,
            "previous_interpreter_id": previous_interpreter_id,
        }),
    )
    .await;

    state.audit_sender.try_send(audit::domain_event(
        "assign_interpreter",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "interpreter_id": body.interpreter_id,
            "previous_interpreter_id": previous_interpreter_id,
        }),
    ));
    Json(serde_json::json!({"ok": true})).into_response()
}

async fn interpreter_response(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<InterpreterResponseReq>,
) -> axum::response::Response {
    // The CEO may answer in the interpreter's place (owner 2026-11-28): the
    // interpreter said yes or no by phone. A clarification stays the
    // interpreter's own question (including when the CEO is booked as the
    // interpreter themselves).
    if let Err(e) =
        auth.require_exact_role(&[Role::Interpreter, Role::TeamleadInterpreter, Role::Ceo])
    {
        return e;
    }
    if !matches!(
        body.response.as_str(),
        "accepted" | "declined" | "discussion_requested"
    ) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Use: accepted, declined, discussion_requested",
        );
    }
    let comment = if body.response == "accepted" {
        None
    } else {
        body.comment
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    if comment
        .as_deref()
        .is_some_and(|value| value.chars().count() > INTERPRETER_RESPONSE_COMMENT_MAX_CHARS)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The comment must not exceed 1000 characters",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let appointment = match sqlx::query(
        "SELECT patient_id, order_id, title, date, interpreter_id, interpreter_response, status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for interpreter response");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let assigned_interpreter: Option<Uuid> =
        appointment.try_get("interpreter_id").unwrap_or_default();
    let on_behalf = auth.role == Role::Ceo && assigned_interpreter != Some(auth.user_id);
    if on_behalf && body.response == "discussion_requested" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Use: accepted, declined, discussion_requested",
        );
    }
    let interpreter_id = match assigned_interpreter {
        Some(id) if on_behalf || id == auth.user_id => id,
        Some(_) => return err(StatusCode::FORBIDDEN, "Not assigned to you"),
        None if on_behalf => {
            return err(StatusCode::CONFLICT, "No interpreter is booked");
        }
        None => return err(StatusCode::FORBIDDEN, "Not assigned to you"),
    };
    let status: String = appointment.try_get("status").unwrap_or_default();
    if matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Interpreter response cannot change after appointment completion or cancellation",
        );
    }
    // A submitted or approved report shows the visit took place with this
    // interpreter; declining it afterwards would end the patient link while
    // the report is still billed.
    if body.response == "declined" {
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1 FROM interpreter_reports
                   WHERE appointment_id = $1
                     AND interpreter_id = $2
                     AND approval_status IN ('pending', 'approved')
               )"#,
        )
        .bind(apt_id)
        .bind(interpreter_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(false) => {}
            Ok(true) => {
                return err(
                    StatusCode::CONFLICT,
                    "The booking cannot be declined after a report was submitted",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "check reports before declining a booking");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let result = sqlx::query(
        r#"UPDATE appointments
           SET interpreter_response = $2,
               interpreter_response_comment = CASE
                   WHEN $2 = 'accepted' THEN NULL
                   WHEN $5::boolean AND $4::text IS NULL THEN interpreter_response_comment
                   ELSE $4
               END,
               updated_at = now()
           WHERE id = $1
             AND interpreter_id = $3"#,
    )
    .bind(apt_id)
    .bind(&body.response)
    .bind(interpreter_id)
    .bind(comment.as_deref())
    .bind(on_behalf)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Not assigned to you"),
        Err(e) => {
            // Taking back a declined booking fails when the interpreter was
            // booked elsewhere at that time in the meantime.
            if let Some(resp) = appointment_write_error_response(&e) {
                return resp;
            }
            tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    // A declined booking no longer links the interpreter to the patient;
    // taking the visit back re-links them.
    let Ok(patient_id) = appointment.try_get::<Uuid, _>("patient_id") else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    };
    let pair = [(patient_id, interpreter_id)];
    let link_change = if body.response == "declined" {
        if let Err(resp) =
            close_unbooked_interpreter_reminders_in_tx(&mut tx, apt_id, interpreter_id).await
        {
            return resp;
        }
        booking_links::end_unbooked_in_tx(
            &mut tx,
            &pair,
            Some(auth.user_id),
            "interpreter_declined",
        )
        .await
        .map(|_| ())
    } else {
        booking_links::grant_in_tx(&mut tx, &pair, auth.user_id, "interpreter_response").await
    };
    if let Err(e) = link_change {
        tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response: update patient link");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let previous_response: Option<String> = appointment
        .try_get("interpreter_response")
        .unwrap_or_default();
    // The coordinators act on a clarification request and on a declined
    // booking (they book another interpreter); repeating the same answer
    // notifies nobody again.
    let notice = match body.response.as_str() {
        "discussion_requested" => Some(InterpreterWorkNotice::ClarificationRequested),
        "declined" if previous_response.as_deref() != Some("declined") => {
            Some(InterpreterWorkNotice::BookingDeclined)
        }
        _ => None,
    };
    let notifications = if let Some(notice) = notice {
        match insert_interpreter_work_notifications(&mut tx, notice, apt_id, None, auth.user_id)
            .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "notify about interpreter response");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        Vec::new()
    };
    // The interpreter learns that somebody answered in their place.
    let interpreter_notifications = if on_behalf
        && previous_response.as_deref() != Some(body.response.as_str())
    {
        let notice = if body.response == "declined" {
            InterpreterBookingNotice::DeclinedByStaff
        } else {
            InterpreterBookingNotice::AcceptedByStaff
        };
        match insert_interpreter_booking_notifications(
            &mut tx,
            notice,
            &[BookingNoticeTarget::new(apt_id, interpreter_id)],
            auth.user_id,
        )
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "notify the interpreter about an answer given for them");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        Vec::new()
    };
    if body.response == "accepted"
        && let Err(e) = complete_interpreter_assignment_tasks_in_tx(&mut tx, &[apt_id]).await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response: complete interpreter assignment tasks");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, "interpreter response: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if body.response == "declined" {
        let order_id: Option<Uuid> = appointment.try_get("order_id").unwrap_or_default();
        let title: String = appointment.try_get("title").unwrap_or_default();
        if let Ok(date) = appointment.try_get::<chrono::NaiveDate, _>("date") {
            sync_interpreter_assignment_task(
                &state,
                apt_id,
                patient_id,
                order_id,
                &title,
                date,
                true,
                None,
                auth.user_id,
            )
            .await;
        }
    }
    state.audit_sender.try_send(audit::domain_event(
        "interpreter_response",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "from": previous_response,
            "to": body.response,
            "interpreter_id": interpreter_id,
            "answered_for_interpreter": on_behalf,
        }),
    ));
    publish_interpreter_work_notifications(&state, apt_id, &notifications).await;
    publish_appointment_notifications(&state, &interpreter_notifications).await;
    crate::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "interpreter_response",
            "interpreter_id": interpreter_id,
            "interpreter_response": body.response,
        }),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

async fn list_checklist(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Concierge,
    ]) {
        return e;
    }
    if let Err(resp) = ensure_checklist_access(&state, &auth, apt_id).await {
        return resp;
    }
    match can_access_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    match sqlx::query(
        r#"SELECT id, phase, item_text, is_completed, completed_at, closed_reason
           FROM appointment_checklists
           WHERE appointment_id = $1
           ORDER BY phase, sort_order"#,
    )
    .bind(apt_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let items: Vec<serde_json::Value> = rows
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "phase": row.try_get::<String, _>("phase").unwrap_or_default(),
                        "item_text": row.try_get::<String, _>("item_text").unwrap_or_default(),
                        "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or(false),
                        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default(),
                        // Closed without completion (e.g. the appointment was cancelled).
                        "closed_reason": row.try_get::<Option<String>, _>("closed_reason").unwrap_or_default(),
                    })
                })
                .collect();
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list checklist");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn add_checklist_item(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<ChecklistItem>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
        return e;
    }
    if let Err(resp) = ensure_checklist_access(&state, &auth, apt_id).await {
        return resp;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    match body.phase.as_str() {
        "preparation" => {}
        "execution" => {}
        "followup" => {}
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid phase"),
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "add checklist: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let status = match sqlx::query_scalar::<_, String>(
        "SELECT status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for checklist write");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Checklist items cannot be added to completed or cancelled appointments",
        );
    }
    let order = match sqlx::query_scalar::<_, i32>(
        r#"SELECT COALESCE(MAX(sort_order), 0) + 1
           FROM appointment_checklists
           WHERE appointment_id = $1
             AND phase = $2"#,
    )
    .bind(apt_id)
    .bind(&body.phase)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load checklist sort order");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let item_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO appointment_checklists (
                appointment_id, phase, item_text, sort_order
           ) VALUES ($1, $2, $3, $4)
           RETURNING id"#,
    )
    .bind(apt_id)
    .bind(&body.phase)
    .bind(&body.item_text)
    .bind(order)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "add checklist");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, item_id = %item_id, "add checklist: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    crate::realtime::publish_appointment_checklist_event(
        &state,
        Some(auth.user_id),
        "appointment_checklist.created",
        item_id,
        serde_json::json!({
            "appointment_id": apt_id,
            "phase": body.phase,
        }),
    )
    .await;
    (
        StatusCode::CREATED,
        Json(serde_json::json!({"id": item_id})),
    )
        .into_response()
}

async fn complete_checklist(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((apt_id, item_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Concierge]) {
        return e;
    }
    if let Err(resp) = ensure_checklist_access(&state, &auth, apt_id).await {
        return resp;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "complete checklist: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let status = match sqlx::query_scalar::<_, String>(
        "SELECT status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for checklist completion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if matches!(status.as_str(), "completed" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Checklist cannot be changed after appointment completion or cancellation",
        );
    }
    let result = sqlx::query(
        r#"UPDATE appointment_checklists
           SET is_completed = true,
               completed_by = $3,
               completed_at = now()
           WHERE id = $2
             AND appointment_id = $1
             AND NOT is_completed"#,
    )
    .bind(apt_id)
    .bind(item_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, item_id = %item_id, "complete checklist");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, item_id = %item_id, "complete checklist: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "complete_appointment_checklist_item",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({ "checklist_item_id": item_id }),
    ));

    crate::realtime::publish_appointment_checklist_event(
        &state,
        Some(auth.user_id),
        "appointment_checklist.completed",
        item_id,
        serde_json::json!({
            "appointment_id": apt_id,
        }),
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

async fn list_reminders(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }
    match can_access_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    // A concierge sees a medical appointment only as a blocked slot, so the
    // reminders other staff keep on it (free-text titles and descriptions
    // about the visit) stay hidden; only reminders addressed to the concierge
    // are listed.
    let only_own_reminders = if auth.role == Role::Concierge {
        match sqlx::query_scalar::<_, String>(
            "SELECT appointment_type FROM appointments WHERE id = $1",
        )
        .bind(apt_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(appointment_type)) => is_blocked_slot(&auth, &appointment_type),
            Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
            Err(e) => {
                tracing::error!(error = %e, appointment_id = %apt_id, "load appointment type for reminders");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    } else {
        false
    };

    match sqlx::query(
        r#"SELECT r.id, r.user_id, r.remind_at, r.title, r.description, r.is_completed,
                  r.completed_at, r.closed_reason, r.sent_at, u.name AS user_name
           FROM reminders r
           JOIN users u ON u.id = r.user_id
           WHERE r.appointment_id = $1
             AND ($2::bool = false OR r.user_id = $3)
           ORDER BY r.is_completed, r.remind_at, r.created_at"#,
    )
    .bind(apt_id)
    .bind(only_own_reminders)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                    "user_id": row.try_get::<Uuid, _>("user_id").unwrap_or_else(|_| Uuid::nil()),
                    "user_name": row.try_get::<String, _>("user_name").unwrap_or_default(),
                    "remind_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("remind_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "title": row.try_get::<String, _>("title").unwrap_or_default(),
                    "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                    "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or(false),
                    "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "closed_reason": row.try_get::<Option<String>, _>("closed_reason").unwrap_or_default(),
                    "sent_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("sent_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                }));
            }
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "list reminders");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn add_reminder(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<CreateReminder>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsStatus) {
        return e;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    if body.title.trim().is_empty() || body.title.len() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reminder title is required (max 255)",
        );
    }

    let remind_at = match chrono::DateTime::parse_from_rfc3339(&body.remind_at) {
        Ok(value) => value.with_timezone(&chrono::Utc),
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid remind_at (RFC3339)",
            );
        }
    };

    let target_role = match load_active_user_role(&state, body.user_id).await {
        Ok(Some(role)) => role,
        Ok(None) => {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "reminder_target_inactive",
                "Reminder target must be an active staff member",
            );
        }
        Err(resp) => return resp,
    };
    let row = match sqlx::query(
        r#"SELECT patient_id, status, interpreter_id, interpreter_response, owner_user_id
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(apt_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load appointment for reminder");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let Ok(patient_id) = row.try_get::<Uuid, _>("patient_id") else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    };
    let appointment = ReminderAppointment {
        status: row.try_get("status").unwrap_or_default(),
        interpreter_id: row.try_get("interpreter_id").unwrap_or_default(),
        interpreter_response: row.try_get("interpreter_response").unwrap_or_default(),
        owner_user_id: row.try_get("owner_user_id").unwrap_or_default(),
    };
    // Cancelling an appointment completes its reminders; a new one would stay
    // open on a visit that no longer happens. Completed visits keep taking
    // follow-up reminders.
    if appointment.status == "cancelled" {
        return err(
            StatusCode::CONFLICT,
            "Reminders cannot be added to a cancelled appointment",
        );
    }
    let assigned_to_patient = match access::has_active_patient_assignment(
        &state.db,
        patient_id,
        body.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load reminder recipient patient assignment");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Some(message) = reminder_recipient_refusal(
        &target_role,
        body.user_id,
        &appointment,
        assigned_to_patient,
    ) {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            reminder_refusal_code(message),
            message,
        );
    }

    match create_reminder_record(
        &state,
        apt_id,
        body.user_id,
        remind_at,
        body.title,
        body.description,
    )
    .await
    {
        Ok(reminder_id) => (
            {
                crate::realtime::publish_reminder_event(
                    &state,
                    Some(auth.user_id),
                    "reminder.created",
                    reminder_id,
                    serde_json::json!({
                        "appointment_id": apt_id,
                        "user_id": body.user_id,
                    }),
                )
                .await;
                StatusCode::CREATED
            },
            Json(serde_json::json!({ "id": reminder_id })),
        )
            .into_response(),
        Err(resp) => resp,
    }
}

async fn complete_reminder(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((apt_id, reminder_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
        return e;
    }
    match can_change_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let result = sqlx::query(
        r#"UPDATE reminders
           SET is_completed = true, completed_at = now()
           WHERE id = $1
             AND appointment_id = $2
             AND is_completed = false
             AND ($3::bool = true OR user_id = $4)"#,
    )
    .bind(reminder_id)
    .bind(apt_id)
    .bind(auth.role.has_full_access() || auth.role == Role::PatientManager)
    .bind(auth.user_id)
    .execute(&state.db)
    .await;

    match result {
        Ok(r) if r.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "complete_reminder",
                Some(auth.user_id),
                "appointment",
                Some(apt_id),
                serde_json::json!({ "reminder_id": reminder_id }),
            ));
            crate::realtime::publish_reminder_event(
                &state,
                Some(auth.user_id),
                "reminder.completed",
                reminder_id,
                serde_json::json!({
                    "appointment_id": apt_id,
                }),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Reminder not found"),
        Err(e) => {
            tracing::error!(error = %e, reminder_id = %reminder_id, appointment_id = %apt_id, "complete reminder");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn list_communications(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }

    let context = match ensure_appointment_communication_access(&state, &auth, apt_id, false).await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT ac.id, ac.target_type, ac.direction, ac.channel, ac.status, ac.subject,
                  ac.message, ac.contact_name, ac.due_at, ac.responded_at, ac.closed_at,
                  ac.created_at, ac.updated_at, ac.provider_id, ac.doctor_id,
                  p.name AS provider_name, d.name AS doctor_name,
                  u.name AS created_by_name, u.role AS created_by_role
           FROM appointment_communications ac
           LEFT JOIN providers p ON p.id = ac.provider_id
           LEFT JOIN provider_doctors d ON d.id = ac.doctor_id
           JOIN users u ON u.id = ac.created_by
           WHERE ac.appointment_id = $1
           ORDER BY ac.updated_at DESC, ac.created_at DESC"#,
    )
    .bind(apt_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "appointment_id": context.appointment_id,
                        "patient_id": context.patient_id,
                        "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                        "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default(),
                        "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
                        "target_type": row.try_get::<String, _>("target_type").unwrap_or_default(),
                        "direction": row.try_get::<String, _>("direction").unwrap_or_default(),
                        "channel": row.try_get::<String, _>("channel").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "subject": row.try_get::<String, _>("subject").unwrap_or_default(),
                        "message": row.try_get::<Option<String>, _>("message").unwrap_or_default(),
                        "contact_name": row.try_get::<Option<String>, _>("contact_name").unwrap_or_default(),
                        "due_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "responded_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("responded_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "closed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("closed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "created_by_name": row.try_get::<String, _>("created_by_name").unwrap_or_default(),
                        "created_by_role": row.try_get::<String, _>("created_by_role").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "list communications");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list appointment communications",
            )
        }
    }
}

async fn create_communication(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<CreateCommunication>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsEdit) {
        return e;
    }

    let context = match ensure_appointment_communication_access(&state, &auth, apt_id, true).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if !is_valid_communication_target(&body.target_type) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication target",
        );
    }
    if !is_valid_communication_direction(&body.direction) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication direction",
        );
    }
    if !is_valid_communication_channel(&body.channel) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication channel",
        );
    }
    if !is_valid_communication_status(&body.status) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication status",
        );
    }

    let subject = body.subject.trim();
    if subject.is_empty() || subject.len() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Communication subject is required (max 255)",
        );
    }

    let due_at = match parse_optional_rfc3339(body.due_at.as_deref(), "due_at") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let (provider_id, doctor_id) = match body.target_type.as_str() {
        "doctor" => match context.doctor_id {
            Some(doctor_id) => (context.provider_id, Some(doctor_id)),
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Doctor communication requires an appointment doctor",
                );
            }
        },
        "clinic" | "service_provider" => match context.provider_id {
            Some(provider_id) => (Some(provider_id), None),
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Provider communication requires an appointment provider",
                );
            }
        },
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid communication target",
            );
        }
    };

    let responded_at = if body.status == "answered" {
        Some(chrono::Utc::now())
    } else {
        None
    };
    let closed_at = if matches!(body.status.as_str(), "closed" | "cancelled") {
        Some(chrono::Utc::now())
    } else {
        None
    };

    match sqlx::query(
        r#"INSERT INTO appointment_communications (
                appointment_id, patient_id, provider_id, doctor_id, target_type, direction,
                channel, status, subject, message, contact_name, due_at, responded_at, closed_at,
                created_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $12, $13, $14,
                $15
           ) RETURNING id"#,
    )
    .bind(apt_id)
    .bind(context.patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(body.target_type.clone())
    .bind(body.direction.clone())
    .bind(body.channel.clone())
    .bind(body.status.clone())
    .bind(subject)
    .bind(normalize_optional_text(body.message))
    .bind(normalize_optional_text(body.contact_name))
    .bind(due_at)
    .bind(responded_at)
    .bind(closed_at)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let communication_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            state.audit_sender.try_send(audit::domain_event(
                "create_appointment_communication",
                Some(auth.user_id),
                "appointment",
                Some(apt_id),
                serde_json::json!({
                    "communication_id": communication_id,
                    "target_type": body.target_type,
                    "direction": body.direction,
                    "channel": body.channel,
                    "status": body.status,
                    "provider_id": provider_id,
                    "doctor_id": doctor_id,
                }),
            ));

            (
                StatusCode::CREATED,
                Json(serde_json::json!({ "id": communication_id })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "create communication");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment communication",
            )
        }
    }
}

async fn update_communication_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((apt_id, communication_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateCommunicationStatus>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsEdit) {
        return e;
    }

    let _context = match ensure_appointment_communication_access(&state, &auth, apt_id, true).await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if !is_valid_communication_status(&body.status) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid communication status",
        );
    }

    let responded_at = if body.status == "answered" {
        Some(chrono::Utc::now())
    } else {
        None
    };
    let closed_at = if matches!(body.status.as_str(), "closed" | "cancelled") {
        Some(chrono::Utc::now())
    } else {
        None
    };

    match sqlx::query(
        r#"UPDATE appointment_communications
           SET status = $3,
               responded_at = CASE
                   WHEN $4::timestamptz IS NULL THEN responded_at
                   ELSE COALESCE(responded_at, $4)
               END,
               closed_at = CASE
                   WHEN $5::timestamptz IS NULL THEN NULL
                   ELSE COALESCE(closed_at, $5)
               END,
               updated_at = now()
           WHERE id = $1
             AND appointment_id = $2"#,
    )
    .bind(communication_id)
    .bind(apt_id)
    .bind(body.status.clone())
    .bind(responded_at)
    .bind(closed_at)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "update_appointment_communication_status",
                Some(auth.user_id),
                "appointment",
                Some(apt_id),
                serde_json::json!({
                    "communication_id": communication_id,
                    "status": body.status,
                }),
            ));

            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(_) => err(StatusCode::NOT_FOUND, "Communication not found"),
        Err(e) => {
            tracing::error!(
                error = %e,
                appointment_id = %apt_id,
                communication_id = %communication_id,
                "update communication status"
            );
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update appointment communication",
            )
        }
    }
}

async fn submit_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<SubmitReport>,
) -> axum::response::Response {
    // The booked interpreter reports the visit, also when it is a team lead
    // (owner decision 2026-09-28) or the CEO booked as interpreter (owner
    // decision 2026-12-04); someone else then reviews the report.
    if let Err(e) =
        auth.require_exact_role(&[Role::Interpreter, Role::TeamleadInterpreter, Role::Ceo])
    {
        return e;
    }
    if !body.hours.is_finite() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "hours must be a finite decimal value",
        );
    }
    let hours = match rust_decimal::Decimal::try_from(body.hours) {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "hours must be a valid decimal value",
            );
        }
    };
    let quarter_hour = rust_decimal::Decimal::new(25, 2);
    if hours < quarter_hour
        || hours > rust_decimal::Decimal::from(24)
        || hours % quarter_hour != rust_decimal::Decimal::ZERO
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "hours must be between 0.25 and 24 in quarter-hour increments",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "submit report: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let appointment = match sqlx::query(
        "SELECT patient_id, interpreter_id, interpreter_response, status, COALESCE(end_date, date) AS date FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load assigned interpreter for report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let Ok(patient_id) = appointment.try_get::<Uuid, _>("patient_id") else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    };
    let assigned_interpreter: Option<Uuid> =
        appointment.try_get("interpreter_id").unwrap_or_default();
    if assigned_interpreter != Some(auth.user_id) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the assigned interpreter can submit a report",
        );
    }
    let interpreter_response: Option<String> = appointment
        .try_get("interpreter_response")
        .unwrap_or_default();
    if interpreter_response.as_deref() == Some("declined") {
        return err(
            StatusCode::CONFLICT,
            "Cannot submit a report for a declined booking",
        );
    }
    let appointment_status: String = appointment.try_get("status").unwrap_or_default();
    if !matches!(
        appointment_status.as_str(),
        "confirmed" | "in_progress" | "completed"
    ) {
        return report_status_not_open(
            apt_id,
            &appointment_status,
            "Interpreter reports are only available for confirmed, in-progress or completed appointments",
        );
    }
    let appointment_date: chrono::NaiveDate = match appointment.try_get("date") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    if let Err(resp) = ensure_report_not_before_appointment_date(
        apt_id,
        appointment_date,
        "Interpreter reports cannot be submitted before the appointment date",
    ) {
        return resp;
    }

    // The same rows as `uniq_interpreter_report_active_per_appointment`: a
    // report whose billing was reversed is no longer active, so a corrected
    // report can follow it.
    let existing_active = match sqlx::query(
        r#"SELECT id, interpreter_id, approval_status, hours, report_text
           FROM interpreter_reports
           WHERE appointment_id = $1
             AND approval_status IN ('pending', 'approved')
             AND billing_reversed_at IS NULL
           ORDER BY created_at DESC, id DESC
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "load active interpreter report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Some(existing_row) = existing_active {
        let existing_id: Uuid = match existing_row.try_get("id") {
            Ok(value) => value,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
        };
        let existing_interpreter_id: Uuid = match existing_row.try_get("interpreter_id") {
            Ok(value) => value,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
        };
        let existing_status: String = existing_row.try_get("approval_status").unwrap_or_default();
        let previous_hours: Option<rust_decimal::Decimal> = existing_row.try_get("hours").ok();
        let previous_text: Option<String> = existing_row.try_get("report_text").unwrap_or_default();
        let report_text_changed = previous_text.as_deref() != body.report_text.as_deref();

        if existing_status != "pending" || existing_interpreter_id != auth.user_id {
            return err(
                StatusCode::CONFLICT,
                "An active interpreter report already exists for this appointment",
            );
        }

        if let Err(e) = sqlx::query(
            r#"UPDATE interpreter_reports
               SET hours = $2,
                   report_text = $3,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(existing_id)
        .bind(hours)
        .bind(body.report_text)
        .execute(&mut *tx)
        .await
        {
            if let sqlx::Error::Database(db_error) = &e
                && db_error.code().as_deref() == Some("23514")
                && db_error.constraint() == Some("interpreter_reports_hours_check")
            {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "hours must be between 0.25 and 24 in quarter-hour increments",
                );
            }
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %existing_id, "update pending interpreter report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }

        if let Err(e) = tx.commit().await {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %existing_id, "update report: commit");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        state.audit_sender.try_send(audit::domain_event(
            "update_interpreter_report",
            Some(auth.user_id),
            "appointment",
            Some(apt_id),
            // The row is changed in place, so the event keeps what it held
            // before: the hours, and whether the text changed (never the text).
            serde_json::json!({
                "report_id": existing_id,
                "status": "pending",
                "hours": hours.to_string(),
                "previous_hours": previous_hours.map(|value| value.to_string()),
                "report_text_changed": report_text_changed,
            }),
        ));
        crate::realtime::publish_appointment_event(
            &state,
            Some(auth.user_id),
            "appointment.updated",
            apt_id,
            serde_json::json!({
                "action": "update_interpreter_report",
                "report_id": existing_id,
            }),
        )
        .await;

        tracing::info!(by = %auth.user_id, apt = %apt_id, report_id = %existing_id, hours = %hours, "Pending interpreter report updated");
        return (StatusCode::OK, Json(serde_json::json!({"id": existing_id}))).into_response();
    }

    let report_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO interpreter_reports (
                appointment_id, interpreter_id, hours, report_text
           ) VALUES ($1, $2, $3, $4)
           RETURNING id"#,
    )
    .bind(apt_id)
    .bind(auth.user_id)
    .bind(hours)
    .bind(body.report_text)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(sqlx::Error::Database(db_error))
            if db_error.code().as_deref() == Some("23505")
                && db_error.constraint()
                    == Some("uniq_interpreter_report_active_per_appointment") =>
        {
            return err(
                StatusCode::CONFLICT,
                "An active interpreter report already exists for this appointment",
            );
        }
        Err(sqlx::Error::Database(db_error))
            if db_error.code().as_deref() == Some("23514")
                && db_error.constraint() == Some("interpreter_reports_hours_check") =>
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "hours must be between 0.25 and 24 in quarter-hour increments",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "submit report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query(
        r#"UPDATE appointments
           SET interpreter_response = 'accepted',
               interpreter_response_comment = NULL,
               updated_at = now()
           WHERE id = $1
             AND interpreter_id = $2
             AND interpreter_response IS DISTINCT FROM 'accepted'"#,
    )
    .bind(apt_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        if let Some(resp) = appointment_write_error_response(&e) {
            return resp;
        }
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "accept interpreter assignment on report submission");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    // The report accepts the booking, so the interpreter is linked to the
    // patient again, as when accepting through the response buttons.
    if let Err(e) = booking_links::grant_in_tx(
        &mut tx,
        &[(patient_id, auth.user_id)],
        auth.user_id,
        "submit_report",
    )
    .await
    {
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "link interpreter to patient on report submission");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let notifications = match insert_interpreter_work_notifications(
        &mut tx,
        InterpreterWorkNotice::ReportSubmitted,
        apt_id,
        Some(report_id),
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "notify report approvers");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "submit report: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "submit_interpreter_report",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "report_id": report_id,
            "to": "pending",
            "hours": hours.to_string(),
        }),
    ));
    publish_interpreter_work_notifications(&state, apt_id, &notifications).await;
    crate::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "submit_interpreter_report",
            "report_id": report_id,
        }),
    )
    .await;

    tracing::info!(by = %auth.user_id, apt = %apt_id, hours = %hours, "Interpreter report submitted");
    (
        StatusCode::CREATED,
        Json(serde_json::json!({"id": report_id})),
    )
        .into_response()
}

/// A change of an interpreter report or of the interpreter's response that
/// someone else has to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InterpreterWorkNotice {
    /// A report waits for approval: notify the approvers.
    ReportSubmitted,
    /// The report was approved: notify its interpreter.
    ReportApproved,
    /// The report was returned for revision: notify its interpreter.
    ReportRejected,
    /// The interpreter needs clarification: notify the approvers.
    ClarificationRequested,
    /// The interpreter declined the booking: notify the approvers, who book
    /// another interpreter.
    BookingDeclined,
}

impl InterpreterWorkNotice {
    fn kind(self) -> &'static str {
        match self {
            InterpreterWorkNotice::ReportSubmitted => "interpreter_report_submitted",
            InterpreterWorkNotice::ReportApproved => "interpreter_report_approved",
            InterpreterWorkNotice::ReportRejected => "interpreter_report_rejected",
            InterpreterWorkNotice::ClarificationRequested => "interpreter_clarification_requested",
            InterpreterWorkNotice::BookingDeclined => "interpreter_booking_declined",
        }
    }

    /// Stored fallback; the staff UI renders the notification from its kind
    /// and JSON body in the user's language.
    fn title(self) -> &'static str {
        match self {
            InterpreterWorkNotice::ReportSubmitted => "Interpreter report submitted",
            InterpreterWorkNotice::ReportApproved => "Interpreter report approved",
            InterpreterWorkNotice::ReportRejected => "Interpreter report returned for revision",
            InterpreterWorkNotice::ClarificationRequested => "Interpreter needs clarification",
            InterpreterWorkNotice::BookingDeclined => "Interpreter declined the booking",
        }
    }
}

/// Inserts the notifications of an interpreter report change inside the
/// caller's transaction and returns `(notification_id, user_id)` pairs to
/// publish after commit. Approvers are the patient managers and interpreter
/// team leads who can open the appointment (its owner or assigned to the
/// patient), falling back to the CEO; a declined booking also goes to every
/// interpreter team lead, who may book another interpreter for it; report
/// decisions go to the report's interpreter. The actor is never notified
/// about their own action.
async fn insert_interpreter_work_notifications(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    notice: InterpreterWorkNotice,
    appointment_id: Uuid,
    report_id: Option<Uuid>,
    actor_id: Uuid,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let body: serde_json::Value = sqlx::query_scalar(
        r#"SELECT jsonb_build_object(
                   'appointment_title', a.title,
                   'appointment_date', a.date,
                   'time_start', left(a.time_start::text, 5),
                   'interpreter_name', interpreter.name,
                   'hours', report.hours::text,
                   'reviewer_name', reviewer.name,
                   'notes', CASE WHEN report.approval_status = 'rejected' THEN report.notes END,
                   'comment', CASE WHEN $2::uuid IS NULL THEN a.interpreter_response_comment END,
                   'report_id', report.id
               )
           FROM appointments a
           LEFT JOIN interpreter_reports report ON report.id = $2
           LEFT JOIN users interpreter ON interpreter.id = COALESCE(report.interpreter_id, a.interpreter_id)
           LEFT JOIN users reviewer ON reviewer.id = report.approved_by
           WHERE a.id = $1"#,
    )
    .bind(appointment_id)
    .bind(report_id)
    .fetch_one(&mut **tx)
    .await?;
    let body = body.to_string();
    let rows = match notice {
        InterpreterWorkNotice::ReportSubmitted
        | InterpreterWorkNotice::ClarificationRequested
        | InterpreterWorkNotice::BookingDeclined => {
            let rows = sqlx::query(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   SELECT recipient.id, $2, $3, $4, 'appointment', a.id
                   FROM appointments a
                   JOIN users recipient
                     ON recipient.is_active
                    AND recipient.role IN ('patient_manager', 'teamlead_interpreter')
                    AND recipient.id <> $5
                    AND (
                        recipient.id = a.owner_user_id
                        OR EXISTS (
                            SELECT 1 FROM patient_assignments assignment
                            WHERE assignment.patient_id = a.patient_id
                              AND assignment.user_id = recipient.id
                              AND assignment.revoked_at IS NULL
                        )
                        -- A declined booking is the interpreter team lead's
                        -- work too: every team lead may book another
                        -- interpreter (owner decision 2026-11-10).
                        OR ($6::boolean AND recipient.role = 'teamlead_interpreter')
                    )
                   WHERE a.id = $1
                   RETURNING id, user_id"#,
            )
            .bind(appointment_id)
            .bind(notice.kind())
            .bind(notice.title())
            .bind(&body)
            .bind(actor_id)
            .bind(notice == InterpreterWorkNotice::BookingDeclined)
            .fetch_all(&mut **tx)
            .await?;
            if rows.is_empty() {
                sqlx::query(
                    r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                       SELECT recipient.id, $2, $3, $4, 'appointment', $1
                       FROM users recipient
                       WHERE recipient.is_active
                         AND recipient.role = 'ceo'
                         AND recipient.id <> $5
                       RETURNING id, user_id"#,
                )
                .bind(appointment_id)
                .bind(notice.kind())
                .bind(notice.title())
                .bind(&body)
                .bind(actor_id)
                .fetch_all(&mut **tx)
                .await?
            } else {
                rows
            }
        }
        InterpreterWorkNotice::ReportApproved | InterpreterWorkNotice::ReportRejected => {
            sqlx::query(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   SELECT interpreter.id, $2, $3, $4, 'appointment', $1
                   FROM interpreter_reports report
                   JOIN users interpreter ON interpreter.id = report.interpreter_id
                   WHERE report.id = $6
                     AND interpreter.is_active
                     AND interpreter.id <> $5
                   RETURNING id, user_id"#,
            )
            .bind(appointment_id)
            .bind(notice.kind())
            .bind(notice.title())
            .bind(&body)
            .bind(actor_id)
            .bind(report_id)
            .fetch_all(&mut **tx)
            .await?
        }
    };
    rows.iter()
        .map(|row| Ok((row.try_get("id")?, row.try_get("user_id")?)))
        .collect()
}

/// A change of an interpreter's own booking that the interpreter has to know
/// about (owner decision 2026-09-28). Stored with its facts as JSON; the staff
/// UI renders it in the user's language (RU/DE) from the kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InterpreterBookingNotice {
    /// The interpreter was booked on the appointment (or booked again after
    /// declining it).
    Booked,
    /// Another interpreter (or none) is booked now.
    Unbooked,
    /// The appointment no longer takes place.
    AppointmentCancelled,
    /// Date, time, place, provider or doctor of the booked visit changed.
    Rescheduled,
    /// The interpreter's pending report was rejected without a reviewer.
    ReportAutoRejected,
    /// The CEO accepted the booking in the interpreter's place.
    AcceptedByStaff,
    /// The CEO declined the booking in the interpreter's place.
    DeclinedByStaff,
}

impl InterpreterBookingNotice {
    fn kind(self) -> &'static str {
        match self {
            InterpreterBookingNotice::Booked => "interpreter_booking_assigned",
            InterpreterBookingNotice::Unbooked => "interpreter_booking_removed",
            InterpreterBookingNotice::AppointmentCancelled => "interpreter_appointment_cancelled",
            InterpreterBookingNotice::Rescheduled => "interpreter_appointment_rescheduled",
            InterpreterBookingNotice::ReportAutoRejected => "interpreter_report_auto_rejected",
            InterpreterBookingNotice::AcceptedByStaff => "interpreter_booking_accepted_by_staff",
            InterpreterBookingNotice::DeclinedByStaff => "interpreter_booking_declined_by_staff",
        }
    }

    /// Stored fallback title (English, like the other notification kinds).
    fn title(self) -> &'static str {
        match self {
            InterpreterBookingNotice::Booked => "You were booked as interpreter",
            InterpreterBookingNotice::Unbooked => "Your interpreter booking was removed",
            InterpreterBookingNotice::AppointmentCancelled => "Booked appointment cancelled",
            InterpreterBookingNotice::Rescheduled => "Booked appointment rescheduled",
            InterpreterBookingNotice::ReportAutoRejected => {
                "Interpreter report rejected automatically"
            }
            InterpreterBookingNotice::AcceptedByStaff => "Your booking was accepted for you",
            InterpreterBookingNotice::DeclinedByStaff => "Your booking was declined for you",
        }
    }
}

/// One interpreter to notify about one appointment, with notice-specific
/// facts (e.g. the previous date of a rescheduled visit).
#[derive(Clone, Debug)]
struct BookingNoticeTarget {
    appointment_id: Uuid,
    interpreter_id: Uuid,
    extra: serde_json::Value,
}

impl BookingNoticeTarget {
    fn new(appointment_id: Uuid, interpreter_id: Uuid) -> Self {
        Self {
            appointment_id,
            interpreter_id,
            extra: serde_json::json!({}),
        }
    }
}

/// A notification written inside a transaction and published after commit.
#[derive(Clone, Copy, Debug)]
struct PendingAppointmentNotification {
    id: Uuid,
    user_id: Uuid,
    appointment_id: Option<Uuid>,
}

/// Writes interpreter booking notifications inside the caller's transaction.
/// Only active interpreters and interpreter team leads are notified, never
/// about their own action. A notification links the appointment only while
/// the notified user is still booked on it (an interpreter taken off the
/// visit can no longer open it). Returns the rows to publish after commit.
async fn insert_interpreter_booking_notifications(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    notice: InterpreterBookingNotice,
    targets: &[BookingNoticeTarget],
    actor_id: Uuid,
) -> Result<Vec<PendingAppointmentNotification>, sqlx::Error> {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let appointment_ids: Vec<Uuid> = targets.iter().map(|target| target.appointment_id).collect();
    let interpreter_ids: Vec<Uuid> = targets.iter().map(|target| target.interpreter_id).collect();
    let extras =
        serde_json::Value::Array(targets.iter().map(|target| target.extra.clone()).collect());
    let rows = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
           SELECT interpreter.id, $4, $5,
                  (jsonb_build_object(
                       'appointment_title', a.title,
                       'appointment_date', a.date,
                       'time_start', left(a.time_start::text, 5),
                       'time_end', left(a.time_end::text, 5),
                       'end_date', a.end_date,
                       'location', a.location
                   ) || facts.extra)::text,
                  CASE WHEN a.interpreter_id = interpreter.id AND NOT (facts.extra ? 'deleted')
                       THEN 'appointment' END,
                  CASE WHEN a.interpreter_id = interpreter.id AND NOT (facts.extra ? 'deleted')
                       THEN a.id END
           FROM unnest($1::uuid[], $2::uuid[]) WITH ORDINALITY
                AS target(appointment_id, interpreter_id, position)
           CROSS JOIN LATERAL (
               SELECT COALESCE($3::jsonb -> (target.position::int - 1), '{}'::jsonb) AS extra
           ) facts
           JOIN appointments a ON a.id = target.appointment_id
           JOIN users interpreter ON interpreter.id = target.interpreter_id
           WHERE interpreter.is_active
             AND interpreter.role IN ('interpreter', 'teamlead_interpreter', 'ceo')
             AND interpreter.id <> $6
           ORDER BY target.position
           RETURNING id, user_id, entity_id"#,
    )
    .bind(&appointment_ids)
    .bind(&interpreter_ids)
    .bind(extras)
    .bind(notice.kind())
    .bind(notice.title())
    .bind(actor_id)
    .fetch_all(&mut **tx)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(PendingAppointmentNotification {
                id: row.try_get("id")?,
                user_id: row.try_get("user_id")?,
                appointment_id: row.try_get("entity_id")?,
            })
        })
        .collect()
}

/// Interpreters booked (not declined) on these appointments, before a change
/// that affects them.
async fn load_booked_interpreter_targets_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
) -> Result<Vec<BookingNoticeTarget>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (Uuid, Uuid)>(
        r#"SELECT id, interpreter_id
           FROM appointments
           WHERE id = ANY($1)
             AND interpreter_id IS NOT NULL
             AND interpreter_response IS DISTINCT FROM 'declined'
           ORDER BY date, time_start NULLS FIRST, id"#,
    )
    .bind(appointment_ids)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(appointment_id, interpreter_id)| {
            BookingNoticeTarget::new(appointment_id, interpreter_id)
        })
        .collect())
}

/// One notification per interpreter for a change of several occurrences of a
/// series: the earliest appointment, with the number of changed occurrences.
fn one_notice_per_interpreter(targets: Vec<BookingNoticeTarget>) -> Vec<BookingNoticeTarget> {
    let mut grouped: Vec<(BookingNoticeTarget, usize)> = Vec::new();
    for target in targets {
        match grouped
            .iter_mut()
            .find(|(existing, _)| existing.interpreter_id == target.interpreter_id)
        {
            Some((_, count)) => *count += 1,
            None => grouped.push((target, 1)),
        }
    }
    grouped
        .into_iter()
        .map(|(mut target, count)| {
            if count > 1
                && let Some(extra) = target.extra.as_object_mut()
            {
                extra.insert("occurrence_count".to_string(), serde_json::json!(count));
            }
            target
        })
        .collect()
}

async fn publish_appointment_notifications(
    state: &AppState,
    notifications: &[PendingAppointmentNotification],
) {
    for notification in notifications {
        crate::realtime::publish_notification_event(
            state,
            notification.user_id,
            "notification.created",
            Some(notification.id),
            match notification.appointment_id {
                Some(appointment_id) => serde_json::json!({
                    "entity_type": "appointment",
                    "entity_id": appointment_id,
                }),
                None => serde_json::json!({}),
            },
        )
        .await;
    }
}

async fn publish_interpreter_work_notifications(
    state: &AppState,
    appointment_id: Uuid,
    notifications: &[(Uuid, Uuid)],
) {
    for (notification_id, user_id) in notifications {
        crate::realtime::publish_notification_event(
            state,
            *user_id,
            "notification.created",
            Some(*notification_id),
            serde_json::json!({
                "entity_type": "appointment",
                "entity_id": appointment_id,
            }),
        )
        .await;
    }
}

/// A change of a visit that the patient sees in the portal (owner decision
/// 2026-11-10: the patient is told about every change of the own schedule).
/// Internal changes (notes, the booked interpreter) notify nobody, and a
/// visit the portal does not show — an internal one, or one of a plan that is
/// not released yet — is announced with the plan (`appointment_plan_released`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PatientAppointmentNotice {
    /// A visit appeared in the patient's schedule.
    Added,
    /// The visit was confirmed.
    Confirmed,
    /// Date or time of the visit changed.
    Rescheduled,
    /// The visit no longer takes place (cancelled or deleted).
    Cancelled,
}

impl PatientAppointmentNotice {
    fn kind(self) -> &'static str {
        match self {
            PatientAppointmentNotice::Added => "patient_appointment_added",
            PatientAppointmentNotice::Confirmed => "patient_appointment_confirmed",
            PatientAppointmentNotice::Rescheduled => "patient_appointment_rescheduled",
            PatientAppointmentNotice::Cancelled => "patient_appointment_cancelled",
        }
    }
}

/// One visit of a change the patient is told about; `previous` is the date
/// and start time before a move.
#[derive(Clone, Debug)]
struct PatientAppointmentChange {
    appointment_id: Uuid,
    previous: Option<(chrono::NaiveDate, Option<chrono::NaiveTime>)>,
}

impl PatientAppointmentChange {
    fn new(appointment_id: Uuid) -> Self {
        Self {
            appointment_id,
            previous: None,
        }
    }
}

/// "17.12.2026 14:00", or "17.12.2026" for a visit without a time. Date and
/// time of an appointment are stored as Berlin wall-clock values.
fn patient_notice_slot(date: chrono::NaiveDate, time_start: Option<chrono::NaiveTime>) -> String {
    match time_start {
        Some(time) => format!("{} {}", date.format("%d.%m.%Y"), time.format("%H:%M")),
        None => date.format("%d.%m.%Y").to_string(),
    }
}

/// Title and text of a patient notification about a visit, in every language
/// of the stored patient notices: `(title, body)`. The row keeps the wording
/// of the recipient's language (`crate::patient_notice_language`); `kind` and
/// `params` carry the same facts for a portal that words them itself.
fn patient_appointment_notice_texts(
    notice: PatientAppointmentNotice,
    title: &str,
    slot: &str,
    previous_slot: Option<&str>,
    occurrence_count: usize,
) -> (PatientNoticeTexts, PatientNoticeTexts) {
    let notice_title = match notice {
        PatientAppointmentNotice::Added => PatientNoticeTexts::new(
            "Neuer Termin in Ihrem Terminplan",
            "Новый приём в вашем расписании",
            "Новий візит у вашому розкладі",
            "New visit in your schedule",
        ),
        PatientAppointmentNotice::Confirmed => PatientNoticeTexts::new(
            "Termin bestätigt",
            "Приём подтверждён",
            "Візит підтверджено",
            "Visit confirmed",
        ),
        PatientAppointmentNotice::Rescheduled => PatientNoticeTexts::new(
            "Termin verschoben",
            "Приём перенесён",
            "Візит перенесено",
            "Visit rescheduled",
        ),
        PatientAppointmentNotice::Cancelled => PatientNoticeTexts::new(
            "Termin abgesagt",
            "Приём отменён",
            "Візит скасовано",
            "Visit cancelled",
        ),
    };
    let when = match previous_slot {
        Some(previous) if previous != slot => format!("{title}: {previous} → {slot}"),
        _ => format!("{title} · {slot}"),
    };
    let body = if occurrence_count > 1 {
        let more = occurrence_count - 1;
        PatientNoticeTexts::new(
            format!("{when} (und weitere Termine der Serie: {more})"),
            format!("{when} (и ещё приёмов серии: {more})"),
            format!("{when} (і ще візитів серії: {more})"),
            format!("{when} (and further visits of the series: {more})"),
        )
    } else {
        PatientNoticeTexts::new(when.clone(), when.clone(), when.clone(), when)
    };
    (notice_title, body)
}

/// Writes the patient notifications of one change inside the caller's
/// transaction, after the change itself (for a deletion: before it, with
/// `link_appointment` off). Every portal login of the patient gets one
/// notification about the earliest visit of the change, with the number of
/// visits when a series changed. Only visits the portal shows count — the
/// condition of `list_my_appointments` — and the acting user is never
/// notified. Returns the rows to publish after commit.
async fn insert_patient_appointment_notifications(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    notice: PatientAppointmentNotice,
    changes: &[PatientAppointmentChange],
    actor_id: Uuid,
    link_appointment: bool,
) -> Result<Vec<PendingAppointmentNotification>, sqlx::Error> {
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let appointment_ids: Vec<Uuid> = changes.iter().map(|change| change.appointment_id).collect();
    let visits = sqlx::query_as::<
        _,
        (
            Uuid,
            Uuid,
            String,
            chrono::NaiveDate,
            Option<chrono::NaiveTime>,
        ),
    >(
        r#"SELECT a.id, a.patient_id, a.title, a.date, a.time_start
           FROM appointments a
           WHERE a.id = ANY($1)
             AND a.appointment_type <> 'internal'
             AND a.portal_released_at IS NOT NULL
             AND ($2::date IS NULL OR COALESCE(a.end_date, a.date) >= $2::date)
           ORDER BY a.date, a.time_start NULLS FIRST, a.id"#,
    )
    .bind(&appointment_ids)
    // A visit entered with a date in the past is not announced as a new
    // visit in the schedule: it is already over (verification 2026-11-10).
    .bind((notice == PatientAppointmentNotice::Added).then(crate::app_time::today))
    .fetch_all(&mut **tx)
    .await?;

    let mut notifications = Vec::new();
    let mut notified_patients: Vec<Uuid> = Vec::new();
    for (appointment_id, patient_id, title, date, time_start) in &visits {
        if notified_patients.contains(patient_id) {
            continue;
        }
        notified_patients.push(*patient_id);
        let occurrence_count = visits
            .iter()
            .filter(|(_, other_patient_id, _, _, _)| other_patient_id == patient_id)
            .count();
        let previous = changes
            .iter()
            .find(|change| change.appointment_id == *appointment_id)
            .and_then(|change| change.previous);
        let slot = patient_notice_slot(*date, *time_start);
        let previous_slot = previous.map(|(date, time)| patient_notice_slot(date, time));
        let (notice_title, notice_body) = patient_appointment_notice_texts(
            notice,
            title,
            &slot,
            previous_slot.as_deref(),
            occurrence_count,
        );
        let params = serde_json::json!({
            "appointment_title": title,
            "appointment_date": date,
            "time_start": time_start.map(|value| value.format("%H:%M").to_string()),
            "previous_date": previous.map(|(date, _)| date),
            "previous_time_start": previous
                .and_then(|(_, time)| time)
                .map(|value| value.format("%H:%M").to_string()),
            "occurrence_count": occurrence_count,
            "deleted": !link_appointment,
        });
        let linked_appointment_id = link_appointment.then_some(*appointment_id);
        let insert_sql = format!(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
               SELECT DISTINCT u.id, $2::text,
                      {title_sql},
                      {body_sql},
                      CASE WHEN $5::uuid IS NOT NULL THEN 'appointment' END,
                      $5::uuid, $1::uuid, $6::jsonb
               FROM users u
               JOIN patient_assignments pa ON pa.user_id = u.id
               WHERE pa.patient_id = $1
                 AND pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role = 'patient'
                 AND u.id <> $7
               RETURNING id, user_id"#,
            title_sql = crate::patient_notice_language::text_sql("$3", "u", "$1::uuid"),
            body_sql = crate::patient_notice_language::text_sql("$4", "u", "$1::uuid"),
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
            .bind(patient_id)
            .bind(notice.kind())
            .bind(notice_title.to_json())
            .bind(notice_body.to_json())
            .bind(linked_appointment_id)
            .bind(params)
            .bind(actor_id)
            .fetch_all(&mut **tx)
            .await?;
        for row in &rows {
            notifications.push(PendingAppointmentNotification {
                id: row.try_get("id")?,
                user_id: row.try_get("user_id")?,
                appointment_id: linked_appointment_id,
            });
        }
    }
    Ok(notifications)
}

async fn load_interpreter_hours_catalog_item(
    state: &AppState,
    service_date: chrono::NaiveDate,
) -> Result<Option<AgencyServiceBillingItem>, sqlx::Error> {
    load_agency_service_catalog_item(state, INTERPRETER_HOURS_SERVICE_KEY, service_date).await
}

async fn load_medical_treatment_organization_catalog_item(
    state: &AppState,
    service_date: chrono::NaiveDate,
) -> Result<Option<AgencyServiceBillingItem>, sqlx::Error> {
    load_agency_service_catalog_item(
        state,
        MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY,
        service_date,
    )
    .await
}

async fn load_agency_service_catalog_item(
    state: &AppState,
    service_key: &str,
    service_date: chrono::NaiveDate,
) -> Result<Option<AgencyServiceBillingItem>, sqlx::Error> {
    sqlx::query(
        r#"SELECT catalog.id, price.id AS price_version_id,
                  catalog.service_key, catalog.service_name,
                  COALESCE(price.unit_price, catalog.unit_price) AS unit_price,
                  COALESCE(price.currency, catalog.currency) AS currency,
                  COALESCE(price.vat_rate, catalog.vat_rate) AS vat_rate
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
           WHERE catalog.service_key = $1
             AND catalog.is_active = true
             AND (
                 price.id IS NOT NULL
                 OR (
                     catalog.valid_from <= $2
                     AND (catalog.valid_to IS NULL OR catalog.valid_to >= $2)
                 )
             )
           ORDER BY catalog.updated_at DESC
           LIMIT 1"#,
    )
    .bind(service_key)
    .bind(service_date)
    .fetch_optional(&state.db)
    .await
    .map(|row| {
        row.map(|row| AgencyServiceBillingItem {
            id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
            price_version_id: row
                .try_get::<Option<Uuid>, _>("price_version_id")
                .unwrap_or_default(),
            service_key: row.try_get::<String, _>("service_key").unwrap_or_default(),
            service_name: row.try_get::<String, _>("service_name").unwrap_or_default(),
            unit_price: row
                .try_get::<rust_decimal::Decimal, _>("unit_price")
                .unwrap_or(rust_decimal::Decimal::ZERO),
            currency: row
                .try_get::<String, _>("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            vat_rate: row
                .try_get::<rust_decimal::Decimal, _>("vat_rate")
                .unwrap_or(rust_decimal::Decimal::ZERO),
        })
    })
}

async fn sync_completed_medical_appointment_to_billing(
    state: &AppState,
    created_by: Uuid,
    appointment_id: Uuid,
) -> Result<(), sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT a.order_id, a.patient_id, a.provider_id, a.doctor_id, a.title, a.date, a.status,
                  a.appointment_type, pr.name AS provider_name, d.name AS doctor_name,
                  o.status AS order_status
           FROM appointments a
           LEFT JOIN orders o ON o.id = a.order_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           WHERE a.id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await?;

    let Some(row) = row else {
        return Ok(());
    };

    let appointment_type: String = row.try_get("appointment_type").unwrap_or_default();
    let appointment_status: String = row.try_get("status").unwrap_or_default();
    if appointment_type != "medical" || appointment_status != "completed" {
        return Ok(());
    }

    let Some(order_id) = row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
    else {
        return Ok(());
    };
    let order_status: Option<String> = row.try_get("order_status").unwrap_or_default();
    if matches!(order_status.as_deref(), Some("completed" | "cancelled")) {
        return Ok(());
    }

    let appointment_date = row
        .try_get::<chrono::NaiveDate, _>("date")
        .unwrap_or_else(|_| berlin_today());
    let Some(catalog_item) =
        load_medical_treatment_organization_catalog_item(state, appointment_date).await?
    else {
        return Ok(());
    };

    let provider_id = row
        .try_get::<Option<Uuid>, _>("provider_id")
        .unwrap_or_default();
    let doctor_id = row
        .try_get::<Option<Uuid>, _>("doctor_id")
        .unwrap_or_default();
    let patient_id = row.try_get::<Uuid, _>("patient_id").unwrap_or_default();
    let appointment_title = row.try_get::<String, _>("title").unwrap_or_default();
    let provider_name = row
        .try_get::<Option<String>, _>("provider_name")
        .unwrap_or_default();
    let doctor_name = row
        .try_get::<Option<String>, _>("doctor_name")
        .unwrap_or_default();

    // Readable text only: the appointment stays linked by reference
    // (source_medical_appointment_id), not by raw IDs or catalog keys here.
    let mut context_notes = vec![
        format!("Termin: {appointment_title}"),
        format!("Datum: {}", appointment_date.format("%d.%m.%Y")),
    ];
    if let Some(provider_name) = provider_name.as_deref()
        && !provider_name.trim().is_empty()
    {
        context_notes.push(format!("Anbieter: {provider_name}"));
    }
    if let Some(doctor_name) = doctor_name.as_deref()
        && !doctor_name.trim().is_empty()
    {
        context_notes.push(format!("Arzt: {doctor_name}"));
    }

    // The completed appointment delivers the treatment organisation the order
    // already planned (e.g. from the quote): one unit of the oldest unlinked
    // planned line becomes this appointment's delivered line, so the same
    // service is not counted twice. A multi-unit block keeps its remaining
    // units for later appointments; only without a planned line is a new one
    // added.
    if let Some(consumed) = consume_planned_treatment_organization_line(
        state,
        order_id,
        appointment_id,
        provider_id,
        doctor_id,
        &context_notes,
        &catalog_item,
    )
    .await?
    {
        state.audit_sender.try_send(audit::domain_event(
            "consume_planned_medical_order_leistung".to_string(),
            Some(created_by),
            "order",
            Some(order_id),
            serde_json::json!({
                "patient_id": patient_id,
                "appointment_id": appointment_id,
                "order_leistung_id": consumed.leistung_id,
                "split_from_order_leistung_id": consumed.split_from,
                "remaining_planned_quantity": consumed
                    .remaining_planned_quantity
                    .map(|value| value.normalize().to_string()),
                "service_key": MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY,
                "provider_id": provider_id,
                "doctor_id": doctor_id,
            }),
        ));
        return Ok(());
    }

    // The treatment organisation may already be delivered or invoiced ahead of
    // the visit: a further line would bill the same service twice (QA
    // 2026-10-31, R3-2). The units of the order's lines cover its completed
    // appointments; only an appointment beyond them adds a line.
    if treatment_organization_already_covered(
        state,
        order_id,
        appointment_id,
        provider_id,
        doctor_id,
    )
    .await?
    {
        state.audit_sender.try_send(audit::domain_event(
            "medical_order_leistung_already_covered".to_string(),
            Some(created_by),
            "order",
            Some(order_id),
            serde_json::json!({
                "patient_id": patient_id,
                "appointment_id": appointment_id,
                "service_key": MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY,
            }),
        ));
        return Ok(());
    }

    let mut notes =
        vec!["Automatisch aus dem abgeschlossenen medizinischen Termin erstellt".to_string()];
    notes.extend(context_notes);

    let mut tx = state.db.begin().await?;
    let result = sqlx::query(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, provider_id, doctor_id, status, delivered_at, notes,
                source_medical_appointment_id, agency_service_id,
                agency_service_price_version_id
           ) VALUES (
                $1, $2, $3, 1, $4, $5, $6,
                false, $7, $8, 'delivered', now(), $9,
                $10, $11, $12
           )
           ON CONFLICT (source_medical_appointment_id)
               WHERE source_medical_appointment_id IS NOT NULL
           DO NOTHING"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(catalog_item.service_name.clone())
    .bind(catalog_item.unit_price)
    .bind(catalog_item.currency.clone())
    .bind(catalog_item.vat_rate)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(notes.join("\n"))
    .bind(appointment_id)
    .bind(catalog_item.id)
    .bind(catalog_item.price_version_id)
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() > 0 {
        crate::routes::orders::sync_order_total_estimated(&mut tx, order_id).await?;
    }
    tx.commit().await?;

    if result.rows_affected() > 0 {
        state.audit_sender.try_send(audit::domain_event(
            "auto_create_medical_order_leistung".to_string(),
            Some(created_by),
            "order",
            Some(order_id),
            serde_json::json!({
                "patient_id": patient_id,
                "appointment_id": appointment_id,
                "service_key": catalog_item.service_key,
                "provider_id": provider_id,
                "doctor_id": doctor_id,
            }),
        ));
    }

    Ok(())
}

/// SQL condition: the order line `ol` (with `catalog` joined) is the service of
/// the catalog key `$key`, or a free-text line that names it or carries its
/// price. A free-text line has no key, so it never matched and the automatic
/// line came on top of it (QA 2026-10-31, R3-2).
fn order_line_is_catalog_service_sql(key: &str, name: &str, price: &str, vat: &str) -> String {
    format!(
        r#"(COALESCE(ol.agency_service_key_snapshot, catalog.service_key) = {key}
            OR catalog.service_key = {key}
            OR (COALESCE(ol.agency_service_key_snapshot, catalog.service_key) IS NULL
                AND (LOWER(BTRIM(ol.description)) = LOWER(BTRIM({name}))
                     OR (ol.unit_price = {price} AND ol.vat_rate = {vat}))))"#
    )
}

/// Whether the order's delivered, approved or invoiced treatment-organisation
/// units already cover this completed appointment. Doctor service groups and
/// lines of another provider or doctor bill their own work. Each completed
/// visit needs one full unit (owner 2026-12-09, QA T2-07): 0,25 delivered by
/// hand does not cover a visit.
async fn treatment_organization_already_covered(
    state: &AppState,
    order_id: Uuid,
    appointment_id: Uuid,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let linked = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM order_leistungen WHERE source_medical_appointment_id = $1)",
    )
    .bind(appointment_id)
    .fetch_one(&state.db)
    .await?;
    if linked {
        return Ok(false);
    }
    sqlx::query_scalar::<_, bool>(
        r#"SELECT COALESCE((
                   SELECT SUM(ol.quantity)
                   FROM order_leistungen ol
                   LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
                   WHERE ol.order_id = $1
                     AND ol.status IN ('delivered', 'approved', 'invoiced')
                     AND ol.source_service_group_id IS NULL
                     AND (ol.provider_id IS NULL OR ol.provider_id = $3)
                     AND (ol.doctor_id IS NULL OR ol.doctor_id = $4)
                     AND COALESCE(ol.agency_service_key_snapshot, catalog.service_key) = $5
               ), 0) >= (
                   SELECT COUNT(*)
                   FROM appointments other
                   WHERE other.order_id = $1
                     AND other.id <> $2
                     AND other.appointment_type = 'medical'
                     AND other.status = 'completed'
               ) + 1"#,
    )
    .bind(order_id)
    .bind(appointment_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY)
    .fetch_one(&state.db)
    .await
}

/// The planned treatment-organisation unit a completed medical appointment
/// delivered.
struct ConsumedPlannedLine {
    /// The delivered line linked to the appointment.
    leistung_id: Uuid,
    /// The planned multi-unit line the delivered unit was split from.
    split_from: Option<Uuid>,
    /// Units still planned on that line afterwards.
    remaining_planned_quantity: Option<rust_decimal::Decimal>,
}

/// Links a completed medical appointment to the order's oldest planned
/// treatment-organisation line that is not linked yet, does not come from a
/// doctor service group and is not planned for another provider or doctor.
/// A single-unit line becomes delivered, carries the appointment (and its
/// provider/doctor when the line had none) and records the change in its
/// notes. A line with more units delivers one of them: it keeps the remaining
/// units planned and a new delivered one-unit line with the same commercial
/// terms and catalog wording is linked to the appointment. Returns `None`
/// when the appointment is already billed or no such planned line exists.
/// Runs in one transaction so a concurrent completion of another appointment
/// cannot consume the same unit.
async fn consume_planned_treatment_organization_line(
    state: &AppState,
    order_id: Uuid,
    appointment_id: Uuid,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    context_notes: &[String],
    catalog_item: &AgencyServiceBillingItem,
) -> Result<Option<ConsumedPlannedLine>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    // A line staff added for this visit («Добавить в смету», QA3 C S2-4) is
    // the visit's line: completing the visit delivers it, no second line.
    let linked_planned = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM order_leistungen
           WHERE source_medical_appointment_id = $1 AND status = 'planned'
           FOR UPDATE"#,
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(linked_id) = linked_planned {
        let mut notes = vec![
            "Geplante Leistung durch den abgeschlossenen medizinischen Termin erbracht".to_string(),
        ];
        notes.extend(context_notes.iter().cloned());
        sqlx::query(
            r#"UPDATE order_leistungen
               SET status = 'delivered',
                   delivered_at = COALESCE(delivered_at, now()),
                   notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $2)
               WHERE id = $1 AND status = 'planned'"#,
        )
        .bind(linked_id)
        .bind(notes.join("\n"))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Some(ConsumedPlannedLine {
            leistung_id: linked_id,
            split_from: None,
            remaining_planned_quantity: None,
        }));
    }
    // An ahead-invoiced visit line (status = 'invoiced', delivered_at IS NULL)
    // still needs its delivery timestamp recorded when the visit actually
    // happens, so cancellation/termination settlements count it as delivered.
    let linked_invoiced_undelivered = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM order_leistungen
           WHERE source_medical_appointment_id = $1
             AND status = 'invoiced'
             AND delivered_at IS NULL
           FOR UPDATE"#,
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(invoiced_id) = linked_invoiced_undelivered {
        let mut notes = vec![
            "Bereits abgerechnete Leistung durch den abgeschlossenen medizinischen Termin erbracht"
                .to_string(),
        ];
        notes.extend(context_notes.iter().cloned());
        sqlx::query(
            r#"UPDATE order_leistungen
               SET delivered_at = now(),
                   notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $2)
               WHERE id = $1 AND delivered_at IS NULL"#,
        )
        .bind(invoiced_id)
        .bind(notes.join("\n"))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Some(ConsumedPlannedLine {
            leistung_id: invoiced_id,
            split_from: None,
            remaining_planned_quantity: None,
        }));
    }
    let already_linked = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM order_leistungen WHERE source_medical_appointment_id = $1)",
    )
    .bind(appointment_id)
    .fetch_one(&mut *tx)
    .await?;
    if already_linked {
        return Ok(None);
    }
    let planned = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ol.id, ol.quantity
           FROM order_leistungen ol
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.order_id = $1
             AND ol.status = 'planned'
             AND ol.quantity > 0
             AND ol.source_interpreter_report_id IS NULL
             AND ol.source_medical_appointment_id IS NULL
             AND ol.source_service_group_id IS NULL
             AND (ol.provider_id IS NULL OR ol.provider_id = $3)
             AND (ol.doctor_id IS NULL OR ol.doctor_id = $4)
             AND {service}
           ORDER BY ol.created_at, ol.id
           LIMIT 1
           FOR UPDATE OF ol SKIP LOCKED"#,
        service = order_line_is_catalog_service_sql("$2", "$5", "$6", "$7"),
    )))
    .bind(order_id)
    .bind(MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(&catalog_item.service_name)
    .bind(catalog_item.unit_price)
    .bind(catalog_item.vat_rate)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(planned) = planned else {
        return Ok(None);
    };
    let planned_id: Uuid = planned.try_get("id")?;
    let planned_quantity: rust_decimal::Decimal = planned.try_get("quantity")?;
    let mut notes = vec![
        "Geplante Leistung durch den abgeschlossenen medizinischen Termin erbracht".to_string(),
    ];
    notes.extend(context_notes.iter().cloned());

    if planned_quantity <= rust_decimal::Decimal::ONE {
        // One visit is one full unit (owner 2026-12-09, QA T2-07): a planned
        // remainder below one unit (e.g. 0,75 after 0,25 delivered by hand)
        // is topped up to one, so the visit bills the full fee.
        let topped_up = planned_quantity < rust_decimal::Decimal::ONE;
        if topped_up {
            notes.push(format!(
                "Menge auf 1 ergänzt (geplant waren {}): ein Termin ist eine Einheit",
                crate::order_document_texts::format_quantity_de(planned_quantity)
            ));
        }
        sqlx::query(
            r#"UPDATE order_leistungen
               SET status = 'delivered',
                   delivered_at = COALESCE(delivered_at, now()),
                   quantity = GREATEST(quantity, 1),
                   source_medical_appointment_id = $2,
                   provider_id = COALESCE(provider_id, $3),
                   doctor_id = CASE WHEN provider_id IS NULL THEN $4 ELSE doctor_id END,
                   notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $5)
               WHERE id = $1 AND status = 'planned'"#,
        )
        .bind(planned_id)
        .bind(appointment_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(notes.join("\n"))
        .execute(&mut *tx)
        .await?;
        if topped_up {
            crate::routes::orders::sync_order_total_estimated(&mut tx, order_id).await?;
        }
        tx.commit().await?;
        return Ok(Some(ConsumedPlannedLine {
            leistung_id: planned_id,
            split_from: None,
            remaining_planned_quantity: None,
        }));
    }

    // One unit of a planned block: the block keeps the remaining units, the
    // delivered unit gets a line of its own with the same terms.
    let remaining = planned_quantity - rust_decimal::Decimal::ONE;
    sqlx::query("UPDATE order_leistungen SET quantity = $2 WHERE id = $1 AND status = 'planned'")
        .bind(planned_id)
        .bind(remaining)
        .execute(&mut *tx)
        .await?;
    let delivered_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, provider_id, doctor_id, status, delivered_at, notes,
                source_medical_appointment_id, agency_service_id, agency_service_price_version_id,
                tax_profile_id, vat_source, discount_percent
           )
           SELECT order_id, patient_id, description, 1, unit_price, currency, vat_rate,
                  is_cost_passthrough, COALESCE(provider_id, $3),
                  CASE WHEN provider_id IS NULL THEN $4 ELSE doctor_id END,
                  'delivered', now(), $5,
                  $2, agency_service_id, agency_service_price_version_id,
                  tax_profile_id, vat_source, discount_percent
           FROM order_leistungen
           WHERE id = $1
           RETURNING id"#,
    )
    .bind(planned_id)
    .bind(appointment_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(notes.join("\n"))
    .fetch_one(&mut *tx)
    .await?;
    // Inserting refreshes the catalog wording; keep the wording the order was
    // planned with.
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
    .bind(planned_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(ConsumedPlannedLine {
        leistung_id: delivered_id,
        split_from: Some(planned_id),
        remaining_planned_quantity: Some(remaining),
    }))
}

async fn load_interpreter_report_billing_candidates(
    state: &AppState,
    appointment_id: Option<Uuid>,
) -> Result<Vec<InterpreterReportBillingCandidate>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT ir.id AS report_id,
                  ir.appointment_id,
                  a.order_id,
                  a.patient_id,
                  a.title AS appointment_title,
                  a.date AS appointment_date,
                  u.name AS interpreter_name,
                  ir.hours,
                  ir.approved_by,
                  ir.approved_at
           FROM interpreter_reports ir
           JOIN appointments a ON a.id = ir.appointment_id
           JOIN users u ON u.id = ir.interpreter_id
           LEFT JOIN order_leistungen ol
                  ON ol.source_interpreter_report_id = ir.id
           WHERE ir.approval_status = 'approved'
             AND ol.id IS NULL
             AND NOT EXISTS (
                 SELECT 1
                 FROM interpreter_report_invoiced_line_consumptions c
                 WHERE c.report_id = ir.id
             )
             AND ir.billing_reversed_at IS NULL
             AND ($1::UUID IS NULL OR ir.appointment_id = $1)
           ORDER BY ir.approved_at NULLS LAST, ir.created_at, ir.id"#,
    )
    .bind(appointment_id)
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| InterpreterReportBillingCandidate {
            report_id: row.try_get::<Uuid, _>("report_id").unwrap_or_default(),
            appointment_id: row.try_get::<Uuid, _>("appointment_id").unwrap_or_default(),
            order_id: row
                .try_get::<Option<Uuid>, _>("order_id")
                .unwrap_or_default(),
            patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            appointment_title: row
                .try_get::<String, _>("appointment_title")
                .unwrap_or_default(),
            appointment_date: row
                .try_get::<chrono::NaiveDate, _>("appointment_date")
                .unwrap_or_else(|_| berlin_today()),
            interpreter_name: row
                .try_get::<String, _>("interpreter_name")
                .unwrap_or_default(),
            hours: row
                .try_get::<rust_decimal::Decimal, _>("hours")
                .unwrap_or(rust_decimal::Decimal::ZERO),
            approved_by: row
                .try_get::<Option<Uuid>, _>("approved_by")
                .unwrap_or_default(),
            approved_at: row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at")
                .unwrap_or_default(),
        })
        .collect())
}

async fn sync_interpreter_report_billing_candidates(
    state: &AppState,
    appointment_id: Option<Uuid>,
) -> Result<InterpreterReportBillingSyncSummary, sqlx::Error> {
    let candidates = load_interpreter_report_billing_candidates(state, appointment_id).await?;
    let mut summary = InterpreterReportBillingSyncSummary::default();

    for candidate in candidates {
        let Some(order_id) = candidate.order_id else {
            summary.missing_order += 1;
            continue;
        };

        match sync_interpreter_report_billing_candidate(state, &candidate, order_id).await? {
            InterpreterReportBillingOutcome::NotApproved => {}
            InterpreterReportBillingOutcome::AlreadySynced => summary.already_synced += 1,
            InterpreterReportBillingOutcome::MissingCatalog => summary.missing_catalog += 1,
            InterpreterReportBillingOutcome::ConsumedPlanned {
                leistung_id,
                planned_quantity,
            } => {
                summary.planned_lines_consumed += 1;
                state.audit_sender.try_send(audit::domain_event(
                    "consume_planned_interpreter_order_leistung".to_string(),
                    candidate.approved_by,
                    "order",
                    Some(order_id),
                    serde_json::json!({
                        "patient_id": candidate.patient_id,
                        "appointment_id": candidate.appointment_id,
                        "interpreter_report_id": candidate.report_id,
                        "order_leistung_id": leistung_id,
                        "service_key": INTERPRETER_HOURS_SERVICE_KEY,
                        "planned_quantity": planned_quantity.normalize().to_string(),
                        "hours": candidate.hours.normalize().to_string(),
                    }),
                ));
            }
            InterpreterReportBillingOutcome::Created {
                leistung_id,
                service_key,
            } => {
                summary.leistungen_created += 1;
                state.audit_sender.try_send(audit::domain_event(
                    "auto_create_interpreter_order_leistung".to_string(),
                    candidate.approved_by,
                    "order",
                    Some(order_id),
                    serde_json::json!({
                        "patient_id": candidate.patient_id,
                        "appointment_id": candidate.appointment_id,
                        "interpreter_report_id": candidate.report_id,
                        "order_leistung_id": leistung_id,
                        "service_key": service_key,
                        "hours": candidate.hours.normalize().to_string(),
                    }),
                ));
            }
        }
    }

    Ok(summary)
}

enum InterpreterReportBillingOutcome {
    /// The report is no longer approved (e.g. changed concurrently).
    NotApproved,
    AlreadySynced,
    MissingCatalog,
    /// A planned interpreter line of the order now carries the actual hours.
    ConsumedPlanned {
        leistung_id: Uuid,
        planned_quantity: rust_decimal::Decimal,
    },
    /// No planned interpreter line was left, so a new approved line was added.
    Created {
        leistung_id: Uuid,
        service_key: String,
    },
}

/// Billing notes of an order line created from an approved interpreter report.
///
/// The line references the report (id, hours, visit date) instead of copying
/// its free text: the report describes the visit and can carry medical
/// content, while order lines are read by billing. The text itself stays on
/// the report, behind the appointment's access rules.
fn interpreter_report_billing_notes(
    candidate: &InterpreterReportBillingCandidate,
    headline: String,
) -> String {
    // Readable text and a report reference only: the report text stays on the
    // report, and no appointment IDs or catalog keys appear in the notes.
    [
        headline,
        format!("Dolmetscher: {}", candidate.interpreter_name),
        format!(
            "Stunden: {}",
            crate::order_document_texts::format_quantity_de(candidate.hours)
        ),
        format!(
            "Termin: {} am {}",
            candidate.appointment_title,
            candidate.appointment_date.format("%d.%m.%Y")
        ),
        format!("Bericht: {}", candidate.report_id),
    ]
    .join("\n")
}

/// Bills one approved interpreter report. The report consumes the order's
/// oldest planned (not delivered) interpreter-hours line not linked yet: its
/// quantity becomes the reported hours, it is approved and linked to the
/// report; with fewer hours than planned, the rest stays planned on a new line
/// (owner 2026-12-10). Only when no planned line is left is a new approved
/// line added. Runs in one transaction that
/// locks the report, so the approval handler and the scheduler cannot bill
/// the same report twice.
async fn sync_interpreter_report_billing_candidate(
    state: &AppState,
    candidate: &InterpreterReportBillingCandidate,
    order_id: Uuid,
) -> Result<InterpreterReportBillingOutcome, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    // Consistent lock order: orders -> interpreter_reports -> order_leistungen,
    // serializing concurrent syncs on the same order without SKIP LOCKED races.
    sqlx::query("SELECT id FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await?;
    let still_approved = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM interpreter_reports
           WHERE id = $1 AND approval_status = 'approved'
             AND billing_reversed_at IS NULL
           FOR UPDATE"#,
    )
    .bind(candidate.report_id)
    .fetch_optional(&mut *tx)
    .await?;
    if still_approved.is_none() {
        return Ok(InterpreterReportBillingOutcome::NotApproved);
    }
    let already_linked = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(SELECT 1 FROM order_leistungen WHERE source_interpreter_report_id = $1)
           OR EXISTS(SELECT 1 FROM interpreter_report_invoiced_line_consumptions WHERE report_id = $1)"#,
    )
    .bind(candidate.report_id)
    .fetch_one(&mut *tx)
    .await?;
    if already_linked {
        return Ok(InterpreterReportBillingOutcome::AlreadySynced);
    }

    let approved_at = candidate.approved_at.unwrap_or_else(chrono::Utc::now);
    let catalog_item =
        load_interpreter_hours_catalog_item(state, candidate.appointment_date).await?;
    // Only a planned line (not delivered, not approved, not invoiced) takes
    // the report's hours. A delivered or approved line is an earlier visit:
    // overwriting its quantity would drop those hours (QA3 C S1-2), so the
    // report adds its own line on the order tariff instead (the insert
    // trigger copies price version, discount and tax profile). Without a
    // catalog entry only the key can match.
    let open_line = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ol.id, ol.quantity,
                  EXISTS (
                      SELECT 1 FROM order_leistungen line
                      WHERE line.id = ol.id AND {billed}
                  ) AS billed
           FROM order_leistungen ol
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.order_id = $1
             AND ol.status = 'planned'
             AND ol.delivered_at IS NULL
             AND ol.source_interpreter_report_id IS NULL
             AND ol.source_medical_appointment_id IS NULL
             AND {service}
           ORDER BY ol.created_at, ol.id
           LIMIT 1
           FOR UPDATE OF ol"#,
        service = order_line_is_catalog_service_sql("$2", "$3", "$4", "$5"),
        billed = crate::routes::orders::basket::LINE_BILLED_SQL,
    )))
    .bind(order_id)
    .bind(INTERPRETER_HOURS_SERVICE_KEY)
    .bind(catalog_item.as_ref().map(|item| item.service_name.clone()))
    .bind(catalog_item.as_ref().map(|item| item.unit_price))
    .bind(catalog_item.as_ref().map(|item| item.vat_rate))
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(planned) = open_line {
        let planned_id: Uuid = planned.try_get("id")?;
        let planned_quantity: rust_decimal::Decimal = planned.try_get("quantity")?;
        // An invoice already bills (part of) the planned line: its billed
        // quantity stays on it, so no rest moves to a new, unbilled line.
        let billed: bool = planned.try_get("billed")?;
        // The planned line carries the visit's actual hours (the estimate and
        // the invoices link this line). Fewer hours than planned (owner
        // 2026-12-10): the rest stays planned on a new line with the same
        // terms and planning date, for the next visits. No
        // `split_from_leistung_id`: a storno of the visit's line cancels the
        // open lines split from it and must not take the planned rest along.
        let remaining = if billed {
            rust_decimal::Decimal::ZERO
        } else {
            (planned_quantity - candidate.hours).max(rust_decimal::Decimal::ZERO)
        };
        let headline = if remaining > rust_decimal::Decimal::ZERO {
            format!(
                "Geplante Leistung ({} Std.) durch den freigegebenen Dolmetscherbericht erbracht, {} Std. bleiben geplant",
                crate::order_document_texts::format_quantity_de(planned_quantity),
                crate::order_document_texts::format_quantity_de(remaining)
            )
        } else {
            format!(
                "Geplante Leistung ({} Std.) durch den freigegebenen Dolmetscherbericht mit den tatsächlichen Stunden ersetzt",
                crate::order_document_texts::format_quantity_de(planned_quantity)
            )
        };
        let notes = interpreter_report_billing_notes(candidate, headline);
        if remaining > rust_decimal::Decimal::ZERO {
            let rest_id = sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO order_leistungen (
                        order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                        is_cost_passthrough, provider_id, doctor_id, status,
                        agency_service_id, agency_service_price_version_id,
                        tax_profile_id, vat_source, discount_percent, created_at,
                        invoice_note, patient_billable, not_billable_reason,
                        added_keeping_signature_at
                   )
                   SELECT order_id, patient_id, description, $2, unit_price, currency, vat_rate,
                          is_cost_passthrough, provider_id, doctor_id, 'planned',
                          agency_service_id, agency_service_price_version_id,
                          tax_profile_id, vat_source, discount_percent, created_at,
                          invoice_note, patient_billable, not_billable_reason,
                          added_keeping_signature_at
                   FROM order_leistungen
                   WHERE id = $1
                   RETURNING id"#,
            )
            .bind(planned_id)
            .bind(remaining)
            .fetch_one(&mut *tx)
            .await?;
            // Inserting refreshes the catalog wording; keep the wording the
            // order was planned with.
            sqlx::query(
                r#"UPDATE order_leistungen rest
                   SET agency_service_key_snapshot = planned.agency_service_key_snapshot,
                       agency_service_name_snapshot = planned.agency_service_name_snapshot,
                       agency_service_description_snapshot = planned.agency_service_description_snapshot,
                       agency_service_unit_label_snapshot = planned.agency_service_unit_label_snapshot,
                       agency_service_description_items_snapshot = planned.agency_service_description_items_snapshot
                   FROM order_leistungen planned
                   WHERE rest.id = $1 AND planned.id = $2"#,
            )
            .bind(rest_id)
            .bind(planned_id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            r#"UPDATE order_leistungen
               SET quantity = $2,
                   status = 'approved',
                   delivered_at = COALESCE(delivered_at, $3),
                   approved_by = $4,
                   approved_at = $3,
                   source_interpreter_report_id = $5,
                   notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $6)
               WHERE id = $1"#,
        )
        .bind(planned_id)
        .bind(candidate.hours)
        .bind(approved_at)
        .bind(candidate.approved_by)
        .bind(candidate.report_id)
        .bind(notes)
        .execute(&mut *tx)
        .await?;
        crate::routes::orders::sync_order_total_estimated(&mut tx, order_id).await?;
        tx.commit().await?;
        return Ok(InterpreterReportBillingOutcome::ConsumedPlanned {
            leistung_id: planned_id,
            planned_quantity,
        });
    }

    // Hours already on an issued invoice before delivery are a shared prepaid
    // pool: approved reports absorb hours from pre-invoiced interpreter lines
    // (`delivered_at IS NULL AND approved_at IS NULL`, never manually delivered
    // past lines) up to each line's remaining unconsumed quantity tracked in
    // `interpreter_report_invoiced_line_consumptions` without stamping
    // `source_interpreter_report_id` onto the shared pool line. Only hours
    // beyond the remaining pool get a new approved line.
    let invoiced_lines = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT ol.id,
                  ol.quantity,
                  COALESCE((
                      SELECT SUM(c.consumed_hours)
                      FROM interpreter_report_invoiced_line_consumptions c
                      WHERE c.order_leistung_id = ol.id
                  ), 0) AS already_consumed
           FROM order_leistungen ol
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.order_id = $1
             AND ol.status = 'invoiced'
             AND ol.delivered_at IS NULL
             AND ol.approved_at IS NULL
             AND ol.source_medical_appointment_id IS NULL
             AND (
                 ol.source_interpreter_report_id IS NULL
                 OR EXISTS (
                     SELECT 1
                     FROM interpreter_report_invoiced_line_consumptions c
                     WHERE c.order_leistung_id = ol.id
                 )
             )
             AND {service}
           ORDER BY ol.created_at, ol.id
           FOR UPDATE OF ol"#,
        service = order_line_is_catalog_service_sql("$2", "$3", "$4", "$5"),
    )))
    .bind(order_id)
    .bind(INTERPRETER_HOURS_SERVICE_KEY)
    .bind(catalog_item.as_ref().map(|item| item.service_name.clone()))
    .bind(catalog_item.as_ref().map(|item| item.unit_price))
    .bind(catalog_item.as_ref().map(|item| item.vat_rate))
    .fetch_all(&mut *tx)
    .await?;
    let mut remaining_hours = candidate.hours;
    let mut first_consumed: Option<(Uuid, rust_decimal::Decimal)> = None;
    for line in &invoiced_lines {
        if remaining_hours <= rust_decimal::Decimal::ZERO {
            break;
        }
        let leistung_id: Uuid = line.try_get("id")?;
        let quantity: rust_decimal::Decimal = line.try_get("quantity")?;
        let already_consumed: rust_decimal::Decimal = line.try_get("already_consumed")?;
        let available = (quantity - already_consumed).max(rust_decimal::Decimal::ZERO);
        if available <= rust_decimal::Decimal::ZERO {
            continue;
        }
        let take = remaining_hours.min(available);
        sqlx::query(
            r#"INSERT INTO interpreter_report_invoiced_line_consumptions (
                   report_id, order_leistung_id, consumed_hours
               ) VALUES ($1, $2, $3)"#,
        )
        .bind(candidate.report_id)
        .bind(leistung_id)
        .bind(take)
        .execute(&mut *tx)
        .await?;
        let notes = interpreter_report_billing_notes(
            candidate,
            "Freigegebener Dolmetscherbericht zur bereits abgerechneten Leistung".to_string(),
        );
        sqlx::query(
            r#"UPDATE order_leistungen
               SET notes = concat_ws(E'\n', NULLIF(btrim(COALESCE(notes, '')), ''), $2)
               WHERE id = $1"#,
        )
        .bind(leistung_id)
        .bind(notes)
        .execute(&mut *tx)
        .await?;
        if first_consumed.is_none() {
            first_consumed = Some((leistung_id, quantity));
        }
        remaining_hours -= take;
    }
    if remaining_hours <= rust_decimal::Decimal::ZERO
        && let Some((first_id, first_qty)) = first_consumed
    {
        tx.commit().await?;
        return Ok(InterpreterReportBillingOutcome::ConsumedPlanned {
            leistung_id: first_id,
            planned_quantity: first_qty,
        });
    }

    // Every report, not only the first, is weighed against the hours the
    // order already carries (owner case 2026-11-29: eight hours invoiced
    // ahead, reports of two and three hours — the second report added three
    // billable hours on top of the eight). Only reported hours beyond those
    // on the order's lines get a new line. Reports of one order are weighed
    // one after another (serialized by the order lock at the start of `tx`).
    let beyond = interpreter_hours_beyond_order_lines(
        &mut tx,
        order_id,
        catalog_item.as_ref().map(|item| item.service_name.as_str()),
        catalog_item.as_ref().map(|item| item.unit_price),
        catalog_item.as_ref().map(|item| item.vat_rate),
    )
    .await?;
    if beyond <= rust_decimal::Decimal::ZERO {
        // Covered by hours already on the order: nothing to add.
        tx.commit().await?;
        return Ok(InterpreterReportBillingOutcome::AlreadySynced);
    }
    let new_hours = remaining_hours.min(beyond);

    let Some(catalog_item) = catalog_item else {
        return Ok(InterpreterReportBillingOutcome::MissingCatalog);
    };
    let description = format!(
        "{} · {} · {}",
        catalog_item.service_name,
        candidate.appointment_title,
        candidate.appointment_date.format("%d.%m.%Y")
    );
    let notes = interpreter_report_billing_notes(
        candidate,
        "Automatisch aus dem freigegebenen Dolmetscherbericht erstellt".to_string(),
    );
    let inserted = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, status, delivered_at, approved_by, approved_at,
                notes, source_interpreter_report_id, agency_service_id,
                agency_service_price_version_id
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                false, 'approved', $8, $9, $8,
                $10, $11, $12, $13
           )
           ON CONFLICT (source_interpreter_report_id)
               WHERE source_interpreter_report_id IS NOT NULL
           DO NOTHING
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(candidate.patient_id)
    .bind(description)
    .bind(new_hours)
    .bind(catalog_item.unit_price)
    .bind(&catalog_item.currency)
    .bind(catalog_item.vat_rate)
    .bind(approved_at)
    .bind(candidate.approved_by)
    .bind(notes)
    .bind(candidate.report_id)
    .bind(catalog_item.id)
    .bind(catalog_item.price_version_id)
    .fetch_optional(&mut *tx)
    .await?;
    if inserted.is_some() {
        crate::routes::orders::sync_order_total_estimated(&mut tx, order_id).await?;
    }
    tx.commit().await?;
    Ok(match inserted {
        Some(leistung_id) => InterpreterReportBillingOutcome::Created {
            leistung_id,
            service_key: catalog_item.service_key,
        },
        None => InterpreterReportBillingOutcome::AlreadySynced,
    })
}

/// Hours of the order's approved interpreter reports that its lines do not
/// carry yet. The lines that carry reported hours: those created from or
/// linked to a report, and interpreter hours invoiced ahead of their delivery
/// (an issued invoice keeps their quantity). A line delivered by hand is
/// work of its own and carries no report (QA3 C S1-2).
async fn interpreter_hours_beyond_order_lines(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
    service_name: Option<&str>,
    unit_price: Option<rust_decimal::Decimal>,
    vat_rate: Option<rust_decimal::Decimal>,
) -> Result<rust_decimal::Decimal, sqlx::Error> {
    sqlx::query_scalar::<_, rust_decimal::Decimal>(sqlx::AssertSqlSafe(format!(
        r#"SELECT COALESCE((
                   SELECT SUM(report.hours)
                   FROM interpreter_reports report
                   JOIN appointments visit ON visit.id = report.appointment_id
                   WHERE visit.order_id = $1
                     AND report.approval_status = 'approved'
                     AND report.billing_reversed_at IS NULL
               ), 0) - COALESCE((
                   SELECT SUM(ol.quantity)
                   FROM order_leistungen ol
                   LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
                   WHERE ol.order_id = $1
                     AND ol.status IN ('delivered', 'approved', 'invoiced')
                     AND ol.source_medical_appointment_id IS NULL
                     AND (ol.source_interpreter_report_id IS NOT NULL
                          -- The rest of a report line Billing split (basket,
                          -- 2026-12-01) still carries that report's hours.
                          OR EXISTS (
                              SELECT 1 FROM order_leistungen split_parent
                              WHERE split_parent.id = ol.split_from_leistung_id
                                AND split_parent.status <> 'cancelled'
                                AND split_parent.source_interpreter_report_id IS NOT NULL
                          )
                          OR (ol.status = 'invoiced'
                              AND ol.delivered_at IS NULL
                              AND ol.approved_at IS NULL))
                     AND {service}
               ), 0)"#,
        service = order_line_is_catalog_service_sql("$2", "$3", "$4", "$5"),
    )))
    .bind(order_id)
    .bind(INTERPRETER_HOURS_SERVICE_KEY)
    .bind(service_name)
    .bind(unit_price)
    .bind(vat_rate)
    .fetch_one(&mut *conn)
    .await
}

async fn load_interpreter_report_billing_projection(
    state: &AppState,
    report_id: Uuid,
    order_id: Option<Uuid>,
    appointment_date: chrono::NaiveDate,
    approval_status: &str,
    billing_reversed: bool,
) -> Result<(Option<Uuid>, Option<String>, Option<String>), sqlx::Error> {
    if approval_status != "approved" {
        return Ok((None, None, None));
    }
    if billing_reversed {
        return Ok((None, Some("reversed".to_string()), None));
    }

    let existing = sqlx::query(
        r#"SELECT ol.id, catalog.service_key
           FROM order_leistungen ol
           LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
           WHERE ol.status <> 'cancelled'
             AND (
                 ol.source_interpreter_report_id = $1
                 OR EXISTS (
                     SELECT 1
                     FROM interpreter_report_invoiced_line_consumptions c
                     WHERE c.report_id = $1
                       AND c.order_leistung_id = ol.id
                 )
             )
           ORDER BY (ol.source_interpreter_report_id = $1) DESC, ol.created_at, ol.id
           LIMIT 1"#,
    )
    .bind(report_id)
    .fetch_optional(&state.db)
    .await?;

    if let Some(row) = existing {
        return Ok((
            row.try_get::<Uuid, _>("id").ok(),
            Some("synced".to_string()),
            row.try_get::<Option<String>, _>("service_key")
                .unwrap_or_else(|_| Some(INTERPRETER_HOURS_SERVICE_KEY.to_string())),
        ));
    }

    let Some(order_id) = order_id else {
        return Ok((None, Some("missing_order".to_string()), None));
    };

    let catalog = load_interpreter_hours_catalog_item(state, appointment_date).await?;
    // A report without a line of its own whose hours the order already
    // carries (hours invoiced ahead) is billed: nothing is pending.
    let mut conn = state.db.acquire().await?;
    let beyond = interpreter_hours_beyond_order_lines(
        &mut conn,
        order_id,
        catalog.as_ref().map(|item| item.service_name.as_str()),
        catalog.as_ref().map(|item| item.unit_price),
        catalog.as_ref().map(|item| item.vat_rate),
    )
    .await?;
    drop(conn);
    if beyond <= rust_decimal::Decimal::ZERO {
        return Ok((
            None,
            Some("synced".to_string()),
            Some(
                catalog
                    .map(|item| item.service_key)
                    .unwrap_or_else(|| INTERPRETER_HOURS_SERVICE_KEY.to_string()),
            ),
        ));
    }
    Ok((
        None,
        Some(if catalog.is_some() {
            "pending_sync".to_string()
        } else {
            "missing_catalog".to_string()
        }),
        catalog.map(|item| item.service_key),
    ))
}

pub async fn run_interpreter_report_billing_sync_once(
    state: &AppState,
) -> Result<InterpreterReportBillingSyncSummary, sqlx::Error> {
    sync_interpreter_report_billing_candidates(state, None).await
}

pub fn spawn_interpreter_report_billing_sync_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            INTERPRETER_REPORT_BILLING_SYNC_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;

        loop {
            interval.tick().await;
            match run_interpreter_report_billing_sync_once(&state).await {
                Ok(summary) => {
                    if summary.leistungen_created > 0
                        || summary.planned_lines_consumed > 0
                        || summary.missing_order > 0
                        || summary.missing_catalog > 0
                    {
                        tracing::info!(
                            leistungen_created = summary.leistungen_created,
                            planned_lines_consumed = summary.planned_lines_consumed,
                            already_synced = summary.already_synced,
                            missing_order = summary.missing_order,
                            missing_catalog = summary.missing_catalog,
                            "Interpreter report billing sync applied"
                        );
                    }
                }
                Err(error) => {
                    tracing::error!(error = %error, "Interpreter report billing sync failed");
                }
            }
        }
    });
}

const APPOINTMENT_REMINDER_DELIVERY_INTERVAL_SECS: u64 = 60;

/// Delivers due appointment reminders (remind_at reached, still open, not
/// delivered yet) to their recipients as user notifications, once each (owner
/// decision 2026-09-28). A reminder is delivered only while its recipient may
/// still work on the appointment (the rules of `reminder_recipient_refusal`);
/// reminders of cancelled appointments are closed and never delivered. Each
/// delivery marks the reminder (`sent_at`), writes the notification and an
/// audit row in one transaction. Returns the number of deliveries.
pub async fn run_appointment_reminder_delivery_once(state: &AppState) -> i64 {
    let candidates = match sqlx::query(
        r#"SELECT r.id, r.appointment_id, r.user_id, recipient.role AS recipient_role,
                  a.patient_id,
                  a.status, a.interpreter_id, a.interpreter_response, a.owner_user_id,
                  EXISTS (
                      SELECT 1 FROM patient_assignments assignment
                      WHERE assignment.patient_id = a.patient_id
                        AND assignment.user_id = r.user_id
                        AND assignment.revoked_at IS NULL
                  ) AS assigned_to_patient
           FROM reminders r
           JOIN appointments a ON a.id = r.appointment_id
           JOIN users recipient ON recipient.id = r.user_id
           WHERE NOT r.is_completed
             AND r.sent_at IS NULL
             AND r.remind_at <= now()
             AND a.status <> 'cancelled'
             AND recipient.is_active
             AND recipient.role NOT IN ('billing', 'it_admin', 'ceo_assistant', 'patient', 'sales')
           ORDER BY r.remind_at, r.id
           LIMIT 200"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "scan due appointment reminders");
            return 0;
        }
    };

    let mut delivered = 0_i64;
    for row in candidates {
        let reminder_id: Uuid = row.try_get("id").unwrap_or_default();
        let appointment_id: Uuid = row.try_get("appointment_id").unwrap_or_default();
        let user_id: Uuid = row.try_get("user_id").unwrap_or_default();
        let role: String = row.try_get("recipient_role").unwrap_or_default();
        let appointment = ReminderAppointment {
            status: row.try_get("status").unwrap_or_default(),
            interpreter_id: row.try_get("interpreter_id").unwrap_or_default(),
            interpreter_response: row.try_get("interpreter_response").unwrap_or_default(),
            owner_user_id: row.try_get("owner_user_id").unwrap_or_default(),
        };
        let assigned_to_patient: bool = row.try_get("assigned_to_patient").unwrap_or(false);
        if reminder_recipient_refusal(&role, user_id, &appointment, assigned_to_patient).is_some() {
            continue;
        }
        // The reminder names the visit and its patient: an explicit deny on
        // the patient holds it back (security review 2026-12-11, F-035).
        let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
        if let Some(patient_id) = patient_id {
            match crate::access::retain_notification_recipients(
                &state.db,
                &[user_id],
                patient_id,
                None,
            )
            .await
            {
                Ok(allowed) if !allowed.is_empty() => {}
                Ok(_) => continue,
                Err(error) => {
                    tracing::error!(error = %error, %reminder_id, "check reminder recipient access");
                    continue;
                }
            }
        }
        match deliver_appointment_reminder(state, reminder_id).await {
            Ok(Some(notification)) => {
                delivered += 1;
                publish_appointment_notifications(state, &[notification]).await;
                crate::realtime::publish_reminder_event(
                    state,
                    None,
                    "reminder.sent",
                    reminder_id,
                    serde_json::json!({
                        "reminder_id": reminder_id,
                        "appointment_id": appointment_id,
                    }),
                )
                .await;
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, %reminder_id, "deliver appointment reminder");
            }
        }
    }
    delivered
}

/// Claims one due reminder and writes its notification and audit row in one
/// transaction; `None` when another run delivered or closed it meanwhile.
async fn deliver_appointment_reminder(
    state: &AppState,
    reminder_id: Uuid,
) -> Result<Option<PendingAppointmentNotification>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let claimed = sqlx::query(
        r#"UPDATE reminders r
           SET sent_at = now()
           FROM appointments a, users recipient
           WHERE r.id = $1
             AND a.id = r.appointment_id
             AND recipient.id = r.user_id
             AND NOT r.is_completed
             AND r.sent_at IS NULL
             AND r.remind_at <= now()
             AND a.status <> 'cancelled'
           RETURNING r.user_id, r.appointment_id, a.patient_id, r.remind_at,
                     jsonb_build_object(
                         'reminder_id', r.id,
                         'reminder_title', r.title,
                         'description', r.description,
                         'remind_at', r.remind_at,
                         'appointment_title',
                             CASE
                                 WHEN recipient.role = 'concierge' AND a.appointment_type = 'medical'
                                 THEN 'Blocked medical slot'
                                 ELSE a.title
                             END,
                         'appointment_date', a.date,
                         'time_start', left(a.time_start::text, 5),
                         'time_end', left(a.time_end::text, 5),
                         'end_date', a.end_date,
                         'location',
                             CASE
                                 WHEN recipient.role = 'concierge' AND a.appointment_type = 'medical'
                                 THEN NULL
                                 ELSE a.location
                             END
                     )::text AS body"#,
    )
    .bind(reminder_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(claimed) = claimed else {
        return Ok(None);
    };
    let user_id: Uuid = claimed.try_get("user_id")?;
    let appointment_id: Uuid = claimed.try_get("appointment_id")?;
    let patient_id: Option<Uuid> = claimed.try_get("patient_id").unwrap_or_default();
    let remind_at: chrono::DateTime<chrono::Utc> = claimed.try_get("remind_at")?;
    let body: String = claimed.try_get("body")?;
    let notification_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id)
           VALUES ($1, 'appointment_reminder', 'Appointment reminder', $2, 'appointment', $3, $4)
           RETURNING id"#,
    )
    .bind(user_id)
    .bind(body)
    .bind(appointment_id)
    .bind(patient_id)
    .fetch_one(&mut *tx)
    .await?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "deliver_appointment_reminder",
            None,
            "appointment",
            Some(appointment_id),
            serde_json::json!({
                "reminder_id": reminder_id,
                "recipient_id": user_id,
                "remind_at": remind_at,
                "notification_id": notification_id,
            }),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(PendingAppointmentNotification {
        id: notification_id,
        user_id,
        appointment_id: Some(appointment_id),
    }))
}

pub fn spawn_appointment_reminder_delivery_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            APPOINTMENT_REMINDER_DELIVERY_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let delivered = run_appointment_reminder_delivery_once(&state).await;
            if delivered > 0 {
                tracing::info!(delivered, "Appointment reminders delivered");
            }
        }
    });
}

/// One of the caller's own interpreter reports, as its author reads it:
/// the hours, the visit's date and time, the review decision with its note
/// (the reason when returned) and the author's own text. Nothing of the
/// appointment card (title, place, briefing, patient) is part of it.
fn own_interpreter_report_json(
    row: &sqlx::postgres::PgRow,
    appointment_access: bool,
) -> serde_json::Value {
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "appointment_id": row.try_get::<Uuid, _>("appointment_id").unwrap_or_default(),
        "interpreter_id": row.try_get::<Uuid, _>("interpreter_id").unwrap_or_default(),
        "hours": row.try_get::<rust_decimal::Decimal, _>("hours").map(|value| value.to_string()).unwrap_or_default(),
        "report_text": row.try_get::<Option<String>, _>("report_text").unwrap_or_default(),
        "approval_status": row.try_get::<String, _>("approval_status").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "approved_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "appointment_date": row.try_get::<chrono::NaiveDate, _>("appointment_date").map(|value| value.to_string()).unwrap_or_default(),
        "appointment_time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
        "appointment_time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
        "appointment_end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
        // Whether the author can still open the appointment (and change the
        // report there); without it the report is read-only.
        "appointment_access": appointment_access,
        "read_only": !appointment_access,
    })
}

/// The caller's own interpreter reports ("Hours and reports"), newest visit
/// first — also those on appointments the caller has since been taken off.
/// The author keeps reading the report it wrote; the appointment card, its
/// briefing and the patient follow the booking (QA coordinator decision
/// 2026-09-28, pending the owner's confirmation).
async fn list_my_reports(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::InterpretersHoursSubmit) {
        return e;
    }

    let rows = match sqlx::query(
        r#"SELECT ir.id, ir.appointment_id, ir.interpreter_id, ir.hours, ir.report_text,
                  ir.approval_status, ir.notes, ir.approved_at, ir.created_at,
                  a.date AS appointment_date, a.end_date, a.time_start, a.time_end,
                  a.interpreter_id AS appointment_interpreter_id, a.owner_user_id
           FROM interpreter_reports ir
           JOIN appointments a ON a.id = ir.appointment_id
           WHERE ir.interpreter_id = $1
           ORDER BY a.date DESC, a.time_start DESC NULLS LAST, ir.created_at DESC
           LIMIT 500"#,
    )
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list own interpreter reports");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    // The interpreter opens the appointment only while booked on it (or as
    // its owner); the team lead's team scope covers every visit with a report.
    let scope = access::AppointmentScope::for_role(auth.role);
    let items = rows
        .iter()
        .map(|row| {
            let appointment_access = scope.interpreter_team
                || scope.admits_directly(
                    auth.user_id,
                    row.try_get::<Option<Uuid>, _>("appointment_interpreter_id")
                        .unwrap_or_default(),
                    row.try_get::<Option<Uuid>, _>("owner_user_id")
                        .unwrap_or_default(),
                ) == Some(true);
            own_interpreter_report_json(row, appointment_access)
        })
        .collect::<Vec<_>>();
    Json(items).into_response()
}

/// The report of an appointment the caller can no longer open, for its
/// author: an interpreter taken off the visit keeps reading the latest
/// report it wrote there, read-only (changing it needs the booking, see
/// `submit_report`). Anyone else gets 403 as before.
async fn own_report_without_appointment_access(
    state: &AppState,
    auth: &AuthUser,
    apt_id: Uuid,
) -> axum::response::Response {
    match sqlx::query(
        r#"SELECT ir.id, ir.appointment_id, ir.interpreter_id, ir.hours, ir.report_text,
                  ir.approval_status, ir.notes, ir.approved_at, ir.created_at,
                  a.date AS appointment_date, a.end_date, a.time_start, a.time_end
           FROM interpreter_reports ir
           JOIN appointments a ON a.id = ir.appointment_id
           WHERE ir.appointment_id = $1
             AND ir.interpreter_id = $2
           ORDER BY ir.created_at DESC, ir.id DESC
           LIMIT 1"#,
    )
    .bind(apt_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Json(own_interpreter_report_json(&row, false)).into_response(),
        Ok(None) => err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, user_id = %auth.user_id, "load own interpreter report");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn get_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalView) {
        return e;
    }
    match can_access_appointment(&state, &auth, apt_id, None, None, None).await {
        Ok(true) => {}
        Ok(false) => return own_report_without_appointment_access(&state, &auth, apt_id).await,
        Err(resp) => return resp,
    }

    // An interpreter only reads their own report on the appointment so a newly
    // assigned interpreter never sees a prior interpreter's rejected report.
    let only_own_reports = auth.role == Role::Interpreter;
    match sqlx::query(
        r#"SELECT ir.id, ir.interpreter_id, ir.hours, ir.report_text, ir.approval_status,
                  ir.notes,
                  ir.approved_at, ir.billing_reversed_at, ir.created_at,
                  u.name AS interpreter_name,
                  approver.name AS approved_by_name
           FROM interpreter_reports ir
           JOIN users u ON u.id = ir.interpreter_id
           LEFT JOIN users approver ON approver.id = ir.approved_by
           WHERE ir.appointment_id = $1
             AND (NOT $2::boolean OR ir.interpreter_id = $3)
           ORDER BY ir.created_at DESC
           LIMIT 1"#,
    )
    .bind(apt_id)
    .bind(only_own_reports)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => {
            let report_id = row.try_get::<Uuid, _>("id").unwrap_or(apt_id);
            let approval_status = row
                .try_get::<String, _>("approval_status")
                .unwrap_or_default();
            let billing_reversed_at = row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("billing_reversed_at")
                .unwrap_or_default();
            let appointment_meta = sqlx::query(
                r#"SELECT order_id, date
                   FROM appointments
                   WHERE id = $1"#,
            )
            .bind(apt_id)
            .fetch_optional(&state.db)
            .await;

            let (order_id, appointment_date) = match appointment_meta {
                Ok(Some(meta)) => (
                    meta.try_get::<Option<Uuid>, _>("order_id")
                        .unwrap_or_default(),
                    meta.try_get::<chrono::NaiveDate, _>("date")
                        .unwrap_or_else(|_| berlin_today()),
                ),
                Ok(None) => (None, berlin_today()),
                Err(error) => {
                    tracing::error!(error = %error, appointment_id = %apt_id, "load appointment billing projection");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };

            let (billing_leistung_id, billing_sync_status, billing_service_key) =
                match load_interpreter_report_billing_projection(
                    &state,
                    report_id,
                    order_id,
                    appointment_date,
                    &approval_status,
                    billing_reversed_at.is_some(),
                )
                .await
                {
                    Ok(result) => result,
                    Err(error) => {
                        tracing::error!(error = %error, appointment_id = %apt_id, report_id = %report_id, "load interpreter billing projection");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                    }
                };

            Json(serde_json::json!({
                "id": report_id,
                "billing_reversed_at": billing_reversed_at.map(|value| value.to_rfc3339()),
                "interpreter_id": row.try_get::<Uuid, _>("interpreter_id").unwrap_or(auth.user_id),
                "interpreter_name": row.try_get::<String, _>("interpreter_name").unwrap_or_default(),
                "hours": row.try_get::<rust_decimal::Decimal, _>("hours").map(|value| value.to_string()).unwrap_or_default(),
                "report_text": row.try_get::<Option<String>, _>("report_text").unwrap_or_default(),
                "approval_status": approval_status,
                "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                "approved_by_name": row.try_get::<Option<String>, _>("approved_by_name").unwrap_or_default(),
                "approved_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "billing_leistung_id": billing_leistung_id.map(|value| value.to_string()),
                "billing_sync_status": billing_sync_status,
                "billing_service_key": billing_service_key,
            }))
            .into_response()
        }
        Ok(None) => Json(serde_json::Value::Null).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "get report");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn approve_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsReportApprove) {
        return e;
    }
    let review_note = match approve_report_note(&body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let expected_hours = match approve_report_expected_hours(&body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let in_scope = if auth.role == Role::PatientManager {
        can_change_appointment(&state, &auth, apt_id, None, None, None).await
    } else {
        can_access_appointment(&state, &auth, apt_id, None, None, None).await
    };
    match in_scope {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "approve report: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let (appointment_status, appointment_date) = match sqlx::query_as::<
        _,
        (String, chrono::NaiveDate),
    >(
        "SELECT status, COALESCE(end_date, date) FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Appointment not found"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock appointment for report approval");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if !matches!(
        appointment_status.as_str(),
        "confirmed" | "in_progress" | "completed"
    ) {
        return report_status_not_open(
            apt_id,
            &appointment_status,
            "Reports can only be approved for confirmed, in-progress or completed appointments",
        );
    }
    if let Err(resp) = ensure_report_not_before_appointment_date(
        apt_id,
        appointment_date,
        "Interpreter reports cannot be approved before the appointment date",
    ) {
        return resp;
    }
    let report_id = match sqlx::query_as::<_, (Uuid, Uuid, rust_decimal::Decimal)>(
        r#"SELECT id, interpreter_id, hours
           FROM interpreter_reports
           WHERE appointment_id = $1
             AND approval_status = 'pending'
           ORDER BY created_at DESC, id DESC
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some((report_id, interpreter_id, hours))) => {
            if let Err(resp) = ensure_not_own_report(apt_id, report_id, interpreter_id, &auth) {
                return resp;
            }
            // The interpreter changed the pending report after the reviewer
            // opened it: the reviewer decides on the hours on the screen.
            if expected_hours.is_some_and(|expected| expected != hours) {
                return err_with_details(
                    StatusCode::CONFLICT,
                    "The report was changed after it was opened; check the hours again",
                    serde_json::json!({
                        "code": INTERPRETER_REPORT_CHANGED_CODE,
                        "appointment_id": apt_id,
                        "report_id": report_id,
                        "hours": hours.normalize().to_string(),
                    }),
                );
            }
            report_id
        }
        Ok(None) => return err(StatusCode::NOT_FOUND, "No pending report"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock pending report for approval");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let result = sqlx::query(
        r#"UPDATE interpreter_reports
           SET approval_status = 'approved',
               approved_by = $2,
               approved_at = now(),
               notes = COALESCE($3, notes)
           WHERE id = $1
             AND approval_status = 'pending'"#,
    )
    .bind(report_id)
    .bind(auth.user_id)
    .bind(review_note)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::CONFLICT, "Report is no longer pending"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "approve report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let notifications = match insert_interpreter_work_notifications(
        &mut tx,
        InterpreterWorkNotice::ReportApproved,
        apt_id,
        Some(report_id),
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "notify interpreter about approval");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "approve report: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "approve_interpreter_report",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "report_id": report_id,
            "from": "pending",
            "to": "approved",
        }),
    ));
    publish_interpreter_work_notifications(&state, apt_id, &notifications).await;
    crate::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "approve_interpreter_report",
            "report_id": report_id,
        }),
    )
    .await;

    let sync_summary = match sync_interpreter_report_billing_candidates(&state, Some(apt_id)).await
    {
        Ok(summary) => Some(summary),
        Err(error) => {
            tracing::error!(
                error = %error,
                appointment_id = %apt_id,
                report_id = %report_id,
                "post-approval interpreter billing sync failed; scheduler will retry"
            );
            None
        }
    };
    tracing::info!(
        by = %auth.user_id,
        apt = %apt_id,
        report_id = %report_id,
        leistungen_created = sync_summary
            .map(|summary| summary.leistungen_created)
            .unwrap_or_default(),
        planned_lines_consumed = sync_summary
            .map(|summary| summary.planned_lines_consumed)
            .unwrap_or_default(),
        "Report approved"
    );
    Json(serde_json::json!({
        "ok": true,
        "report_id": report_id,
        "billing_sync_deferred": sync_summary.is_none(),
    }))
    .into_response()
}

async fn reject_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(apt_id): Path<Uuid>,
    Json(body): Json<RejectReport>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsReportApprove) {
        return e;
    }
    let in_scope = if auth.role == Role::PatientManager {
        can_change_appointment(&state, &auth, apt_id, None, None, None).await
    } else {
        can_access_appointment(&state, &auth, apt_id, None, None, None).await
    };
    match in_scope {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    // The interpreter has to know what to change: a report goes back only
    // with a reason, which the interpreter reads in the notification and in
    // the report (QA 2026-11-10, D-18).
    let Some(reason) = body
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
    else {
        return err_with_details(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A reason is required to return an interpreter report for revision",
            serde_json::json!({ "code": INTERPRETER_REPORT_REJECTION_REASON_REQUIRED_CODE }),
        );
    };
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "reject report: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let report_id = match sqlx::query_as::<_, (Uuid, Uuid)>(
        r#"SELECT id, interpreter_id
           FROM interpreter_reports
           WHERE appointment_id = $1
             AND approval_status = 'pending'
           ORDER BY created_at DESC, id DESC
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(apt_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some((report_id, interpreter_id))) => {
            if let Err(resp) = ensure_not_own_report(apt_id, report_id, interpreter_id, &auth) {
                return resp;
            }
            report_id
        }
        Ok(None) => return err(StatusCode::NOT_FOUND, "No pending report"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, "lock pending report for rejection");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let result = sqlx::query(
        r#"UPDATE interpreter_reports
           SET approval_status = 'rejected',
               approved_by = $2,
               approved_at = now(),
               notes = $3
           WHERE id = $1
             AND approval_status = 'pending'"#,
    )
    .bind(report_id)
    .bind(auth.user_id)
    .bind(&reason)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(StatusCode::CONFLICT, "Report is no longer pending"),
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "reject report");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let notifications = match insert_interpreter_work_notifications(
        &mut tx,
        InterpreterWorkNotice::ReportRejected,
        apt_id,
        Some(report_id),
        auth.user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "notify interpreter about rejection");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, appointment_id = %apt_id, report_id = %report_id, "reject report: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "reject_interpreter_report",
        Some(auth.user_id),
        "appointment",
        Some(apt_id),
        serde_json::json!({
            "report_id": report_id,
            "from": "pending",
            "to": "rejected",
        }),
    ));
    publish_interpreter_work_notifications(&state, apt_id, &notifications).await;
    crate::realtime::publish_appointment_event(
        &state,
        Some(auth.user_id),
        "appointment.updated",
        apt_id,
        serde_json::json!({
            "action": "reject_interpreter_report",
            "report_id": report_id,
        }),
    )
    .await;
    Json(serde_json::json!({"ok": true, "report_id": report_id})).into_response()
}

async fn ensure_checklist_access(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
) -> Result<(), axum::response::Response> {
    // The assistant reaches this from the checklist's read route only.
    if auth.role.has_full_access() || matches!(auth.role, Role::PatientManager | Role::CeoAssistant)
    {
        return Ok(());
    }

    if auth.role != Role::Concierge {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let row = sqlx::query("SELECT appointment_type FROM appointments WHERE id = $1")
        .bind(appointment_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to validate checklist access");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate checklist access",
            )
        })?;

    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Appointment not found"));
    };

    let appointment_type: String = row.try_get("appointment_type").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate checklist access",
        )
    })?;

    if appointment_type == "non_medical" {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "Checklist is only available for non-medical concierge appointments",
        ))
    }
}

async fn load_appointment_communication_context(
    state: &AppState,
    appointment_id: Uuid,
) -> Result<Option<AppointmentCommunicationContext>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT id, patient_id, provider_id, doctor_id, appointment_type, interpreter_id,
                  owner_user_id
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load appointment communication context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment communication access",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(AppointmentCommunicationContext {
        appointment_id: row.try_get::<Uuid, _>("id").unwrap_or(appointment_id),
        patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
        provider_id: row
            .try_get::<Option<Uuid>, _>("provider_id")
            .unwrap_or_default(),
        doctor_id: row
            .try_get::<Option<Uuid>, _>("doctor_id")
            .unwrap_or_default(),
        appointment_type: row
            .try_get::<String, _>("appointment_type")
            .unwrap_or_default(),
        interpreter_id: row
            .try_get::<Option<Uuid>, _>("interpreter_id")
            .unwrap_or_default(),
        owner_user_id: row
            .try_get::<Option<Uuid>, _>("owner_user_id")
            .unwrap_or_default(),
    }))
}

async fn ensure_appointment_communication_access(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
    manage: bool,
) -> Result<AppointmentCommunicationContext, axum::response::Response> {
    let Some(context) = load_appointment_communication_context(state, appointment_id).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Appointment not found"));
    };

    match appointment_in_scope(
        state,
        auth,
        appointment_id,
        Some(context.patient_id),
        context.interpreter_id,
        context.owner_user_id,
        if manage {
            access::AppointmentAccess::Change
        } else {
            access::AppointmentAccess::Read
        },
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => return Err(resp),
    }

    if is_blocked_slot(auth, &context.appointment_type) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Blocked medical slots do not expose communication details",
        ));
    }

    if manage
        && !matches!(
            auth.role,
            Role::Ceo | Role::PatientManager | Role::TeamleadInterpreter | Role::Concierge
        )
    {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    Ok(context)
}

async fn load_active_patient_role_users(
    state: &AppState,
    patient_id: Uuid,
    role: &str,
) -> Result<Vec<Uuid>, axum::response::Response> {
    sqlx::query(
        r#"SELECT u.id
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = $2
           ORDER BY u.name"#,
    )
    .bind(patient_id)
    .bind(role)
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.into_iter()
            .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
            .collect::<Vec<_>>()
    })
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, role = role, "Failed to load patient role users");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient role users",
        )
    })
}

async fn insert_checklist_item(
    state: &AppState,
    appointment_id: Uuid,
    phase: &str,
    item_text: &str,
    sort_order: i32,
) -> Result<(), axum::response::Response> {
    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap checklist: begin tx");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment checklist item",
        )
    })?;
    let status = sqlx::query_scalar::<_, String>(
        "SELECT status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "lock appointment for checklist bootstrap");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment checklist item",
        )
    })?;
    let Some(status) = status else {
        return Ok(());
    };
    if matches!(status.as_str(), "completed" | "cancelled") {
        return Ok(());
    }

    let existing = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM appointment_checklists
           WHERE appointment_id = $1
             AND phase = $2
             AND item_text = $3
             AND NOT is_completed
           ORDER BY created_at DESC, id DESC
           LIMIT 1"#,
    )
    .bind(appointment_id)
    .bind(phase)
    .bind(item_text)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, phase = phase, "check existing appointment checklist item");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment checklist item",
        )
    })?;
    if existing.is_none() {
        sqlx::query(
            r#"INSERT INTO appointment_checklists (
                    appointment_id, phase, item_text, sort_order
               ) VALUES ($1, $2, $3, $4)"#,
        )
        .bind(appointment_id)
        .bind(phase)
        .bind(item_text)
        .bind(sort_order)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, phase = phase, "create appointment checklist item");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create appointment checklist item",
            )
        })?;
    }
    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap checklist: commit");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create appointment checklist item",
        )
    })
}

#[allow(clippy::too_many_arguments)]
async fn insert_task_record(
    state: &AppState,
    title: &str,
    description: Option<String>,
    assigned_to: Uuid,
    assigned_by: Uuid,
    patient_id: Uuid,
    appointment_id: Uuid,
    due_date: Option<chrono::DateTime<chrono::Utc>>,
    priority: &str,
    allow_terminal_appointment: bool,
) -> Result<(), axum::response::Response> {
    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap task: begin tx");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
    })?;
    let status = sqlx::query_scalar::<_, String>(
        "SELECT status FROM appointments WHERE id = $1 FOR UPDATE",
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "lock appointment for task bootstrap");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
    })?;
    let Some(status) = status else {
        return Ok(());
    };
    if !allow_terminal_appointment && matches!(status.as_str(), "completed" | "cancelled") {
        return Ok(());
    }

    // Generated appointment tasks carry the appointment's order, so the work
    // center links back to it and their expenses land on the order.
    let updated = sqlx::query(
        r#"UPDATE tasks
           SET description = $4,
               due_date = $5,
               priority = $6,
               assigned_by = $7,
               order_id = COALESCE(
                   order_id,
                   (SELECT appointment.order_id FROM appointments appointment WHERE appointment.id = $1)
               ),
               updated_at = now()
           WHERE appointment_id = $1
             AND assigned_to = $2
             AND title = $3
             AND status NOT IN ('completed', 'cancelled')"#,
    )
    .bind(appointment_id)
    .bind(assigned_to)
    .bind(title)
    .bind(&description)
    .bind(due_date)
    .bind(priority)
    .bind(assigned_by)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, assigned_to = %assigned_to, "reuse appointment task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
    })?;
    if updated.rows_affected() == 0 {
        sqlx::query(
            r#"INSERT INTO tasks (
                    title, description, assigned_to, assigned_by, patient_id, appointment_id,
                    order_id, due_date, priority
               ) VALUES (
                    $1, $2, $3, $4, $5, $6,
                    (SELECT appointment.order_id FROM appointments appointment WHERE appointment.id = $6),
                    $7, $8
               )"#,
        )
        .bind(title)
        .bind(description)
        .bind(assigned_to)
        .bind(assigned_by)
        .bind(patient_id)
        .bind(appointment_id)
        .bind(due_date)
        .bind(priority)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, assigned_to = %assigned_to, "create appointment task");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
        })?;
    }
    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap task: commit");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create task")
    })
}

const INTERPRETER_ASSIGNMENT_TASK_PREFIX: &str = "Подобрать переводчика:";

/// Keeps a Work Center task for `TeamleadInterpreter` in lockstep with an
/// appointment that needs an interpreter (`interpreter_needed == true` and
/// `interpreter_id.is_none()`): creates or updates the open task when needed,
/// and automatically completes/cancels it once an interpreter is assigned or no
/// longer required.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn sync_interpreter_assignment_task(
    state: &AppState,
    appointment_id: Uuid,
    patient_id: Uuid,
    order_id: Option<Uuid>,
    title: &str,
    date: chrono::NaiveDate,
    interpreter_needed: bool,
    interpreter_id: Option<Uuid>,
    actor_id: Uuid,
) {
    let appointment_is_terminal = if interpreter_needed && interpreter_id.is_none() {
        sqlx::query_scalar::<_, String>("SELECT status FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .is_some_and(|status| matches!(status.as_str(), "completed" | "cancelled"))
    } else {
        false
    };
    if !interpreter_needed || interpreter_id.is_some() || appointment_is_terminal {
        let target_status = if interpreter_id.is_some() {
            "completed"
        } else {
            "cancelled"
        };
        let _ = sqlx::query(
            r#"UPDATE tasks
               SET status = $2,
                   completed_at = CASE WHEN $2 = 'completed' THEN COALESCE(completed_at, now()) ELSE completed_at END,
                   updated_at = now()
               WHERE appointment_id = $1
                 AND title LIKE $3
                 AND status NOT IN ('completed', 'cancelled')
                 AND deleted_at IS NULL"#,
        )
        .bind(appointment_id)
        .bind(target_status)
        .bind(format!("{INTERPRETER_ASSIGNMENT_TASK_PREFIX}%"))
        .execute(&state.db)
        .await;
        return;
    }

    // The team lead assigned to the patient takes the search, then the team
    // lead who scheduled the visit; only without either the oldest active
    // team lead (QA T2-31: an arbitrary team lead got the task).
    let assignee_id: Uuid = sqlx::query_scalar(
        r#"SELECT teamlead.id
           FROM users teamlead
           WHERE teamlead.role = 'teamlead_interpreter'
             AND teamlead.is_active = true
           ORDER BY EXISTS (
                        SELECT 1
                        FROM patient_assignments assignment
                        WHERE assignment.patient_id = $1
                          AND assignment.user_id = teamlead.id
                          AND assignment.revoked_at IS NULL
                    ) DESC,
                    teamlead.id = $2 DESC,
                    teamlead.created_at ASC,
                    teamlead.id ASC
           LIMIT 1"#,
    )
    .bind(patient_id)
    .bind(actor_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .unwrap_or(actor_id);

    let trimmed = title.trim();
    let task_title = format!(
        "{INTERPRETER_ASSIGNMENT_TASK_PREFIX} {} ({})",
        if trimmed.is_empty() {
            "Визит"
        } else {
            trimmed
        },
        date.format("%d.%m.%Y")
    );
    let due_date = crate::app_time::from_local(date.and_hms_opt(9, 0, 0).unwrap_or_default());

    let updated = sqlx::query(
        r#"UPDATE tasks
           SET title = $2,
               due_date = $3,
               order_id = COALESCE(order_id, $4, (SELECT order_id FROM appointments WHERE id = $1)),
               updated_at = now()
           WHERE appointment_id = $1
             AND title LIKE $5
             AND status NOT IN ('completed', 'cancelled')
             AND deleted_at IS NULL"#,
    )
    .bind(appointment_id)
    .bind(&task_title)
    .bind(due_date)
    .bind(order_id)
    .bind(format!("{INTERPRETER_ASSIGNMENT_TASK_PREFIX}%"))
    .execute(&state.db)
    .await;

    if matches!(updated, Ok(res) if res.rows_affected() > 0) {
        return;
    }

    let inserted_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO tasks (
               title, assigned_to, assigned_by, patient_id, appointment_id, order_id,
               due_date, priority, task_scope, task_kind, task_audience
           ) VALUES (
               $1, $2, $3, $4, $5,
               COALESCE($6, (SELECT order_id FROM appointments WHERE id = $5)),
               $7, 'high', 'general', 'task', 'internal'
           )
           RETURNING id"#,
    )
    .bind(&task_title)
    .bind(assignee_id)
    .bind(actor_id)
    .bind(patient_id)
    .bind(appointment_id)
    .bind(order_id)
    .bind(due_date)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    if let Some(task_id) = inserted_id {
        crate::realtime::publish_concierge_operational_task_event(
            state,
            Some(actor_id),
            "concierge_operational_item.created",
            task_id,
            assignee_id,
            serde_json::json!({
                "assigned_to": assignee_id,
                "patient_id": patient_id,
                "order_id": order_id,
                "appointment_id": appointment_id,
            }),
        )
        .await;
        if assignee_id != actor_id
            && let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   VALUES ($1, 'operational_task_assigned', 'New task', $2, 'concierge_task', $3)
                   RETURNING id"#,
            )
            .bind(assignee_id)
            .bind(&task_title)
            .bind(task_id)
            .fetch_one(&state.db)
            .await
        {
            crate::realtime::publish_notification_event(
                state,
                assignee_id,
                "notification.created",
                Some(notification_id),
                serde_json::json!({
                    "entity_type": "concierge_task",
                    "entity_id": task_id,
                }),
            )
            .await;
        }
    }
}

pub(crate) async fn complete_interpreter_assignment_tasks_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    if appointment_ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        r#"UPDATE tasks
           SET status = 'completed',
               completed_at = COALESCE(completed_at, now()),
               updated_at = now()
           WHERE appointment_id = ANY($1)
             AND title LIKE $2
             AND status NOT IN ('completed', 'cancelled')
             AND deleted_at IS NULL"#,
    )
    .bind(appointment_ids)
    .bind(format!("{INTERPRETER_ASSIGNMENT_TASK_PREFIX}%"))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn berlin_today() -> chrono::NaiveDate {
    crate::app_time::today()
}

/// Default lead times of the automatic concierge preparation: the concierge is
/// reminded a day before the service and prepares it until two hours before.
/// Admins change them in the system settings.
const DEFAULT_CONCIERGE_REMINDER_LEAD_HOURS: i64 = 24;
const DEFAULT_CONCIERGE_PREP_LEAD_HOURS: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ConciergeLeadTimes {
    reminder_hours: i64,
    prep_hours: i64,
}

impl Default for ConciergeLeadTimes {
    fn default() -> Self {
        Self {
            reminder_hours: DEFAULT_CONCIERGE_REMINDER_LEAD_HOURS,
            prep_hours: DEFAULT_CONCIERGE_PREP_LEAD_HOURS,
        }
    }
}

async fn load_concierge_lead_times<'e, E>(executor: E) -> ConciergeLeadTimes
where
    E: sqlx::PgExecutor<'e>,
{
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT key, value::text
           FROM system_settings
           WHERE key IN ('concierge_reminder_lead_hours', 'concierge_prep_lead_hours')"#,
    )
    .fetch_all(executor)
    .await
    .unwrap_or_else(|error| {
        tracing::warn!(error = %error, "load concierge lead times; using defaults");
        Vec::new()
    });
    let mut leads = ConciergeLeadTimes::default();
    for (key, value) in rows {
        let Some(hours) = value
            .trim_matches('"')
            .parse::<i64>()
            .ok()
            .filter(|hours| (0..=336).contains(hours))
        else {
            continue;
        };
        match key.as_str() {
            "concierge_reminder_lead_hours" => leads.reminder_hours = hours,
            "concierge_prep_lead_hours" => leads.prep_hours = hours,
            _ => {}
        }
    }
    leads
}

/// When the "Upcoming concierge service" reminder and the preparation task
/// of a concierge service are due: their lead time before the service start
/// (09:00 without a start time). A service booked at short notice is not
/// given a due time in the past; neither falls after the service start.
fn concierge_preparation_due(
    date: chrono::NaiveDate,
    time_start: Option<chrono::NaiveTime>,
    leads: ConciergeLeadTimes,
    now: chrono::DateTime<chrono::Utc>,
) -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
    let start = appointment_due_at(date, time_start, 9);
    let earliest = now.min(start);
    let reminder_at = (start - chrono::Duration::hours(leads.reminder_hours)).max(earliest);
    let prep_due = (start - chrono::Duration::hours(leads.prep_hours)).max(earliest);
    (reminder_at, prep_due)
}

/// Receipts are collected once the non-medical service is over: the task is
/// due at 18:00 on the service day, or when a later service ends.
fn concierge_receipts_due_at(
    date: chrono::NaiveDate,
    time_end: Option<chrono::NaiveTime>,
) -> chrono::DateTime<chrono::Utc> {
    let evening = chrono::NaiveTime::from_hms_opt(18, 0, 0).unwrap_or_default();
    let due_time = time_end.filter(|end| *end > evening).unwrap_or(evening);
    appointment_due_at(date, Some(due_time), 18)
}

fn appointment_due_at(
    date: chrono::NaiveDate,
    time_start: Option<chrono::NaiveTime>,
    fallback_hour: u32,
) -> chrono::DateTime<chrono::Utc> {
    let default_hour = if fallback_hour < 24 { fallback_hour } else { 9 };
    let default_time = chrono::NaiveTime::from_hms_opt(default_hour, 0, 0).unwrap_or_default();
    crate::app_time::from_local(date.and_time(time_start.unwrap_or(default_time)))
}

#[allow(clippy::too_many_arguments)]
async fn bootstrap_concierge_workflow(
    state: &AppState,
    assigned_by: Uuid,
    appointment_id: Uuid,
    patient_id: Uuid,
    title: &str,
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
) -> Result<(), axum::response::Response> {
    let concierges = load_active_patient_role_users(state, patient_id, "concierge").await?;
    if concierges.is_empty() {
        return Ok(());
    }

    for (index, (phase, item_text)) in CONCIERGE_CHECKLIST_ITEMS.into_iter().enumerate() {
        insert_checklist_item(state, appointment_id, phase, item_text, index as i32 + 1).await?;
    }

    let leads = load_concierge_lead_times(&state.db).await;
    let (reminder_at, prep_due) =
        concierge_preparation_due(date, time_start, leads, chrono::Utc::now());
    let followup_due = concierge_receipts_due_at(appointment_last_day(date, end_date), time_end);

    for concierge_id in concierges {
        create_reminder_record(
            state,
            appointment_id,
            concierge_id,
            reminder_at,
            format!("Upcoming concierge service: {title}"),
            Some(format!(
                "Prepare non-medical support for appointment on {date}"
            )),
        )
        .await?;

        insert_task_record(
            state,
            &format!("Coordinate concierge service: {title}"),
            Some(
                "Confirm provider details, logistics and patient-facing service delivery"
                    .to_string(),
            ),
            concierge_id,
            assigned_by,
            patient_id,
            appointment_id,
            Some(prep_due),
            "high",
            false,
        )
        .await?;

        insert_task_record(
            state,
            &format!("Collect concierge receipts: {title}"),
            Some("Gather confirmations and receipts after the non-medical service".to_string()),
            concierge_id,
            assigned_by,
            patient_id,
            appointment_id,
            Some(followup_due),
            "normal",
            false,
        )
        .await?;
    }

    Ok(())
}

async fn close_auto_concierge_artifacts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
    completed_by: Uuid,
) -> Result<ClosedAppointmentArtifacts, axum::response::Response> {
    let checklist_texts: Vec<String> = CONCIERGE_CHECKLIST_ITEMS
        .iter()
        .map(|(_, text)| (*text).to_string())
        .collect();
    sqlx::query(
        r#"UPDATE appointment_checklists
           SET is_completed = true,
               closed_reason = 'concierge_workflow_closed',
               completed_by = COALESCE(completed_by, $3),
               completed_at = COALESCE(completed_at, now())
           WHERE appointment_id = ANY($1)
             AND item_text = ANY($2)
             AND NOT is_completed"#,
    )
    .bind(appointment_ids)
    .bind(&checklist_texts)
    .bind(completed_by)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "close autogenerated concierge checklists");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    let mut artifacts = cancel_open_appointment_tasks_in_tx(
        tx,
        appointment_ids,
        Some(&[
            CONCIERGE_COORDINATE_TASK_PREFIX,
            CONCIERGE_RECEIPTS_TASK_PREFIX,
        ]),
        completed_by,
        "concierge_workflow_closed",
    )
    .await?;

    sqlx::query(
        r#"UPDATE reminders
           SET is_completed = true,
               closed_reason = 'concierge_workflow_closed',
               completed_at = COALESCE(completed_at, now())
           WHERE appointment_id = ANY($1)
             AND NOT is_completed
             AND title LIKE ($2 || '%')"#,
    )
    .bind(appointment_ids)
    .bind(CONCIERGE_REMINDER_PREFIX)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "close autogenerated concierge reminders");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    // Q4 (owner decision 2026-09-28): staff and portal services survive,
    // automatic ones are cancelled through their task, partner bookings are
    // flagged for a decision and their concierge is notified.
    let closed_services =
        crate::services::concierge_service_tasks::close_services_of_closed_appointments_in_tx(
            tx,
            appointment_ids,
            completed_by,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "close autogenerated concierge services");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    artifacts
        .checklist_changes
        .extend(closed_services.checklist_changes);
    artifacts
        .booking_decision_notifications
        .extend(closed_services.decision_notifications);

    Ok(artifacts)
}

#[allow(clippy::too_many_arguments)]
async fn reconcile_auto_concierge_schedule_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_id: Uuid,
    provider_id: Option<Uuid>,
    title: &str,
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    reactivate_service: bool,
    actor_id: Uuid,
) -> Result<(), axum::response::Response> {
    let leads = load_concierge_lead_times(&mut **tx).await;
    let (reminder_at, prep_due) =
        concierge_preparation_due(date, time_start, leads, chrono::Utc::now());
    let followup_due = concierge_receipts_due_at(appointment_last_day(date, end_date), time_end);
    let starts_at = time_start.map(|value| appointment_due_at(date, Some(value), 9));
    let ends_at = time_end
        .map(|value| appointment_due_at(appointment_last_day(date, end_date), Some(value), 18));

    sqlx::query(
        r#"UPDATE tasks
           SET title = CASE
                   WHEN title LIKE ($2 || '%') THEN $4
                   ELSE $5
               END,
               due_date = CASE
                   WHEN title LIKE ($2 || '%') THEN $6
                   ELSE $7
               END,
               starts_at = CASE
                   WHEN starts_at IS NOT NULL
                    AND CASE WHEN title LIKE ($2 || '%') THEN $6 ELSE $7 END IS NOT NULL
                    AND starts_at >= CASE WHEN title LIKE ($2 || '%') THEN $6 ELSE $7 END
                   THEN NULL
                   ELSE starts_at
               END,
               updated_at = now()
           WHERE appointment_id = $1
             AND task_kind = 'task'
             AND status NOT IN ('completed', 'cancelled')
             AND (
                    title LIKE ($2 || '%')
                 OR title LIKE ($3 || '%')
             )"#,
    )
    .bind(appointment_id)
    .bind(CONCIERGE_COORDINATE_TASK_PREFIX)
    .bind(CONCIERGE_RECEIPTS_TASK_PREFIX)
    .bind(format!("{CONCIERGE_COORDINATE_TASK_PREFIX} {title}"))
    .bind(format!("{CONCIERGE_RECEIPTS_TASK_PREFIX} {title}"))
    .bind(prep_due)
    .bind(followup_due)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "reschedule autogenerated concierge tasks");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    sqlx::query(
        r#"UPDATE reminders
           SET title = $3,
               remind_at = $4,
               sent_at = CASE WHEN $4 > now() THEN NULL ELSE sent_at END,
               description = $5
           WHERE appointment_id = $1
             AND NOT is_completed
             AND title LIKE ($2 || '%')"#,
    )
    .bind(appointment_id)
    .bind(CONCIERGE_REMINDER_PREFIX)
    .bind(format!("{CONCIERGE_REMINDER_PREFIX} {title}"))
    .bind(reminder_at)
    .bind(format!(
        "Prepare non-medical support for appointment on {date}"
    ))
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "reschedule autogenerated concierge reminders");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    // The automatic service reopens through its task (Q1); its schedule
    // follows the appointment.
    if reactivate_service {
        crate::services::concierge_service_tasks::reactivate_automatic_services_in_tx(
            tx,
            appointment_id,
            actor_id,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, "reactivate autogenerated concierge service");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    }
    sqlx::query(
        r#"UPDATE concierge_services
           SET provider_id = $2,
               title = $3,
               starts_at = $4,
               ends_at = $5,
               updated_at = now()
           WHERE appointment_id = $1
             AND request_source = 'appointment_bootstrap'
             AND status <> 'completed'"#,
    )
    .bind(appointment_id)
    .bind(provider_id)
    .bind(title)
    .bind(starts_at)
    .bind(ends_at)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "reschedule autogenerated concierge service");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn bootstrap_non_medical_artifacts(
    state: &AppState,
    assigned_by: Uuid,
    appointment_id: Uuid,
    patient_id: Uuid,
    provider_id: Option<Uuid>,
    title: &str,
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    reactivate_service: bool,
) -> Result<(), axum::response::Response> {
    // Serialize per-appointment artifact bootstrap in memory first so we never
    // hold a PostgreSQL transaction open while calling helpers that acquire
    // additional connections from `&state.db` (avoids 20-conn pool deadlock).
    let _artifact_lock = state
        .keyed_locks
        .lock(format!("appointment-artifact:{appointment_id}"))
        .await;

    let mut bootstrap_error = bootstrap_concierge_workflow(
        state,
        assigned_by,
        appointment_id,
        patient_id,
        title,
        date,
        end_date,
        time_start,
        time_end,
    )
    .await
    .err();
    if let Err(resp) = crate::routes::concierge_services::bootstrap_default_service(
        state,
        assigned_by,
        appointment_id,
    )
    .await
        && bootstrap_error.is_none()
    {
        bootstrap_error = Some(resp);
    }

    let mut guard = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap concierge artifacts: begin guard");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(appointment_artifact_lock_key(appointment_id))
        .execute(&mut *guard)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, "lock concierge artifact bootstrap");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    if let Err(resp) = reconcile_auto_concierge_schedule_in_tx(
        &mut guard,
        appointment_id,
        provider_id,
        title,
        date,
        end_date,
        time_start,
        time_end,
        reactivate_service,
        assigned_by,
    )
    .await
        && bootstrap_error.is_none()
    {
        bootstrap_error = Some(resp);
    }

    guard.commit().await.map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "bootstrap concierge artifacts: commit guard");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if let Some(resp) = bootstrap_error {
        Err(resp)
    } else {
        Ok(())
    }
}

async fn bootstrap_billing_handoff(
    state: &AppState,
    assigned_by: Uuid,
    appointment_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT patient_id, appointment_type, title
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load appointment for billing handoff");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load appointment for billing handoff",
        )
    })?;

    let Some(row) = row else {
        return Ok(());
    };

    let appointment_type: String = row.try_get("appointment_type").unwrap_or_default();
    if appointment_type != "non_medical" {
        return Ok(());
    }

    let patient_id: Uuid = row.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to decode billing handoff appointment",
        )
    })?;
    let title: String = row
        .try_get("title")
        .unwrap_or_else(|_| "Concierge service".to_string());

    let billing_user = sqlx::query(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role = 'billing'
           ORDER BY created_at
           LIMIT 1"#,
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load billing user");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load billing user")
    })?;

    let Some(billing_user) = billing_user else {
        return Ok(());
    };

    let billing_user_id: Uuid = billing_user.try_get("id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load billing user",
        )
    })?;

    let already_exists = sqlx::query(
        r#"SELECT 1
           FROM tasks
           WHERE appointment_id = $1
             AND assigned_to = $2
             AND title = $3
           LIMIT 1"#,
    )
    .bind(appointment_id)
    .bind(billing_user_id)
    .bind(format!("Billing handoff: {title}"))
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to check billing handoff task");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate billing handoff task",
        )
    })?;

    if already_exists.is_some() {
        return Ok(());
    }

    insert_task_record(
        state,
        &format!("Billing handoff: {title}"),
        Some(
            "Review concierge costs, confirmations and receipts after service completion"
                .to_string(),
        ),
        billing_user_id,
        assigned_by,
        patient_id,
        appointment_id,
        Some(chrono::Utc::now()),
        "normal",
        true,
    )
    .await
}

/// The concierge sees a medical appointment only as a blocked slot: its date,
/// time, type and status, without title, provider, doctor or care path.
pub(crate) fn is_blocked_slot(auth: &AuthUser, appointment_type: &str) -> bool {
    auth.role == Role::Concierge && appointment_type == "medical"
}

fn can_view_conflict_row(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    patient_denied: bool,
) -> bool {
    if patient_denied {
        return false;
    }
    let scope = access::AppointmentScope::for_role(auth.role);
    match scope.admits_directly(
        auth.user_id,
        row.try_get::<Option<Uuid>, _>("interpreter_id")
            .unwrap_or_default(),
        row.try_get::<Option<Uuid>, _>("owner_user_id")
            .unwrap_or_default(),
    ) {
        Some(decision) => decision,
        None => row
            .try_get::<bool, _>("caller_has_assignment")
            .unwrap_or(false),
    }
}

fn build_conflict_item_json(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    appointment_id: Uuid,
    patient_id: Uuid,
    patient_denied: bool,
) -> serde_json::Value {
    if can_view_conflict_row(auth, row, patient_denied) {
        let mut item = build_appointment_list_json(auth, row, appointment_id, patient_id);
        if let Some(object) = item.as_object_mut() {
            object.insert("is_redacted".to_string(), serde_json::json!(false));
        }
        return item;
    }

    serde_json::json!({
        "id": null,
        "title": "Resource unavailable",
        "date": row
            .try_get::<chrono::NaiveDate, _>("date")
            .map(|value| value.to_string())
            .unwrap_or_default(),
        "time_start": row
            .try_get::<Option<chrono::NaiveTime>, _>("time_start")
            .unwrap_or_default()
            .map(|value| value.format("%H:%M").to_string()),
        "time_end": row
            .try_get::<Option<chrono::NaiveTime>, _>("time_end")
            .unwrap_or_default()
            .map(|value| value.format("%H:%M").to_string()),
        "end_date": row
            .try_get::<Option<chrono::NaiveDate>, _>("end_date")
            .unwrap_or_default()
            .map(|value| value.to_string()),
        "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
        "type": null,
        "care_path_kind": null,
        "status": null,
        "location": null,
        "interpreter_response": null,
        "checklist_phase": "",
        "patient_id": null,
        "patient_name": null,
        "patient_pid": null,
        "provider_id": null,
        "provider_name": null,
        "doctor_id": null,
        "primary_doctor_name": null,
        "doctor_name": null,
        "additional_doctors": [],
        "owner_user_id": null,
        "owner_name": null,
        "owner_role": null,
        "interpreter_id": null,
        "interpreter_name": null,
        "recurrence_series_id": null,
        "recurrence_frequency": null,
        "recurrence_interval": null,
        "recurrence_count": null,
        "recurrence_until": null,
        "recurrence_end_mode": null,
        "recurrence_index": 0,
        "recurrence_series_size": 1,
        "is_blocked": true,
        "is_redacted": true,
        "visibility_mode": "resource_unavailable",
    })
}

/// Whether the caller may change the appointment (edit, reschedule, status,
/// interpreter, checklist, reminders, communication). It is the rule
/// `can_change_appointment` enforces, decided from the appointment row, on
/// top of the role's `appointments.edit` and the concierge's blocked medical
/// slot. The interpreter team lead's team context is a read scope, so a team
/// appointment of a patient it is not assigned to is not changeable.
/// `assigned_to_patient` is the caller's active assignment to the patient.
fn caller_can_edit_appointment(
    auth: &AuthUser,
    appointment_type: &str,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
    assigned_to_patient: bool,
) -> bool {
    if !auth.can(Capability::AppointmentsEdit) || is_blocked_slot(auth, appointment_type) {
        return false;
    }
    let scope = access::AppointmentScope::for_role(auth.role).for_change();
    scope
        .admits_directly(auth.user_id, interpreter_id, owner_user_id)
        .unwrap_or(scope.via_patient_assignment && assigned_to_patient)
}

/// Whether the caller may book or replace the interpreter of an appointment
/// it can open (`assign_interpreter`): everybody who may change the
/// appointment, and the interpreter team lead for every appointment of the
/// team's scope, where `can_edit` stays false (owner decision 2026-11-10).
fn caller_can_assign_interpreter(auth: &AuthUser, appointment_type: &str, can_edit: bool) -> bool {
    auth.can(Capability::AppointmentsAssignInterpreter)
        && !is_blocked_slot(auth, appointment_type)
        && (can_edit || auth.role == Role::TeamleadInterpreter)
}

/// List item of an appointment. The row carries `caller_has_assignment` (the
/// caller's active assignment to the patient) for `can_edit`.
fn build_appointment_list_json(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    appointment_id: Uuid,
    patient_id: Uuid,
) -> serde_json::Value {
    let appointment_type = row
        .try_get::<String, _>("appointment_type")
        .unwrap_or_default();
    let blocked = is_blocked_slot(auth, &appointment_type);
    let can_edit = caller_can_edit_appointment(
        auth,
        &appointment_type,
        row.try_get::<Option<Uuid>, _>("interpreter_id")
            .unwrap_or_default(),
        row.try_get::<Option<Uuid>, _>("owner_user_id")
            .unwrap_or_default(),
        row.try_get::<bool, _>("caller_has_assignment")
            .unwrap_or(false),
    );
    let can_assign_interpreter = caller_can_assign_interpreter(auth, &appointment_type, can_edit);
    let patient_name = format!(
        "{} {}",
        row.try_get::<String, _>("first_name").unwrap_or_default(),
        row.try_get::<String, _>("last_name").unwrap_or_default()
    );

    serde_json::json!({
        "id": appointment_id,
        "title": if blocked {
            "Blocked medical slot".to_string()
        } else {
            row.try_get::<String, _>("title").unwrap_or_default()
        },
        "date": row.try_get::<chrono::NaiveDate, _>("date").map(|v| v.to_string()).unwrap_or_default(),
        "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|v| v.format("%H:%M").to_string()),
        "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|v| v.format("%H:%M").to_string()),
        "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|v| v.to_string()),
        "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
        "type": appointment_type,
        "care_path_kind": if blocked { None::<String> } else { Some(row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string())) },
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "location": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("location").unwrap_or_default() },
        "interpreter_response": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_response").unwrap_or_default() },
        "checklist_phase": if blocked { String::new() } else { row.try_get::<String, _>("checklist_phase").unwrap_or_default() },
        "patient_id": patient_id,
        "patient_name": patient_name,
        "patient_pid": row.try_get::<String, _>("patient_code").unwrap_or_default(),
        "provider_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default() },
        "provider_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("provider_name").unwrap_or_default() },
        "doctor_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default() },
        "primary_doctor_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("primary_doctor_name").unwrap_or_default() },
        "doctor_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default() },
        "additional_doctors": if blocked { serde_json::json!([]) } else { row.try_get::<serde_json::Value, _>("additional_doctors").unwrap_or_else(|_| serde_json::json!([])) },
        "owner_user_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default() },
        "owner_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("owner_name").unwrap_or_default() },
        "owner_role": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("owner_role").unwrap_or_default() },
        "interpreter_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("interpreter_id").unwrap_or_default() },
        "interpreter_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_name").unwrap_or_default() },
        "interpreter_needed": if blocked { false } else { row.try_get::<bool, _>("interpreter_needed").unwrap_or(false) },
        "recurrence_series_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("recurrence_series_id").unwrap_or_default() },
        "recurrence_frequency": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("recurrence_frequency").unwrap_or_default() },
        "recurrence_interval": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_interval").unwrap_or_default() },
        "recurrence_count": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_count").unwrap_or_default() },
        "recurrence_until": if blocked { None::<String> } else { row.try_get::<Option<chrono::NaiveDate>, _>("recurrence_until").unwrap_or_default().map(|v| v.to_string()) },
        "recurrence_end_mode": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("recurrence_end_mode").unwrap_or_default() },
        "recurrence_index": if blocked { 0 } else { row.try_get::<i32, _>("recurrence_index").unwrap_or(0) },
        "recurrence_series_size": if blocked { 1 } else { row.try_get::<i64, _>("recurrence_series_size").map(|value| value as i32).unwrap_or(1) },
        "is_blocked": blocked,
        "visibility_mode": if blocked { "blocked" } else { "full" },
        "can_edit": can_edit,
        "can_assign_interpreter": can_assign_interpreter,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_appointment_detail_json(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    appointment_id: Uuid,
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    recurring_scope_preview: Vec<serde_json::Value>,
    recurring_lineage_history: Vec<serde_json::Value>,
    can_edit: bool,
) -> serde_json::Value {
    let appointment_type = row
        .try_get::<String, _>("appointment_type")
        .unwrap_or_default();
    let blocked = is_blocked_slot(auth, &appointment_type);
    let hide_series_siblings = blocked
        || auth.role == Role::Interpreter
        || (auth.role == Role::TeamleadInterpreter && !can_edit);
    let can_assign_interpreter = caller_can_assign_interpreter(auth, &appointment_type, can_edit);
    let patient_name = format!(
        "{} {}",
        row.try_get::<String, _>("first_name").unwrap_or_default(),
        row.try_get::<String, _>("last_name").unwrap_or_default()
    );

    serde_json::json!({
        "id": appointment_id,
        "title": if blocked { "Blocked medical slot".to_string() } else { row.try_get::<String, _>("title").unwrap_or_default() },
        "date": row.try_get::<chrono::NaiveDate, _>("date").map(|v| v.to_string()).unwrap_or_default(),
        "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|v| v.format("%H:%M").to_string()),
        "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|v| v.format("%H:%M").to_string()),
        "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|v| v.to_string()),
        "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
        "type": appointment_type,
        "care_path_kind": if blocked { None::<String> } else { Some(row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string())) },
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "location": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("location").unwrap_or_default() },
        "category": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("category").unwrap_or_default() },
        "interpreter_id": if blocked { None::<Uuid> } else { interpreter_id },
        "interpreter_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_name").unwrap_or_default() },
        "interpreter_needed": if blocked { false } else { row.try_get::<bool, _>("interpreter_needed").unwrap_or(false) },
        "interpreter_response": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_response").unwrap_or_default() },
        "interpreter_response_comment": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_response_comment").unwrap_or_default() },
        "interpreter_state_at": if blocked { None::<String> } else { row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("interpreter_state_at").unwrap_or_default().map(|v| v.to_rfc3339()) },
        "checklist_phase": if blocked { String::new() } else { row.try_get::<String, _>("checklist_phase").unwrap_or_default() },
        "preparation_notes": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("preparation_notes").unwrap_or_default() },
        "followup_notes": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("followup_notes").unwrap_or_default() },
        "notes": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("notes").unwrap_or_default() },
        "patient_plan_text": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("patient_plan_text").unwrap_or_default() },
        "patient_preparation_note": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("patient_preparation_note").unwrap_or_default() },
        "patient_id": patient_id,
        "patient_name": patient_name,
        "patient_pid": row.try_get::<String, _>("patient_code").unwrap_or_default(),
        "provider_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default() },
        "provider_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("provider_name").unwrap_or_default() },
        "doctor_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default() },
        "primary_doctor_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("primary_doctor_name").unwrap_or_default() },
        "doctor_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default() },
        "additional_doctors": if blocked { serde_json::json!([]) } else { row.try_get::<serde_json::Value, _>("additional_doctors").unwrap_or_else(|_| serde_json::json!([])) },
        "owner_user_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default() },
        "owner_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("owner_name").unwrap_or_default() },
        "owner_role": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("owner_role").unwrap_or_default() },
        "order_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default() },
        "order_number": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("order_number").unwrap_or_default() },
        "recurrence_series_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("recurrence_series_id").unwrap_or_default() },
        "recurrence_frequency": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("recurrence_frequency").unwrap_or_default() },
        "recurrence_interval": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_interval").unwrap_or_default() },
        "recurrence_count": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_count").unwrap_or_default() },
        "recurrence_until": if blocked { None::<String> } else { row.try_get::<Option<chrono::NaiveDate>, _>("recurrence_until").unwrap_or_default().map(|v| v.to_string()) },
        "recurrence_end_mode": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("recurrence_end_mode").unwrap_or_default() },
        "recurrence_index": if blocked { 0 } else { row.try_get::<i32, _>("recurrence_index").unwrap_or(0) },
        "recurrence_series_size": if blocked { 1 } else { row.try_get::<i64, _>("recurrence_series_size").map(|value| value as i32).unwrap_or(1) },
        "recurrence_parent_series_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("recurrence_parent_series_id").unwrap_or_default() },
        "recurrence_split_from_appointment_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("recurrence_split_from_appointment_id").unwrap_or_default() },
        "recurrence_split_from_index": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_split_from_index").unwrap_or_default() },
        "recurring_scope_preview": if hide_series_siblings { Vec::<serde_json::Value>::new() } else { recurring_scope_preview },
        "recurring_lineage_history": if hide_series_siblings { Vec::<serde_json::Value>::new() } else { recurring_lineage_history },
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "is_blocked": blocked,
        "visibility_mode": if blocked { "blocked" } else { "full" },
        "can_edit": can_edit,
        "can_assign_interpreter": can_assign_interpreter,
    })
}

/// The appointment facts that decide who may be reminded about it.
struct ReminderAppointment {
    status: String,
    interpreter_id: Option<Uuid>,
    interpreter_response: Option<String>,
    owner_user_id: Option<Uuid>,
}

const REMINDER_ROLE_REFUSED: &str =
    "This role does not take part in this appointment's preparation";
const REMINDER_INTERPRETER_NOT_BOOKED: &str =
    "An interpreter can only be reminded of an appointment they are booked on";
const REMINDER_NO_APPOINTMENT_ACCESS: &str =
    "The selected user has no access to this appointment or its patient";

/// The error code of a refused reminder recipient, which the UI translates.
fn reminder_refusal_code(message: &str) -> &'static str {
    match message {
        REMINDER_INTERPRETER_NOT_BOOKED => "reminder_interpreter_not_booked",
        REMINDER_NO_APPOINTMENT_ACCESS => "reminder_no_appointment_access",
        _ => "reminder_role_not_involved",
    }
}

/// Why a reminder cannot go to this user, if it cannot. The recipient must be
/// able to open the appointment and complete the reminder, so a role without
/// `appointments.view` is never a recipient: IT administration does not work
/// on appointments, and billing learns about visits through the billing
/// handoff (a task), not through appointment reminders. An interpreter is a
/// recipient only while booked on the appointment (not declined, the visit not
/// cancelled); every other role by its own appointment scope (owner, patient
/// assignment, …).
fn reminder_recipient_refusal(
    role: &str,
    user_id: Uuid,
    appointment: &ReminderAppointment,
    assigned_to_patient: bool,
) -> Option<&'static str> {
    let Some(role) = crate::auth::middleware::parse_role(role) else {
        return Some(REMINDER_ROLE_REFUSED);
    };
    match role {
        role if !role.can(Capability::AppointmentsView) => Some(REMINDER_ROLE_REFUSED),
        // The CEO assistant reads everything but changes nothing, so it could
        // never complete the reminder (see `complete_reminder`).
        Role::CeoAssistant => Some(REMINDER_ROLE_REFUSED),
        Role::Interpreter => {
            let booked = appointment.interpreter_id == Some(user_id)
                && appointment.status != "cancelled"
                && appointment.interpreter_response.as_deref() != Some("declined");
            (!booked).then_some(REMINDER_INTERPRETER_NOT_BOOKED)
        }
        role => {
            let scope = access::AppointmentScope::for_role(role).for_change();
            let admitted = scope
                .admits_directly(
                    user_id,
                    appointment.interpreter_id,
                    appointment.owner_user_id,
                )
                .unwrap_or(scope.via_patient_assignment && assigned_to_patient);
            (!admitted).then_some(REMINDER_NO_APPOINTMENT_ACCESS)
        }
    }
}

/// Initial `interpreter_response` when booking `interpreter_id`: `accepted`
/// immediately when the CEO books themselves as interpreter, `pending` for all
/// other assignments.
pub(super) fn initial_interpreter_response(
    auth: &AuthUser,
    interpreter_id: Option<Uuid>,
) -> Option<&'static str> {
    interpreter_id.map(|id| {
        if auth.role == Role::Ceo && id == auth.user_id {
            "accepted"
        } else {
            "pending"
        }
    })
}

async fn load_active_interpreter_role(
    state: &AppState,
    auth: &AuthUser,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    match load_active_user_role(state, user_id).await? {
        Some(role) if matches!(role.as_str(), "interpreter" | "teamlead_interpreter") => {
            // Blocked, terminated or (external) without a signed AVV: not for
            // new bookings (owner decision 2026-09-28, Q11).
            match crate::services::assignment_eligibility::interpreter_block_reason(
                &state.db, user_id,
            )
            .await
            {
                Ok(None) => Ok(Some(role)),
                Ok(Some(reason)) => Err(err(StatusCode::UNPROCESSABLE_ENTITY, reason)),
                Err(e) => {
                    tracing::error!(error = %e, user_id = %user_id, "Failed to check interpreter status");
                    Err(err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate interpreter",
                    ))
                }
            }
        }
        // The CEO may assign themselves as interpreter; other roles cannot
        // assign a CEO as interpreter (owner decision 2026-12-04).
        Some(role) if role == "ceo" && auth.role == Role::Ceo && user_id == auth.user_id => {
            Ok(Some(role))
        }
        _ => Ok(None),
    }
}

/// Error code of a booking that would put a CEO on a visit the CEO does not
/// hold yet, sent by somebody else.
pub(super) const CEO_INTERPRETER_SELF_ONLY_CODE: &str = "ceo_interpreter_self_only";
pub(super) const CEO_INTERPRETER_SELF_ONLY_MESSAGE: &str =
    "Only the CEO can book themselves as interpreter";

/// Whether `user_id` is an active CEO. Nobody else books a CEO as interpreter
/// (owner decision 2026-12-04), but the visits and drafts the CEO already
/// holds come back in the planners' requests: those keep the booking, which
/// the caller checks.
pub(super) async fn is_active_ceo(
    state: &AppState,
    user_id: Uuid,
) -> Result<bool, axum::response::Response> {
    Ok(load_active_user_role(state, user_id).await?.as_deref() == Some("ceo"))
}

/// Whether a role can own (curate) an appointment. The owner must be able to
/// open the appointment and work on it: `appointments.view` and
/// `appointments.edit`, with the appointments it owns inside its change scope
/// (CEO, patient manager, interpreter team lead, concierge). IT
/// administration, billing, interpreters and the CEO assistant cannot.
fn is_appointment_owner_role(role: Role) -> bool {
    let scope = access::AppointmentScope::for_role(role).for_change();
    role.can(Capability::AppointmentsView)
        && role.can(Capability::AppointmentsEdit)
        && (scope.all || scope.as_owner)
}

const APPOINTMENT_OWNER_REFUSED: &str = "owner_user_id must reference an active user who can open and work on appointments (CEO, patient manager, interpreter team lead or concierge)";

/// The role of an active user who can own an appointment, if the user can.
async fn load_active_appointment_owner_role(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    let role = sqlx::query_scalar::<_, String>(
        "SELECT role FROM users WHERE id = $1 AND is_active = true",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "Failed to load appointment owner role");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate owner",
        )
    })?;
    Ok(role.filter(|role| {
        crate::auth::middleware::parse_role(role).is_some_and(is_appointment_owner_role)
    }))
}

#[allow(clippy::result_large_err)]
fn validate_owner_assignment_rules(
    auth: &AuthUser,
    owner_user_id: Uuid,
    owner_role: &str,
) -> Result<(), axum::response::Response> {
    match auth.role {
        Role::Ceo | Role::PatientManager => Ok(()),
        // Interpreters cannot own appointments (see `is_appointment_owner_role`),
        // so the team lead hands ownership only to itself or another team lead.
        Role::TeamleadInterpreter => {
            if owner_user_id == auth.user_id || owner_role == "teamlead_interpreter" {
                Ok(())
            } else {
                Err(err(
                    StatusCode::FORBIDDEN,
                    "Teamlead can only assign ownership to self or another interpreter team lead",
                ))
            }
        }
        Role::Concierge => {
            if owner_user_id == auth.user_id && owner_role == "concierge" {
                Ok(())
            } else {
                Err(err(
                    StatusCode::FORBIDDEN,
                    "Concierge can only assign ownership to self",
                ))
            }
        }
        _ => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
    }
}

fn resolve_owner_user_id_for_write(auth: &AuthUser, owner_user_id: Option<Uuid>) -> Option<Uuid> {
    owner_user_id.or(match auth.role {
        Role::TeamleadInterpreter | Role::Concierge => Some(auth.user_id),
        _ => None,
    })
}

fn normalize_optional_text(value: Option<String>) -> Option<String> {
    match value {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    }
}

pub(crate) fn parse_optional_time(
    value: Option<&str>,
) -> Result<Option<chrono::NaiveTime>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::NaiveTime::parse_from_str(raw, "%H:%M")
            .map(Some)
            .map_err(|_| "Invalid time (HH:MM)"),
        _ => Ok(None),
    }
}

/// The longest a visit may run past its first day (a hospital stay).
pub(crate) const APPOINTMENT_MAX_EXTRA_DAYS: i64 = 60;
const APPOINTMENT_MULTI_DAY_RECURRENCE_CODE: &str = "appointment_multi_day_recurrence";

/// The day a visit ends, when that is a later day than the one it starts on
/// (owner 2026-11-28: an operation with an overnight stay, a hospital stay).
/// A blank value or the visit's own first day is `None`: a same-day visit has
/// one stored form only.
pub(crate) fn parse_optional_end_date(
    value: Option<&str>,
    date: chrono::NaiveDate,
) -> Result<Option<chrono::NaiveDate>, &'static str> {
    let Some(raw) = value.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    let end_date = chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| "Invalid end_date (YYYY-MM-DD)")?;
    normalize_end_date(date, Some(end_date))
}

/// `end_date` as it is stored: `None` on the visit's first day, refused
/// before it and more than [`APPOINTMENT_MAX_EXTRA_DAYS`] after it.
pub(crate) fn normalize_end_date(
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
) -> Result<Option<chrono::NaiveDate>, &'static str> {
    match end_date {
        None => Ok(None),
        Some(end_date) if end_date == date => Ok(None),
        Some(end_date) if end_date < date => Err("end_date must not be before date"),
        Some(end_date) if (end_date - date).num_days() > APPOINTMENT_MAX_EXTRA_DAYS => {
            Err("end_date must be within 60 days of date")
        }
        Some(end_date) => Ok(Some(end_date)),
    }
}

/// The last day of a visit: its end date, else the day it starts.
pub(crate) fn appointment_last_day(
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
) -> chrono::NaiveDate {
    end_date.filter(|value| *value > date).unwrap_or(date)
}

/// Every day a visit touches, first to last.
fn appointment_span_days(
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
) -> impl Iterator<Item = chrono::NaiveDate> {
    let last = appointment_last_day(date, end_date);
    date.iter_days().take_while(move |day| *day <= last)
}

/// `end_date` is `None` for a visit that ends on its first day; then the end
/// comes after the start. A visit that ends on a later day may end at any
/// time of that day.
pub(crate) fn validate_appointment_time_range(
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    end_date: Option<chrono::NaiveDate>,
) -> Result<(), &'static str> {
    if time_start.is_some() != time_end.is_some() {
        return Err("time_start and time_end must be provided together");
    }
    if let (Some(time_start), Some(time_end)) = (time_start, time_end)
        && end_date.is_none()
        && time_end <= time_start
    {
        return Err(APPOINTMENT_TIME_INVERTED);
    }
    Ok(())
}

const APPOINTMENT_TIME_INVERTED: &str = "time_end must be later than time_start";

/// A refusal of [`validate_appointment_time_range`] with a stable code the UI
/// shows in the user's language (QA 2026-12-08 T6-09).
pub(crate) fn appointment_time_range_refusal(message: &str) -> axum::response::Response {
    let code = if message == APPOINTMENT_TIME_INVERTED {
        "appointment_time_inverted"
    } else {
        "appointment_time_pair_required"
    };
    coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// The time a visit takes, as the schedule constraints of the database see
/// it: from its start on the first day to its end on the last one; a visit
/// without times takes its days in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AppointmentSpan {
    pub(crate) date: chrono::NaiveDate,
    pub(crate) end_date: Option<chrono::NaiveDate>,
    pub(crate) time_start: Option<chrono::NaiveTime>,
    pub(crate) time_end: Option<chrono::NaiveTime>,
}

impl AppointmentSpan {
    pub(crate) fn new(
        date: chrono::NaiveDate,
        end_date: Option<chrono::NaiveDate>,
        time_start: Option<chrono::NaiveTime>,
        time_end: Option<chrono::NaiveTime>,
    ) -> Self {
        Self {
            date,
            end_date,
            time_start,
            time_end,
        }
    }

    pub(crate) fn last_day(&self) -> chrono::NaiveDate {
        appointment_last_day(self.date, self.end_date)
    }

    /// `[start, end)` in clinic wall-clock time.
    pub(crate) fn bounds(&self) -> (chrono::NaiveDateTime, chrono::NaiveDateTime) {
        let last = self.last_day();
        match (self.time_start, self.time_end) {
            (Some(time_start), Some(time_end)) => {
                (self.date.and_time(time_start), last.and_time(time_end))
            }
            _ => (
                self.date.and_time(chrono::NaiveTime::MIN),
                last.succ_opt()
                    .unwrap_or(last)
                    .and_time(chrono::NaiveTime::MIN),
            ),
        }
    }

    pub(crate) fn overlaps(&self, other: &AppointmentSpan) -> bool {
        let (start, end) = self.bounds();
        let (other_start, other_end) = other.bounds();
        start < other_end && other_start < end
    }
}

fn appointment_span_from_row(row: &sqlx::postgres::PgRow) -> Option<AppointmentSpan> {
    Some(AppointmentSpan::new(
        row.try_get::<chrono::NaiveDate, _>("date").ok()?,
        row.try_get::<Option<chrono::NaiveDate>, _>("end_date")
            .unwrap_or_default(),
        row.try_get::<Option<chrono::NaiveTime>, _>("time_start")
            .unwrap_or_default(),
        row.try_get::<Option<chrono::NaiveTime>, _>("time_end")
            .unwrap_or_default(),
    ))
}

pub(crate) const APPOINTMENT_ALL_DAY_WITH_TIMES: &str =
    "An all-day appointment has no start or end time";

/// An all-day visit has no times (client list 2026-12-10).
fn all_day_with_times_refused() -> axum::response::Response {
    coded_err(
        StatusCode::UNPROCESSABLE_ENTITY,
        "appointment_all_day_with_times",
        APPOINTMENT_ALL_DAY_WITH_TIMES,
    )
}

/// The rule of `all_day` for the times of a new visit, shared by
/// `POST /appointments`, the order grid's batch and its draft: an all-day
/// visit has none.
pub(crate) fn ensure_all_day_without_times(
    all_day: bool,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
) -> Result<(), axum::response::Response> {
    if all_day && (time_start.is_some() || time_end.is_some()) {
        return Err(all_day_with_times_refused());
    }
    Ok(())
}

/// An all-day visit (a stay) is one row, like a visit over several days.
fn all_day_recurrence_refused() -> axum::response::Response {
    coded_err(
        StatusCode::UNPROCESSABLE_ENTITY,
        "appointment_all_day_recurrence",
        "An all-day appointment cannot repeat",
    )
}

fn multi_day_recurrence_refused() -> axum::response::Response {
    err_with_details(
        StatusCode::UNPROCESSABLE_ENTITY,
        "A visit that ends on a later day cannot be part of a recurring series",
        serde_json::json!({ "code": APPOINTMENT_MULTI_DAY_RECURRENCE_CODE }),
    )
}

/// "2026-12-01 20:00 – 2026-12-02 10:00" for a conflict message; a same-day
/// slot reads as before ("2026-12-01 20:00-21:00").
fn conflict_slot_label(item: &serde_json::Value) -> String {
    let date = item["date"].as_str().unwrap_or_default();
    let end_date = item["end_date"].as_str().unwrap_or_default();
    let start = item["time_start"].as_str().unwrap_or_default();
    let end = item["time_end"].as_str().unwrap_or_default();
    if !end_date.is_empty() {
        return match (start.is_empty(), end.is_empty()) {
            (false, false) => format!("{date} {start} – {end_date} {end}"),
            _ => format!("{date} – {end_date}"),
        };
    }
    match (start.is_empty(), end.is_empty()) {
        (false, false) => format!("{date} {start}-{end}"),
        (false, true) => format!("{date} {start}"),
        _ => date.to_string(),
    }
}

fn appointment_lock_key(namespace: u8, resource_id: Uuid, date: chrono::NaiveDate) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update([namespace]);
    hasher.update(resource_id.as_bytes());
    hasher.update(date.to_string().as_bytes());

    let digest = hasher.finalize();
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    i64::from_be_bytes(bytes)
}

fn appointment_artifact_lock_key(appointment_id: Uuid) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update([9]);
    hasher.update(appointment_id.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    i64::from_be_bytes(bytes)
}

fn appointment_series_lock_key(series_id: Uuid) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update([8]);
    hasher.update(series_id.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    i64::from_be_bytes(bytes)
}

async fn acquire_appointment_series_lock(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    series_id: Uuid,
) -> Result<(), axum::response::Response> {
    let acquired = sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock($1)")
        .bind(appointment_series_lock_key(series_id))
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, series_id = %series_id, "acquire appointment series advisory lock");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to lock appointment series",
            )
        })?;

    if !acquired {
        return Err(err_with_details(
            StatusCode::CONFLICT,
            "Appointment series is being modified; reload and retry",
            serde_json::json!({ "retryable": true }),
        ));
    }

    Ok(())
}

pub(crate) fn normalize_additional_doctors(
    appointment_type: &str,
    primary_doctor_id: Option<Uuid>,
    raw: Option<&[AdditionalAppointmentDoctorInput]>,
) -> Result<Option<Vec<AdditionalAppointmentDoctorInput>>, &'static str> {
    let Some(items) = raw else {
        return Ok(None);
    };
    if items.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if appointment_type != "medical" {
        return Err("Additional doctors are only allowed for medical appointments");
    }
    if items.len() > MAX_ADDITIONAL_DOCTORS {
        return Err("Too many additional doctors");
    }
    let mut seen = HashSet::with_capacity(items.len() + 1);
    if let Some(primary) = primary_doctor_id {
        seen.insert(primary);
    }
    let mut normalized = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert(item.doctor_id) {
            normalized.push(item.clone());
        }
    }
    Ok(Some(normalized))
}

pub(super) fn collect_appointment_doctor_ids(
    primary_doctor_id: Option<Uuid>,
    additional: &[AdditionalAppointmentDoctorInput],
) -> Vec<Uuid> {
    let mut ids = Vec::with_capacity(additional.len() + usize::from(primary_doctor_id.is_some()));
    if let Some(primary) = primary_doctor_id {
        ids.push(primary);
    }
    for item in additional {
        if !ids.contains(&item.doctor_id) {
            ids.push(item.doctor_id);
        }
    }
    ids
}

pub(super) async fn validate_additional_doctors(
    state: &AppState,
    additional: &[AdditionalAppointmentDoctorInput],
    existing_provider_ids: &HashSet<Uuid>,
) -> Result<(), axum::response::Response> {
    for item in additional {
        validate_provider_doctor_context(
            state,
            Some(item.provider_id),
            Some(item.doctor_id),
            "medical",
        )
        .await?;
        if !existing_provider_ids.contains(&item.provider_id) {
            ensure_provider_accepts_new_work(state, Some(item.provider_id)).await?;
        }
    }
    Ok(())
}

pub(super) async fn load_appointments_additional_doctors_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<AdditionalAppointmentDoctorInput>>, axum::response::Response> {
    if appointment_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        r#"SELECT adp.appointment_id, adp.provider_id, adp.doctor_id
           FROM appointment_doctor_participants adp
           JOIN appointments a ON a.id = adp.appointment_id
           WHERE adp.appointment_id = ANY($1)
             AND adp.doctor_id IS DISTINCT FROM a.doctor_id
           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp.id ASC"#,
    )
    .bind(appointment_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load appointment additional doctors in tx");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let mut map: HashMap<Uuid, Vec<AdditionalAppointmentDoctorInput>> = HashMap::new();
    for row in rows {
        let appointment_id: Uuid = row.try_get("appointment_id").unwrap_or_default();
        let provider_id: Uuid = row.try_get("provider_id").unwrap_or_default();
        let doctor_id: Uuid = row.try_get("doctor_id").unwrap_or_default();
        map.entry(appointment_id)
            .or_default()
            .push(AdditionalAppointmentDoctorInput {
                provider_id,
                doctor_id,
            });
    }
    Ok(map)
}

pub(super) async fn replace_appointment_additional_doctors_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_id: Uuid,
    additional: &[AdditionalAppointmentDoctorInput],
    created_by: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query("DELETE FROM appointment_doctor_participants WHERE appointment_id = $1")
        .bind(appointment_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, %appointment_id, "clear appointment additional doctors");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    for (sort_order, item) in additional.iter().enumerate() {
        sqlx::query(
            r#"INSERT INTO appointment_doctor_participants (
                    appointment_id, provider_id, doctor_id, sort_order, created_by
               ) VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(appointment_id)
        .bind(item.provider_id)
        .bind(item.doctor_id)
        .bind(sort_order as i32)
        .bind(created_by)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, %appointment_id, doctor_id = %item.doctor_id, "insert appointment additional doctor");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    }
    Ok(())
}

async fn acquire_appointment_schedule_locks(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    doctor_ids: &[Uuid],
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
) -> Result<(), axum::response::Response> {
    // One lock per day the visit touches: another booking takes the lock of
    // its own days, so a visit over several days meets it on the shared one.
    let mut keys = Vec::new();
    for day in appointment_span_days(date, end_date) {
        keys.push(appointment_lock_key(1, patient_id, day));
        if let Some(interpreter_id) = interpreter_id {
            keys.push(appointment_lock_key(2, interpreter_id, day));
        }
        for &doctor_id in doctor_ids {
            keys.push(appointment_lock_key(3, doctor_id, day));
        }
    }
    keys.sort_unstable();
    keys.dedup();

    for key in keys {
        let acquired = sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock($1)")
            .bind(key)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, advisory_key = key, date = %date, "acquire appointment advisory lock");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate appointment schedule",
                )
            })?;
        if !acquired {
            return Err(err_with_details(
                StatusCode::CONFLICT,
                "Appointment schedule is being modified; retry",
                serde_json::json!({ "retryable": true }),
            ));
        }
    }

    Ok(())
}

async fn patient_denied_by_explicit_rule_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if matches!(auth.role, Role::Ceo | Role::Patient) {
        return Ok(false);
    }
    let effect: Option<String> = sqlx::query_scalar(
        r#"WITH candidates AS (
               SELECT direct.effect,
                      2::int AS source_priority,
                      CASE direct.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_user_access_rules direct
               WHERE direct.user_id = $1
                 AND direct.granted_for_role = $2
                 AND direct.resource_type = 'patient'
                 AND direct.capability = 'view'
                 AND direct.revoked_at IS NULL
                 AND direct.valid_from <= now()
                 AND (direct.valid_until IS NULL OR direct.valid_until > now())
                 AND (
                      direct.scope_type = 'all'
                      OR (direct.scope_type = 'record' AND direct.resource_id = $3)
                 )

               UNION ALL

               SELECT rule.effect,
                      1::int AS source_priority,
                      CASE rule.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_access_profile_assignments assignment
               JOIN staff_access_profiles profile
                 ON profile.id = assignment.profile_id
                AND profile.is_active = true
               JOIN staff_access_profile_roles profile_role
                 ON profile_role.profile_id = profile.id
                AND profile_role.role = $2
               JOIN staff_access_profile_rules rule
                 ON rule.profile_id = profile.id
               WHERE assignment.user_id = $1
                 AND assignment.assigned_for_role = $2
                 AND assignment.revoked_at IS NULL
                 AND assignment.valid_from <= now()
                 AND (assignment.valid_until IS NULL OR assignment.valid_until > now())
                 AND rule.resource_type = 'patient'
                 AND rule.capability = 'view'
                 AND (
                      rule.scope_type = 'all'
                      OR (rule.scope_type = 'record' AND rule.resource_id = $3)
                 )
           )
           SELECT effect
           FROM candidates
           ORDER BY source_priority DESC,
                    specificity DESC,
                    CASE effect WHEN 'deny' THEN 1 ELSE 0 END DESC
           LIMIT 1"#,
    )
    .bind(auth.user_id)
    .bind(auth.role.as_str())
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, user_id = %auth.user_id, patient_id = %patient_id, "evaluate explicit patient deny rule in tx");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })?;
    Ok(effect.as_deref() == Some("deny"))
}

#[allow(clippy::too_many_arguments)]
async fn ensure_no_overlapping_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth: &AuthUser,
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    doctor_ids: &[Uuid],
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    exclude_appointment_ids: &[Uuid],
    all_day: bool,
) -> Result<(), axum::response::Response> {
    let span = AppointmentSpan::new(date, end_date, time_start, time_end);
    let rows = sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.appointment_type,
                  a.care_path_kind, a.followup_milestone, a.status, a.location, a.interpreter_response,
                  a.checklist_phase, a.patient_id, a.interpreter_id, a.provider_id,
                  a.doctor_id, a.owner_user_id, a.recurrence_series_id,
                  a.recurrence_frequency, a.recurrence_interval, a.recurrence_count,
                  a.recurrence_until, a.recurrence_end_mode, a.recurrence_index,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.participant_doctor_ids, ARRAY[]::uuid[]) AS participant_doctor_ids,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments caller_assignment
                      WHERE caller_assignment.patient_id = a.patient_id
                        AND caller_assignment.user_id = $6
                        AND caller_assignment.revoked_at IS NULL
                  ) AS caller_has_assignment
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   array_agg(adp.doctor_id) AS participant_doctor_ids,
                   string_agg(
                       adp_doctor.name,
                       ', '
                       ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                   ) FILTER (WHERE adp.doctor_id IS DISTINCT FROM a.doctor_id) AS additional_doctor_names
               FROM appointment_doctor_participants adp
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               WHERE adp.appointment_id = a.id
           ) extra_doctors ON TRUE
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           WHERE a.date <= $7
             AND COALESCE(a.end_date, a.date) >= $1
             AND a.status <> 'cancelled'
             AND (
                 a.patient_id = $2
                 -- A declined booking no longer holds the interpreter's slot.
                 OR ($3::uuid IS NOT NULL
                     AND a.interpreter_id = $3
                     AND a.interpreter_response IS DISTINCT FROM 'declined')
                 OR (cardinality($4::uuid[]) > 0 AND (
                     a.doctor_id = ANY($4)
                     OR EXISTS (
                         SELECT 1
                         FROM appointment_doctor_participants adp_overlap
                         WHERE adp_overlap.appointment_id = a.id
                           AND adp_overlap.doctor_id = ANY($4)
                     )
                 ))
             )
             AND NOT (a.id = ANY($5))
           ORDER BY a.time_start NULLS FIRST, a.created_at"#,
    )
    .bind(date)
    .bind(patient_id)
    .bind(interpreter_id)
    .bind(doctor_ids)
    .bind(exclude_appointment_ids)
    .bind(auth.user_id)
    .bind(span.last_day())
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            patient_id = %patient_id,
            interpreter_id = ?interpreter_id,
            doctor_ids = ?doctor_ids,
            date = %date,
            "load blocking appointment conflicts"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment schedule",
        )
    })?;

    for row in rows {
        if !appointment_span_from_row(&row).is_some_and(|other| span.overlaps(&other)) {
            continue;
        }

        let mut scopes = Vec::new();
        // An all-day visit (a stay) is the frame of the patient's other
        // visits: it does not hold the patient's time, as the database's
        // `appointments_patient_schedule_excl` (client list 2026-12-10).
        let patient_exempt = all_day || row.try_get::<bool, _>("all_day").unwrap_or(false);
        if row
            .try_get::<Uuid, _>("patient_id")
            .unwrap_or_else(|_| Uuid::nil())
            == patient_id
            && !patient_exempt
        {
            scopes.push("patient");
        }
        if interpreter_id.is_some()
            && row
                .try_get::<Option<Uuid>, _>("interpreter_id")
                .unwrap_or_default()
                == interpreter_id
            && row
                .try_get::<Option<String>, _>("interpreter_response")
                .unwrap_or_default()
                .as_deref()
                != Some("declined")
        {
            scopes.push("interpreter");
        }
        let row_doctor_id = row
            .try_get::<Option<Uuid>, _>("doctor_id")
            .unwrap_or_default();
        let row_participant_doctor_ids = row
            .try_get::<Vec<Uuid>, _>("participant_doctor_ids")
            .unwrap_or_default();
        if !doctor_ids.is_empty()
            && (row_doctor_id.is_some_and(|id| doctor_ids.contains(&id))
                || row_participant_doctor_ids
                    .iter()
                    .any(|id| doctor_ids.contains(id)))
        {
            scopes.push("doctor");
        }
        if scopes.is_empty() && patient_exempt {
            continue;
        }
        let appointment_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        let existing_patient_id = row
            .try_get::<Uuid, _>("patient_id")
            .unwrap_or_else(|_| Uuid::nil());
        let patient_denied =
            patient_denied_by_explicit_rule_in_tx(tx, auth, existing_patient_id).await?;
        let conflict_item = build_conflict_item_json(
            auth,
            &row,
            appointment_id,
            existing_patient_id,
            patient_denied,
        );
        let conflict_title = conflict_item["title"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("existing booking");
        let conflict_slot = conflict_slot_label(&conflict_item);

        let mut patient_conflicts = Vec::new();
        let mut interpreter_conflicts = Vec::new();
        let mut doctor_conflicts = Vec::new();
        if scopes.contains(&"patient") {
            patient_conflicts.push(conflict_item.clone());
        }
        if scopes.contains(&"interpreter") {
            interpreter_conflicts.push(conflict_item.clone());
        }
        if scopes.contains(&"doctor") {
            doctor_conflicts.push(conflict_item.clone());
        }
        let message = if scopes.is_empty() {
            format!(
                "Appointment conflict: selected slot overlaps with {conflict_title} at {conflict_slot}"
            )
        } else {
            format!(
                "Appointment conflict: selected slot overlaps with existing {} booking {conflict_title} at {conflict_slot}",
                scopes.join("/")
            )
        };
        return Err(err_with_details(
            StatusCode::CONFLICT,
            &message,
            serde_json::json!({
                "conflicts": {
                    "patient_conflict_count": patient_conflicts.len(),
                    "interpreter_conflict_count": interpreter_conflicts.len(),
                    "doctor_conflict_count": doctor_conflicts.len(),
                    "has_conflicts": !patient_conflicts.is_empty()
                        || !interpreter_conflicts.is_empty()
                        || !doctor_conflicts.is_empty(),
                    "patient_conflicts": patient_conflicts,
                    "interpreter_conflicts": interpreter_conflicts,
                    "doctor_conflicts": doctor_conflicts,
                }
            }),
        ));
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn load_conflicts_for_scope(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    doctor_ids: &[Uuid],
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    exclude_appointment_id: Option<Uuid>,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    if patient_id.is_none() && interpreter_id.is_none() && doctor_ids.is_empty() {
        return Ok(Vec::new());
    }

    let span = AppointmentSpan::new(date, end_date, time_start, time_end);
    let rows = sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.appointment_type, a.care_path_kind, a.followup_milestone, a.status,
                  a.location, a.interpreter_response, a.checklist_phase, a.patient_id, a.interpreter_id,
                  a.provider_id, a.doctor_id, a.owner_user_id,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments caller_assignment
                      WHERE caller_assignment.patient_id = a.patient_id
                        AND caller_assignment.user_id = $6
                        AND caller_assignment.revoked_at IS NULL
                  ) AS caller_has_assignment
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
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
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           WHERE a.date <= $7
             AND COALESCE(a.end_date, a.date) >= $1
             AND a.status <> 'cancelled'
             AND ($2::uuid IS NULL OR a.patient_id = $2)
             AND ($3::uuid IS NULL
                  OR (a.interpreter_id = $3
                      AND a.interpreter_response IS DISTINCT FROM 'declined'))
             AND (cardinality($4::uuid[]) = 0
                  OR a.doctor_id = ANY($4)
                  OR EXISTS (
                      SELECT 1
                      FROM appointment_doctor_participants adp_conflict
                      WHERE adp_conflict.appointment_id = a.id
                        AND adp_conflict.doctor_id = ANY($4)
                  ))
             AND ($5::uuid IS NULL OR a.id <> $5)
           ORDER BY a.time_start NULLS FIRST, a.created_at"#,
    )
    .bind(date)
    .bind(patient_id)
    .bind(interpreter_id)
    .bind(doctor_ids)
    .bind(exclude_appointment_id)
    .bind(auth.user_id)
    .bind(span.last_day())
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            patient_id = ?patient_id,
            interpreter_id = ?interpreter_id,
            doctor_ids = ?doctor_ids,
            date = %date,
            "Failed to load appointment conflicts"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load appointment conflicts",
        )
    })?;

    let view_rule_scope = super::patients::load_patient_view_rule_scope(state, auth).await?;
    let mut conflicts = Vec::with_capacity(rows.len());
    for row in rows {
        if !appointment_span_from_row(&row).is_some_and(|other| span.overlaps(&other)) {
            continue;
        }

        let appointment_id = row.try_get::<Uuid, _>("id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode conflict",
            )
        })?;
        let patient_id = row.try_get::<Uuid, _>("patient_id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode conflict patient",
            )
        })?;
        let patient_denied =
            auth.role != Role::Ceo && view_rule_scope.decision(patient_id) == Some(false);

        conflicts.push(build_conflict_item_json(
            auth,
            &row,
            appointment_id,
            patient_id,
            patient_denied,
        ));
    }

    Ok(conflicts)
}

#[allow(clippy::too_many_arguments)]
async fn build_conflicts_payload(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    doctor_ids: &[Uuid],
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    exclude_appointment_id: Option<Uuid>,
) -> Result<serde_json::Value, axum::response::Response> {
    let patient_conflicts = load_conflicts_for_scope(
        state,
        auth,
        Some(patient_id),
        None,
        &[],
        date,
        end_date,
        time_start,
        time_end,
        exclude_appointment_id,
    )
    .await?;

    let interpreter_conflicts = match interpreter_id {
        Some(interpreter_id) => {
            load_conflicts_for_scope(
                state,
                auth,
                None,
                Some(interpreter_id),
                &[],
                date,
                end_date,
                time_start,
                time_end,
                exclude_appointment_id,
            )
            .await?
        }
        None => Vec::new(),
    };

    let doctor_conflicts = if !doctor_ids.is_empty() {
        load_conflicts_for_scope(
            state,
            auth,
            None,
            None,
            doctor_ids,
            date,
            end_date,
            time_start,
            time_end,
            exclude_appointment_id,
        )
        .await?
    } else {
        Vec::new()
    };

    let patient_conflict_count = patient_conflicts.len();
    let interpreter_conflict_count = interpreter_conflicts.len();
    let doctor_conflict_count = doctor_conflicts.len();

    Ok(serde_json::json!({
        "patient_conflict_count": patient_conflict_count,
        "interpreter_conflict_count": interpreter_conflict_count,
        "doctor_conflict_count": doctor_conflict_count,
        "has_conflicts": patient_conflict_count > 0
            || interpreter_conflict_count > 0
            || doctor_conflict_count > 0,
        "patient_conflicts": patient_conflicts,
        "interpreter_conflicts": interpreter_conflicts,
        "doctor_conflicts": doctor_conflicts,
    }))
}

async fn load_active_user_role(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    let row = sqlx::query("SELECT role FROM users WHERE id = $1 AND is_active = true")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "Failed to load user role");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate user")
        })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let role: String = row
        .try_get("role")
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate user"))?;

    // Every staff role: whether one may take part is decided by the caller
    // (`reminder_recipient_refusal` refuses the read-only CEO assistant with
    // the real reason instead of "not an active user", QA C-11).
    if matches!(
        role.as_str(),
        "interpreter"
            | "teamlead_interpreter"
            | "patient_manager"
            | "concierge"
            | "billing"
            | "ceo"
            | "ceo_assistant"
            | "it_admin"
    ) {
        Ok(Some(role))
    } else {
        Ok(None)
    }
}

async fn create_reminder_record(
    state: &AppState,
    appointment_id: Uuid,
    user_id: Uuid,
    remind_at: chrono::DateTime<chrono::Utc>,
    title: String,
    description: Option<String>,
) -> Result<Uuid, axum::response::Response> {
    if let Some(existing_id) = sqlx::query(
        r#"WITH open_duplicates AS (
               SELECT id,
                      row_number() OVER (ORDER BY created_at DESC, id DESC) AS duplicate_rank
               FROM reminders
               WHERE appointment_id = $1
                 AND user_id = $2
                 AND title = $4
                 AND is_completed = false
           ),
           updated AS (
               UPDATE reminders r
               SET remind_at = $3,
                   description = $5,
                   sent_at = CASE WHEN $3 > now() THEN NULL ELSE r.sent_at END
               FROM open_duplicates d
               WHERE r.id = d.id
                 AND d.duplicate_rank = 1
               RETURNING r.id
           ),
           closed_duplicates AS (
               UPDATE reminders r
               SET is_completed = true,
                   completed_at = now()
               FROM open_duplicates d
               WHERE r.id = d.id
                 AND d.duplicate_rank > 1
               RETURNING r.id
           )
           SELECT id FROM updated LIMIT 1"#,
    )
    .bind(appointment_id)
    .bind(user_id)
    .bind(remind_at)
    .bind(&title)
    .bind(&description)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, user_id = %user_id, "Failed to reuse reminder");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create reminder")
    })?
    .and_then(|row| row.try_get("id").ok())
    {
        return Ok(existing_id);
    }

    sqlx::query(
        "INSERT INTO reminders (appointment_id, user_id, remind_at, title, description)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (appointment_id, user_id, title) WHERE is_completed = false
         DO UPDATE SET remind_at = EXCLUDED.remind_at,
                       description = EXCLUDED.description,
                       sent_at = CASE WHEN EXCLUDED.remind_at > now() THEN NULL ELSE reminders.sent_at END
         RETURNING id",
    )
    .bind(appointment_id)
    .bind(user_id)
    .bind(remind_at)
    .bind(title)
    .bind(description)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, user_id = %user_id, "Failed to create reminder");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create reminder")
    })?
    .try_get("id")
    .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create reminder"))
}

/// A new appointment (or a changed provider) needs an active, not archived
/// provider; existing appointments keep theirs (owner decision 2026-09-28, Q11).
async fn ensure_provider_accepts_new_work(
    state: &AppState,
    provider_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let Some(provider_id) = provider_id else {
        return Ok(());
    };
    match crate::services::assignment_eligibility::provider_accepts_new_work(&state.db, provider_id)
        .await
    {
        Ok(Some(false)) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::services::assignment_eligibility::INACTIVE_PROVIDER_MESSAGE,
        )),
        Ok(_) => Ok(()),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to check provider status");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            ))
        }
    }
}

async fn validate_provider_doctor_context(
    state: &AppState,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    appointment_type: &str,
) -> Result<(), axum::response::Response> {
    let Some(provider_id) = provider_id else {
        // A doctor cannot be set without a provider.
        return if doctor_id.is_some() {
            Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "doctor_id requires provider_id",
            ))
        } else {
            Ok(())
        };
    };

    // Provider must exist, and for medical/non_medical appointments its type must
    // match the appointment type (the frontend filters providers by type; this is
    // the server-side backstop against a mismatched or stale provider_id).
    let provider_row = sqlx::query("SELECT provider_type FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to validate provider");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            )
        })?;
    let Some(provider_row) = provider_row else {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found"));
    };
    if matches!(appointment_type, "medical" | "non_medical") {
        let provider_type = provider_row
            .try_get::<String, _>("provider_type")
            .unwrap_or_default();
        if provider_type != appointment_type {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Providertyp passt nicht zum Termintyp",
            ));
        }
    }

    if let Some(doctor_id) = doctor_id {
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
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider doctor",
            )
        })?;
        if row.is_none() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Doctor does not belong to provider",
            ));
        }
    }

    Ok(())
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

/// A refusal with a stable code the UI shows translated (no raw English text).
pub(super) fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

fn err_with_details(
    status: StatusCode,
    message: &str,
    details: serde_json::Value,
) -> axum::response::Response {
    let mut body = serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message });
    if let (Some(body), Some(details)) = (body.as_object_mut(), details.as_object()) {
        for (key, value) in details {
            body.insert(key.clone(), value.clone());
        }
    }
    (status, Json(body)).into_response()
}

async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    super::patients::ensure_assigned_patient_access(state, auth, patient_id).await
}

/// [`ensure_patient_access`] for a change (new appointment, request decision,
/// portal release): an explicit deny of editing the patient refuses it as well.
async fn ensure_patient_change_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    ensure_patient_access(state, auth, patient_id).await?;
    if patient_denied_by_explicit_rule(state, auth, patient_id, true).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

/// Whether an explicit access rule (per-user rule or access profile, set by
/// the CEO) denies the caller this patient. It only ever narrows: a path that
/// admits by something other than the patient assignment (own or owned
/// appointment, team context, service or task assignee) calls it after its own
/// decision, so an allow rule never opens such a path. `change` also honours a
/// deny of editing. The CEO has no rules; the patient portal is not governed
/// by staff rules.
pub(crate) async fn patient_denied_by_explicit_rule(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    change: bool,
) -> Result<bool, axum::response::Response> {
    if matches!(auth.role, Role::Ceo | Role::Patient) {
        return Ok(false);
    }
    let capabilities: &[AccessCapability] = if change {
        &[AccessCapability::View, AccessCapability::Edit]
    } else {
        &[AccessCapability::View]
    };
    for capability in capabilities {
        let decision = access::resolve_explicit_resource_access(
            &state.db,
            auth.user_id,
            auth.role,
            ResourceAccessRequest {
                resource_type: ResourceType::Patient,
                resource_id: patient_id,
                capability: *capability,
                is_medical: false,
            },
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to resolve explicit patient access");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient access",
            )
        })?;
        if matches!(
            decision,
            ResourceAccessDecision::Deny(_) | ResourceAccessDecision::DenySystemBoundary
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Read access to one appointment (detail, report, reminders, communication),
/// including the interpreter team lead's team context.
async fn can_access_appointment(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
    patient_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    appointment_in_scope(
        state,
        auth,
        appointment_id,
        patient_id,
        interpreter_id,
        owner_user_id,
        access::AppointmentAccess::Read,
    )
    .await
}

/// Change access to one appointment. The team lead's team context is a read
/// and report-review scope; changing an appointment keeps the previous rule
/// (own appointment, owner, or patient assignment).
async fn can_change_appointment(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
    patient_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    appointment_in_scope(
        state,
        auth,
        appointment_id,
        patient_id,
        interpreter_id,
        owner_user_id,
        access::AppointmentAccess::Change,
    )
    .await
}

async fn appointment_in_scope(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
    patient_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
    mode: access::AppointmentAccess,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    let (patient_id, interpreter_id, owner_user_id) = match patient_id {
        Some(patient_id) => (patient_id, interpreter_id, owner_user_id),
        None => {
            let row = sqlx::query("SELECT patient_id, interpreter_id, owner_user_id FROM appointments WHERE id = $1")
                .bind(appointment_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load appointment access context");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate appointment access")
                })?;

            let Some(row) = row else {
                return Ok(false);
            };
            let decode = |_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode appointment access context",
                )
            };
            (
                row.try_get::<Uuid, _>("patient_id").map_err(decode)?,
                row.try_get::<Option<Uuid>, _>("interpreter_id")
                    .map_err(decode)?,
                row.try_get::<Option<Uuid>, _>("owner_user_id")
                    .map_err(decode)?,
            )
        }
    };

    let in_scope = access::can_view_appointment_row(
        &state.db,
        access::AppointmentRow {
            role: auth.role,
            user_id: auth.user_id,
            appointment_id,
            patient_id,
            interpreter_id,
            owner_user_id,
        },
        mode,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, patient_id = %patient_id, "Failed to validate appointment assignment");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate appointment access")
    })?;
    if !in_scope {
        return Ok(false);
    }
    // An explicit deny on the patient closes its appointments for the staff
    // member, whichever way the row was admitted (assignment, own or owned
    // visit, team context). The row scope itself is not widened.
    let denied = patient_denied_by_explicit_rule(
        state,
        auth,
        patient_id,
        mode == access::AppointmentAccess::Change,
    )
    .await?;
    Ok(!denied)
}

async fn ensure_appointment_order_link_allowed(
    state: &AppState,
    auth: &AuthUser,
    appointment_patient_id: Uuid,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        "SELECT patient_id, order_role, status, intake_state FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "Failed to load appointment order link");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment order",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Order not found"))?;

    let order_status: String = row.try_get("status").unwrap_or_default();
    if matches!(order_status.as_str(), "completed" | "cancelled") {
        return Err(err(
            StatusCode::CONFLICT,
            "Cannot link an appointment to a completed or cancelled order",
        ));
    }
    // A paused order takes no new appointments (owner 2026-12-08, QA T2-34).
    if order_status == "paused" {
        return Err(crate::routes::orders::order_paused_for_new_work());
    }
    let intake_state: String = row.try_get("intake_state").unwrap_or_default();
    if intake_state == "draft" {
        return Err(err(
            StatusCode::CONFLICT,
            "Cannot link an appointment to a draft order",
        ));
    }
    let order_patient_id: Uuid = match row.try_get::<Option<Uuid>, _>("patient_id") {
        Ok(Some(value)) => value,
        Ok(None) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order has no linked patient yet",
            ));
        }
        Err(_) => {
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode appointment order",
            ));
        }
    };
    let order_role: String = row.try_get("order_role").unwrap_or_default();

    if auth.role == Role::Patient {
        if order_patient_id != appointment_patient_id && order_role != "main" {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order does not belong to patient",
            ));
        }
    } else if !matches!(auth.role, Role::Ceo) && access::requires_patient_assignment(auth.role) {
        let assigned = access::has_active_patient_assignment(&state.db, order_patient_id, auth.user_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, order_id = %order_id, patient_id = %order_patient_id, "Failed to validate appointment order assignment");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate appointment order access",
                )
            })?;
        // The order's patient may be closed for the caller by an explicit deny.
        if !assigned || !super::patients::has_patient_access(state, auth, order_patient_id).await? {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    }

    if order_patient_id == appointment_patient_id {
        return Ok(());
    }

    if order_role != "main" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order does not belong to patient",
        ));
    }

    let group_covers_patient = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM orders grouped
               WHERE (grouped.id = $1 OR grouped.head_order_id = $1)
                 AND grouped.patient_id = $2
               UNION
               SELECT 1
               FROM appointments a
               JOIN orders grouped_order ON grouped_order.id = a.order_id
               WHERE (grouped_order.id = $1 OR grouped_order.head_order_id = $1)
                 AND a.patient_id = $2
           )"#,
    )
    .bind(order_id)
    .bind(appointment_patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, patient_id = %appointment_patient_id, "Failed to validate appointment order group coverage");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment order",
        )
    })?;

    if group_covers_patient {
        return Ok(());
    }

    let family_relation_covers_patient = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM patient_relations pr
               WHERE pr.relation_type IN ('parent', 'mother', 'father', 'child', 'spouse', 'wife', 'husband', 'sibling', 'relative', 'guardian', 'ward', 'caregiver')
                 AND (
                   (pr.patient_id = $1 AND pr.related_patient_id = $2)
                   OR (pr.patient_id = $2 AND pr.related_patient_id = $1)
                 )
           )"#,
    )
    .bind(order_patient_id)
    .bind(appointment_patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, order_patient_id = %order_patient_id, patient_id = %appointment_patient_id, "Failed to validate appointment order family relation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment order",
        )
    })?;

    if family_relation_covers_patient {
        return Ok(());
    }

    Err(err(
        StatusCode::UNPROCESSABLE_ENTITY,
        "Order does not belong to patient",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(hour: u32, minute: u32) -> chrono::NaiveTime {
        chrono::NaiveTime::from_hms_opt(hour, minute, 0).expect("valid test time")
    }

    #[test]
    fn the_patient_reads_the_doctor_only_of_a_visit_that_took_place() {
        let day = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d);
        let today = day(28).expect("valid test day");
        assert!(patient_visit_took_place("planned", day(27), today));
        assert!(patient_visit_took_place("completed", day(28), today));
        assert!(!patient_visit_took_place("planned", day(28), today));
        assert!(!patient_visit_took_place("confirmed", day(29), today));
        assert!(!patient_visit_took_place("planned", None, today));
    }

    #[test]
    fn a_future_visit_title_does_not_name_the_doctor() {
        let doctor = Some("Johannes Keller");
        let clinic = Some("Charité");
        assert_eq!(
            patient_visit_title("Johannes Keller", doctor, clinic, false),
            "Charité"
        );
        assert_eq!(
            patient_visit_title("Kardiologie – Johannes Keller", doctor, clinic, false),
            "Kardiologie"
        );
        assert_eq!(
            patient_visit_title("johannes keller ", doctor, None, false),
            "Termin"
        );
        assert_eq!(
            patient_visit_title("Kardiologie", doctor, clinic, false),
            "Kardiologie"
        );
        // A visit that took place names its doctor anyway.
        assert_eq!(
            patient_visit_title("Johannes Keller", doctor, clinic, true),
            "Johannes Keller"
        );
    }

    #[test]
    fn approval_keeps_the_reviewers_note() {
        assert_eq!(
            approve_report_note(br#"{"notes":"  Stunden geprueft  "}"#).unwrap(),
            Some("Stunden geprueft".to_string())
        );
        // No body (older clients send none, even with a JSON content type),
        // an empty object and a blank note mean no note.
        assert_eq!(approve_report_note(b"").unwrap(), None);
        assert_eq!(approve_report_note(b"  \n").unwrap(), None);
        assert_eq!(approve_report_note(b"{}").unwrap(), None);
        assert_eq!(approve_report_note(br#"{"notes":"   "}"#).unwrap(), None);
        assert_eq!(approve_report_note(br#"{"notes":null}"#).unwrap(), None);
        let rejected = approve_report_note(b"not json").unwrap_err();
        assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn concierge_preparation_is_due_ahead_of_the_service() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 10, 14).unwrap();
        let long_before = chrono::DateTime::parse_from_rfc3339("2026-10-01T08:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let (reminder_at, prep_due) = concierge_preparation_due(
            date,
            Some(time(19, 30)),
            ConciergeLeadTimes::default(),
            long_before,
        );
        // 19:30 Berlin summer time is 17:30 UTC.
        assert_eq!(reminder_at.to_rfc3339(), "2026-10-13T17:30:00+00:00");
        assert_eq!(prep_due.to_rfc3339(), "2026-10-14T15:30:00+00:00");

        // Without a start time the service is expected at 09:00.
        let (reminder_at, prep_due) = concierge_preparation_due(
            date,
            None,
            ConciergeLeadTimes {
                reminder_hours: 48,
                prep_hours: 0,
            },
            long_before,
        );
        assert_eq!(reminder_at.to_rfc3339(), "2026-10-12T07:00:00+00:00");
        assert_eq!(prep_due.to_rfc3339(), "2026-10-14T07:00:00+00:00");

        // Booked at short notice: due now, never in the past or after the start.
        let short_notice = chrono::DateTime::parse_from_rfc3339("2026-10-14T16:45:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let (reminder_at, prep_due) = concierge_preparation_due(
            date,
            Some(time(19, 30)),
            ConciergeLeadTimes::default(),
            short_notice,
        );
        assert_eq!(reminder_at, short_notice);
        assert_eq!(prep_due, short_notice);
        let after_start = short_notice + chrono::Duration::hours(3);
        let (reminder_at, _) = concierge_preparation_due(
            date,
            Some(time(19, 30)),
            ConciergeLeadTimes::default(),
            after_start,
        );
        assert_eq!(reminder_at.to_rfc3339(), "2026-10-14T17:30:00+00:00");
    }

    #[test]
    fn only_roles_that_open_and_work_on_appointments_can_own_them() {
        for role in [
            Role::Ceo,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::Concierge,
        ] {
            assert!(is_appointment_owner_role(role), "{role:?}");
        }
        for role in [
            Role::ItAdmin,
            Role::Billing,
            Role::Interpreter,
            Role::CeoAssistant,
            Role::Sales,
            Role::Patient,
        ] {
            assert!(!is_appointment_owner_role(role), "{role:?}");
        }
    }

    #[test]
    fn reminders_go_only_to_users_who_can_work_on_the_appointment() {
        let interpreter = Uuid::new_v4();
        let owner = Uuid::new_v4();
        let other = Uuid::new_v4();
        let visit = |status: &str, response: Option<&str>| ReminderAppointment {
            status: status.to_string(),
            interpreter_id: Some(interpreter),
            interpreter_response: response.map(str::to_string),
            owner_user_id: Some(owner),
        };
        let booked = visit("confirmed", Some("accepted"));

        // The interpreter only while actively booked; a patient link is not enough.
        assert_eq!(
            reminder_recipient_refusal("interpreter", interpreter, &booked, false),
            None
        );
        assert_eq!(
            reminder_recipient_refusal(
                "interpreter",
                interpreter,
                &visit("planned", Some("pending")),
                false
            ),
            None
        );
        for (who, appointment) in [
            (other, visit("confirmed", Some("accepted"))),
            (interpreter, visit("confirmed", Some("declined"))),
            (interpreter, visit("cancelled", Some("accepted"))),
        ] {
            assert_eq!(
                reminder_recipient_refusal("interpreter", who, &appointment, true),
                Some(REMINDER_INTERPRETER_NOT_BOOKED)
            );
        }

        // Assignment roles need their appointment scope: owner or patient assignment.
        for role in ["patient_manager", "concierge", "teamlead_interpreter"] {
            assert_eq!(
                reminder_recipient_refusal(role, other, &booked, false),
                Some(REMINDER_NO_APPOINTMENT_ACCESS),
                "{role}"
            );
            assert_eq!(
                reminder_recipient_refusal(role, other, &booked, true),
                None,
                "{role}"
            );
            assert_eq!(
                reminder_recipient_refusal(role, owner, &booked, false),
                None,
                "{role}"
            );
        }
        // A team lead booked as the interpreter works on the visit.
        assert_eq!(
            reminder_recipient_refusal("teamlead_interpreter", interpreter, &booked, false),
            None
        );
        assert_eq!(
            reminder_recipient_refusal("ceo", other, &booked, false),
            None
        );

        // Roles without appointments.view can neither open the appointment nor
        // complete its reminder: billing (on any visit), IT and the rest.
        for role in ["billing", "it_admin", "sales", "patient", "unknown"] {
            assert_eq!(
                reminder_recipient_refusal(role, other, &booked, true),
                Some(REMINDER_ROLE_REFUSED),
                "{role}"
            );
        }
        // The read-only CEO assistant sees the visit but could never complete it.
        assert_eq!(
            reminder_recipient_refusal("ceo_assistant", other, &booked, true),
            Some(REMINDER_ROLE_REFUSED)
        );
    }

    #[test]
    fn appointment_times_must_be_paired_and_increasing() {
        assert!(validate_appointment_time_range(None, None, None).is_ok());
        assert!(validate_appointment_time_range(Some(time(9, 0)), Some(time(10, 0)), None).is_ok());
        assert!(validate_appointment_time_range(Some(time(9, 0)), None, None).is_err());
        assert!(
            validate_appointment_time_range(Some(time(10, 0)), Some(time(10, 0)), None).is_err()
        );
        assert!(
            validate_appointment_time_range(Some(time(11, 0)), Some(time(10, 0)), None).is_err()
        );
    }

    #[test]
    fn a_visit_that_ends_on_a_later_day_may_end_at_any_time() {
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 12, d).expect("valid date");
        // 01.12 20:00 -> 02.12 10:00: the end is earlier on the clock.
        assert!(
            validate_appointment_time_range(Some(time(20, 0)), Some(time(10, 0)), Some(day(2)))
                .is_ok()
        );
        assert!(validate_appointment_time_range(None, None, Some(day(3))).is_ok());
        assert!(validate_appointment_time_range(Some(time(20, 0)), None, Some(day(2))).is_err());

        // The visit's own day is the same-day visit; an earlier day and a
        // span past the limit are refused.
        assert_eq!(
            parse_optional_end_date(Some("2026-12-01"), day(1)),
            Ok(None)
        );
        assert_eq!(parse_optional_end_date(Some(" "), day(1)), Ok(None));
        assert_eq!(parse_optional_end_date(None, day(1)), Ok(None));
        assert_eq!(
            parse_optional_end_date(Some("2026-12-02"), day(1)),
            Ok(Some(day(2)))
        );
        assert!(parse_optional_end_date(Some("2026-11-30"), day(1)).is_err());
        assert!(parse_optional_end_date(Some("02.12.2026"), day(1)).is_err());
        assert!(parse_optional_end_date(Some("2027-02-01"), day(1)).is_err());
        assert_eq!(
            appointment_span_days(day(1), Some(day(3))).collect::<Vec<_>>(),
            vec![day(1), day(2), day(3)]
        );
        assert_eq!(
            appointment_span_days(day(1), None).collect::<Vec<_>>(),
            vec![day(1)]
        );
    }

    #[test]
    fn spans_overlap_across_midnight() {
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 12, d).expect("valid date");
        let overnight =
            AppointmentSpan::new(day(1), Some(day(2)), Some(time(20, 0)), Some(time(10, 0)));
        let timed = |d, from: (u32, u32), to: (u32, u32)| {
            AppointmentSpan::new(
                day(d),
                None,
                Some(time(from.0, from.1)),
                Some(time(to.0, to.1)),
            )
        };
        // Inside the span on either day.
        assert!(overnight.overlaps(&timed(1, (21, 0), (22, 0))));
        assert!(overnight.overlaps(&timed(2, (8, 0), (9, 0))));
        assert!(timed(2, (9, 30), (11, 0)).overlaps(&overnight));
        // Before it starts and from the minute it ends.
        assert!(!overnight.overlaps(&timed(1, (18, 0), (20, 0))));
        assert!(!overnight.overlaps(&timed(2, (10, 0), (11, 0))));
        assert!(!overnight.overlaps(&timed(3, (8, 0), (9, 0))));
        // A visit without times takes its days in full.
        assert!(overnight.overlaps(&AppointmentSpan::new(day(2), None, None, None)));
        let stay = AppointmentSpan::new(day(1), Some(day(3)), None, None);
        assert!(stay.overlaps(&timed(3, (23, 0), (23, 30))));
        assert!(!stay.overlaps(&timed(4, (0, 0), (1, 0))));
    }

    #[test]
    fn appointment_query_date_range_must_be_increasing() {
        let earlier = chrono::NaiveDate::from_ymd_opt(2026, 7, 17);
        let later = chrono::NaiveDate::from_ymd_opt(2026, 7, 18);

        assert_eq!(
            validate_query_date_range(later, earlier),
            Err("date_to must be on or after date_from")
        );
        assert!(validate_query_date_range(earlier, later).is_ok());
    }

    #[test]
    fn all_day_appointments_overlap_every_timed_slot_on_the_same_date() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 7, 17).expect("valid date");
        let all_day = AppointmentSpan::new(date, None, None, None);
        let morning = AppointmentSpan::new(date, None, Some(time(9, 0)), Some(time(10, 0)));
        let next = AppointmentSpan::new(date, None, Some(time(10, 0)), Some(time(11, 0)));
        assert!(all_day.overlaps(&morning));
        assert!(morning.overlaps(&all_day));
        assert!(!morning.overlaps(&next));
    }

    #[test]
    fn appointment_statuses_only_move_forward_or_to_cancelled() {
        assert!(is_allowed_appointment_status_transition(
            "planned", "planned"
        ));
        assert!(is_allowed_appointment_status_transition(
            "planned",
            "completed"
        ));
        assert!(is_allowed_appointment_status_transition(
            "confirmed",
            "cancelled"
        ));
        assert!(!is_allowed_appointment_status_transition(
            "in_progress",
            "confirmed"
        ));
        assert!(!is_allowed_appointment_status_transition(
            "completed",
            "planned"
        ));
        assert!(!is_allowed_appointment_status_transition(
            "cancelled",
            "confirmed"
        ));
    }

    #[test]
    fn completion_opens_on_the_appointment_date() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 9, 25).expect("valid date");

        assert!(completion_precedes_appointment_date(
            chrono::NaiveDate::from_ymd_opt(2026, 10, 5).expect("valid date"),
            today,
        ));
        assert!(completion_precedes_appointment_date(
            chrono::NaiveDate::from_ymd_opt(2026, 9, 26).expect("valid date"),
            today,
        ));
        assert!(!completion_precedes_appointment_date(today, today));
        assert!(!completion_precedes_appointment_date(
            chrono::NaiveDate::from_ymd_opt(2026, 9, 24).expect("valid date"),
            today,
        ));
    }

    #[test]
    fn automatic_due_dates_use_berlin_daylight_saving_time() {
        let summer = appointment_due_at(
            chrono::NaiveDate::from_ymd_opt(2026, 7, 17).expect("valid date"),
            Some(time(9, 0)),
            9,
        );
        let winter = appointment_due_at(
            chrono::NaiveDate::from_ymd_opt(2026, 1, 17).expect("valid date"),
            Some(time(9, 0)),
            9,
        );

        assert_eq!(summer.to_rfc3339(), "2026-07-17T07:00:00+00:00");
        assert_eq!(winter.to_rfc3339(), "2026-01-17T08:00:00+00:00");
    }

    #[test]
    fn concierge_receipts_are_due_after_the_service_ends() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 26).expect("valid date");
        // A dinner from 19:00 to 21:30 cannot have its receipts collected at 18:00.
        assert_eq!(
            concierge_receipts_due_at(date, Some(time(21, 30))).to_rfc3339(),
            "2026-09-26T19:30:00+00:00"
        );
        // Daytime services and services without a time keep the 18:00 deadline.
        assert_eq!(
            concierge_receipts_due_at(date, Some(time(11, 0))).to_rfc3339(),
            "2026-09-26T16:00:00+00:00"
        );
        assert_eq!(
            concierge_receipts_due_at(date, None).to_rfc3339(),
            "2026-09-26T16:00:00+00:00"
        );
    }

    #[test]
    fn patient_visit_notices_name_the_visit_and_its_slot_in_both_languages() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 17).expect("valid date");
        assert_eq!(
            patient_notice_slot(date, Some(time(14, 0))),
            "17.12.2026 14:00"
        );
        assert_eq!(patient_notice_slot(date, None), "17.12.2026");

        let (title, body) = patient_appointment_notice_texts(
            PatientAppointmentNotice::Rescheduled,
            "MRT Knie",
            "17.12.2026 14:00",
            Some("15.12.2026 09:00"),
            1,
        );
        assert_eq!(title.ru, "Приём перенесён");
        assert_eq!(title.de, "Termin verschoben");
        assert_eq!(title.uk, "Візит перенесено");
        assert_eq!(title.en, "Visit rescheduled");
        assert_eq!(body.ru, "MRT Knie: 15.12.2026 09:00 → 17.12.2026 14:00");
        assert_eq!(body.de, body.ru);
        assert_eq!(body.en, body.ru);

        // A series change is one notice that says how many visits follow.
        let (_, body) = patient_appointment_notice_texts(
            PatientAppointmentNotice::Cancelled,
            "Physiotherapie",
            "17.12.2026 14:00",
            None,
            3,
        );
        assert_eq!(
            body.ru,
            "Physiotherapie · 17.12.2026 14:00 (и ещё приёмов серии: 2)"
        );
        assert_eq!(
            body.de,
            "Physiotherapie · 17.12.2026 14:00 (und weitere Termine der Serie: 2)"
        );
        assert_eq!(
            body.en,
            "Physiotherapie · 17.12.2026 14:00 (and further visits of the series: 2)"
        );
        assert_eq!(
            PatientAppointmentNotice::Added.kind(),
            "patient_appointment_added"
        );
        assert_eq!(
            PatientAppointmentNotice::Confirmed.kind(),
            "patient_appointment_confirmed"
        );
    }

    #[test]
    fn normalize_additional_doctors_dedupes_strips_primary_and_guards_type() {
        let primary = Uuid::new_v4();
        let co_a = Uuid::new_v4();
        let co_b = Uuid::new_v4();
        let clinic_a = Uuid::new_v4();
        let clinic_b = Uuid::new_v4();

        assert_eq!(
            normalize_additional_doctors("medical", Some(primary), None),
            Ok(None)
        );
        assert_eq!(
            normalize_additional_doctors("non_medical", None, Some(&[])),
            Ok(Some(Vec::new()))
        );
        assert_eq!(
            normalize_additional_doctors(
                "non_medical",
                None,
                Some(&[AdditionalAppointmentDoctorInput {
                    provider_id: clinic_a,
                    doctor_id: co_a,
                }]),
            ),
            Err("Additional doctors are only allowed for medical appointments")
        );

        let normalized = normalize_additional_doctors(
            "medical",
            Some(primary),
            Some(&[
                AdditionalAppointmentDoctorInput {
                    provider_id: clinic_a,
                    doctor_id: primary,
                },
                AdditionalAppointmentDoctorInput {
                    provider_id: clinic_a,
                    doctor_id: co_a,
                },
                AdditionalAppointmentDoctorInput {
                    provider_id: clinic_b,
                    doctor_id: co_a,
                },
                AdditionalAppointmentDoctorInput {
                    provider_id: clinic_b,
                    doctor_id: co_b,
                },
            ]),
        )
        .expect("valid additional doctors")
        .expect("Some list");

        assert_eq!(
            normalized,
            vec![
                AdditionalAppointmentDoctorInput {
                    provider_id: clinic_a,
                    doctor_id: co_a,
                },
                AdditionalAppointmentDoctorInput {
                    provider_id: clinic_b,
                    doctor_id: co_b,
                },
            ]
        );
        assert_eq!(
            collect_appointment_doctor_ids(Some(primary), &normalized),
            vec![primary, co_a, co_b]
        );
    }
}
