use super::*;

pub(super) const APPOINTMENT_SCHEDULE_CONSTRAINTS: &[&str] = &[
    "appointments_patient_schedule_excl",
    "appointments_interpreter_schedule_excl",
    "appointments_doctor_schedule_excl",
];

pub(super) const INTERPRETER_HOURS_SERVICE_KEY: &str = "interpreter_hours";

pub(super) const MEDICAL_TREATMENT_ORGANIZATION_SERVICE_KEY: &str = "treatment_organization";

pub(super) const INTERPRETER_REPORT_BILLING_SYNC_INTERVAL_SECS: u64 = 60 * 60;

pub(super) const CONCIERGE_COORDINATE_TASK_PREFIX: &str = "Coordinate concierge service:";

pub(super) const CONCIERGE_RECEIPTS_TASK_PREFIX: &str = "Collect concierge receipts:";

pub(super) const CONCIERGE_REMINDER_PREFIX: &str = "Upcoming concierge service:";

pub(super) const CONCIERGE_CHECKLIST_ITEMS: [(&str, &str); 4] = [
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
    pub leistungen_created: u64,
    pub planned_lines_consumed: u64,
    pub already_synced: u64,
    pub missing_order: u64,
    pub missing_catalog: u64,
}

pub(super) struct InterpreterReportBillingCandidate {
    pub(super) report_id: Uuid,
    pub(super) appointment_id: Uuid,
    pub(super) order_id: Option<Uuid>,
    pub(super) patient_id: Uuid,
    pub(super) appointment_title: String,
    pub(super) appointment_date: chrono::NaiveDate,
    pub(super) interpreter_name: String,
    pub(super) hours: rust_decimal::Decimal,
    pub(super) approved_by: Option<Uuid>,
    pub(super) approved_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub(super) struct AgencyServiceBillingItem {
    pub(super) id: Uuid,
    pub(super) price_version_id: Option<Uuid>,
    pub(super) service_key: String,
    pub(super) service_name: String,
    pub(super) unit_price: rust_decimal::Decimal,
    pub(super) currency: String,
    pub(super) vat_rate: rust_decimal::Decimal,
}

pub const MAX_ADDITIONAL_DOCTORS: usize = 20;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AdditionalAppointmentDoctorInput {
    pub provider_id: Uuid,
    pub doctor_id: Uuid,
}

#[derive(Deserialize)]
pub(super) struct CreateAppointment {
    pub(super) patient_id: Uuid,
    pub(super) followup_milestone: Option<String>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    #[serde(default)]
    pub(super) additional_doctors: Option<Vec<AdditionalAppointmentDoctorInput>>,
    pub(super) owner_user_id: Option<Uuid>,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) interpreter_needed: Option<bool>,
    pub(super) order_id: Option<Uuid>,
    pub(super) appointment_type: String,
    pub(super) skip_medical_provider_binding: Option<bool>,
    pub(super) care_path_kind: Option<String>,
    pub(super) title: String,
    pub(super) date: String,
    pub(super) end_date: Option<String>,
    pub(super) time_start: Option<String>,
    pub(super) time_end: Option<String>,
    #[serde(default)]
    pub(super) all_day: bool,
    #[serde(default)]
    pub(super) is_online: bool,
    pub(super) location: Option<String>,
    pub(super) category: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) recurrence_frequency: Option<String>,
    pub(super) recurrence_interval: Option<i32>,
    pub(super) recurrence_count: Option<i32>,
    pub(super) recurrence_until: Option<String>,
    #[serde(default)]
    pub(super) skip_concierge_bootstrap: bool,
}

#[derive(Deserialize)]
pub(super) struct UpdateAppointment {
    pub(super) provider_id: Option<Uuid>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) followup_milestone: Option<Option<String>>,
    pub(super) doctor_id: Option<Uuid>,
    #[serde(default)]
    pub(super) additional_doctors: Option<Vec<AdditionalAppointmentDoctorInput>>,
    pub(super) owner_user_id: Option<Uuid>,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) interpreter_needed: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_uuid")]
    pub(super) order_id: Option<Option<Uuid>>,
    pub(super) appointment_type: Option<String>,
    pub(super) skip_medical_provider_binding: Option<bool>,
    pub(super) care_path_kind: Option<String>,
    pub(super) checklist_phase: Option<String>,
    pub(super) title: String,
    pub(super) date: String,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) end_date: Option<Option<String>>,
    pub(super) time_start: Option<String>,
    pub(super) time_end: Option<String>,
    pub(super) all_day: Option<bool>,
    #[serde(default)]
    pub(super) is_online: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) location: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) category: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) notes: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) patient_plan_text: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) patient_preparation_note: Option<Option<String>>,
    pub(super) recurrence_frequency: Option<String>,
    pub(super) recurrence_interval: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_i32")]
    pub(super) recurrence_count: Option<Option<i32>>,
    #[serde(default, deserialize_with = "deserialize_explicit_nullable_string")]
    pub(super) recurrence_until: Option<Option<String>>,
    pub(super) recurrence_scope: Option<String>,
}

pub(super) fn deserialize_explicit_nullable_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

pub(super) fn deserialize_explicit_nullable_i32<'de, D>(
    deserializer: D,
) -> Result<Option<Option<i32>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<i32>::deserialize(deserializer)?))
}

pub(super) fn is_valid_followup_milestone(value: &str) -> bool {
    matches!(
        value,
        "post_1w" | "post_1m" | "post_6m" | "doctor" | "package_end"
    )
}

pub(super) fn deserialize_explicit_nullable_uuid<'de, D>(
    deserializer: D,
) -> Result<Option<Option<Uuid>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<Uuid>::deserialize(deserializer)?))
}

#[derive(Clone)]
pub(super) struct AppointmentRecurrence {
    pub(super) frequency: String,
    pub(super) interval: i32,
    pub(super) count: Option<i32>,
    pub(super) until: Option<chrono::NaiveDate>,
    pub(super) end_mode: String,
}

#[derive(Deserialize)]
pub(super) struct StatusUpdate {
    pub(super) status: String,
    pub(super) recurrence_scope: Option<String>,
    #[serde(default)]
    pub(super) reverse_billing: Option<bool>,
    pub(super) billing_reversal_reason: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AppointmentRecurrenceScope {
    Single,
    Following,
    Series,
}

pub(super) struct AppointmentUpdateTarget {
    pub(super) id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) interpreter_response: Option<String>,
    pub(super) date: chrono::NaiveDate,
    pub(super) end_date: Option<chrono::NaiveDate>,
    pub(super) time_start: Option<chrono::NaiveTime>,
    pub(super) time_end: Option<chrono::NaiveTime>,
    pub(super) location: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct AssignInterpreter {
    #[serde(default)]
    pub(super) interpreter_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct InterpreterResponseReq {
    pub(super) response: String,
    pub(super) comment: Option<String>,
}

pub(super) const INTERPRETER_RESPONSE_COMMENT_MAX_CHARS: usize = 1000;

#[derive(Deserialize)]
pub(super) struct ChecklistItem {
    pub(super) phase: String,
    pub(super) item_text: String,
}

#[derive(Deserialize)]
pub(super) struct SubmitReport {
    pub(super) hours: f64,
    pub(super) report_text: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateReminder {
    pub(super) user_id: Uuid,
    pub(super) remind_at: String,
    pub(super) title: String,
    pub(super) description: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateCommunication {
    pub(super) target_type: String,
    pub(super) direction: String,
    pub(super) channel: String,
    pub(super) status: String,
    pub(super) subject: String,
    pub(super) message: Option<String>,
    pub(super) contact_name: Option<String>,
    pub(super) due_at: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateCommunicationStatus {
    pub(super) status: String,
}

#[derive(Deserialize)]
pub(super) struct RejectReport {
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Default)]
pub(super) struct ApproveReport {
    pub(super) notes: Option<String>,
    pub(super) expected_hours: Option<f64>,
}

pub(super) fn parse_approve_report(body: &[u8]) -> Result<ApproveReport, axum::response::Response> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(ApproveReport::default());
    }
    serde_json::from_slice(body)
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid approval body"))
}

pub(super) fn approve_report_note(body: &[u8]) -> Result<Option<String>, axum::response::Response> {
    Ok(parse_approve_report(body)?
        .notes
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty()))
}

pub(super) fn approve_report_expected_hours(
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
pub(super) struct ListAppointmentsQuery {
    pub(super) search: Option<String>,
    pub(super) appointment_type: Option<String>,
    pub(super) care_path_kind: Option<String>,
    pub(super) status: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) provider_taxonomy_node_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) owner_user_id: Option<Uuid>,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) date_from: Option<String>,
    pub(super) date_to: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ListAppointmentRequestsQuery {
    pub(super) status: Option<String>,
    pub(super) patient_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct CreateMyAppointmentRequest {
    pub(super) appointment_type: String,
    pub(super) care_path_kind: Option<String>,
    pub(super) order_id: Option<Uuid>,
    pub(super) preferred_date_from: Option<String>,
    pub(super) preferred_date_to: Option<String>,
    pub(super) preferred_time_of_day: Option<String>,
    pub(super) requested_provider_id: Option<Uuid>,
    pub(super) requested_doctor_id: Option<Uuid>,
    pub(super) specialty: Option<String>,
    pub(super) location: Option<String>,
    pub(super) reason: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ReviewAppointmentRequest {
    pub(super) status: String,
    pub(super) review_note: Option<String>,
}

#[derive(Deserialize, Default)]
pub(super) struct CancelAppointmentRequestBody {
    pub(super) reason: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ConvertAppointmentRequest {
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) owner_user_id: Option<Uuid>,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) skip_medical_provider_binding: Option<bool>,
    pub(super) title: String,
    pub(super) date: String,
    pub(super) end_date: Option<String>,
    pub(super) time_start: Option<String>,
    pub(super) time_end: Option<String>,
    #[serde(default)]
    pub(super) is_online: bool,
    pub(super) location: Option<String>,
    pub(super) category: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct AppointmentConflictsQuery {
    pub(super) patient_id: Uuid,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) doctor_ids: Option<String>,
    pub(super) appointment_id: Option<Uuid>,
    pub(super) date: String,
    pub(super) end_date: Option<String>,
    pub(super) time_start: Option<String>,
    pub(super) time_end: Option<String>,
}

#[derive(Serialize)]
pub(super) struct InterpreterOptionResponse {
    pub(super) id: Uuid,
    pub(super) name: String,
    pub(super) role: String,
    pub(super) assignable: bool,
}

#[derive(Serialize)]
pub(super) struct StaffOptionResponse {
    pub(super) id: Uuid,
    pub(super) name: String,
    pub(super) role: String,
}

pub(super) struct AppointmentCommunicationContext {
    pub(super) appointment_id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) appointment_type: String,
    pub(super) interpreter_id: Option<Uuid>,
    pub(super) owner_user_id: Option<Uuid>,
}
