use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::patient_notice_language::Texts as PatientNoticeTexts;
use crate::routes::me::resolve_self_patient_id;
use crate::services::interpreter_booking_links as booking_links;
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::Datelike;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::access::resource_access::{
    AccessCapability, ResourceAccessDecision, ResourceAccessRequest, ResourceType,
};
use gmed_domain::role::Role;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

mod access_helpers;
mod billing_sync;
mod cancellation_artifacts;
mod checklists_comms;
mod crud;
mod interpreter_bookings;
mod interpreter_reports;
mod listing_meta;
mod models;
mod order_batch;
mod order_interpreters;
mod requests_conversion;
mod requests_portal;
mod series_conflicts;
mod series_scheduling;
mod status_transitions;
#[cfg(test)]
mod tests;
mod updates_prepare;
mod updates_status;
mod workflow_artifacts;

use access_helpers::*;
use billing_sync::*;
use cancellation_artifacts::*;
use checklists_comms::*;
use crud::*;
use interpreter_bookings::*;
use interpreter_reports::*;
use listing_meta::*;
use models::*;
use requests_conversion::*;
use requests_portal::*;
use series_conflicts::*;
use series_scheduling::*;
use status_transitions::*;
use updates_prepare::*;
use updates_status::*;
use workflow_artifacts::*;

#[allow(unused_imports)]
pub(crate) use access_helpers::patient_denied_by_explicit_rule;
#[allow(unused_imports)]
pub(super) use access_helpers::{
    CEO_INTERPRETER_SELF_ONLY_CODE, CEO_INTERPRETER_SELF_ONLY_MESSAGE, coded_err,
    initial_interpreter_response, is_active_ceo,
};
pub use billing_sync::{
    run_interpreter_report_billing_sync_once, spawn_interpreter_report_billing_sync_scheduler,
};
#[allow(unused_imports)]
pub(crate) use cancellation_artifacts::{
    OrderAppointmentCancellation, cancel_open_appointments_in_tx,
    cancel_open_order_appointments_in_tx, cancel_slot_of_cancelled_service_in_tx,
    order_appointments_to_cancel_preview, publish_cancelled_order_appointments,
    publish_cancelled_service_slot,
};
pub use checklists_comms::{
    run_appointment_reminder_delivery_once, spawn_appointment_reminder_delivery_scheduler,
};
#[allow(unused_imports)]
pub(crate) use listing_meta::is_blocked_slot;
#[allow(unused_imports)]
pub(crate) use models::AdditionalAppointmentDoctorInput;
pub use models::InterpreterReportBillingSyncSummary;
#[allow(unused_imports)]
pub(super) use models::MAX_ADDITIONAL_DOCTORS;
#[allow(unused_imports)]
pub(super) use requests_portal::cancel_open_appointment_request;
#[allow(unused_imports)]
pub(crate) use series_conflicts::normalize_additional_doctors;
#[allow(unused_imports)]
pub(super) use series_conflicts::{
    collect_appointment_doctor_ids, load_appointments_additional_doctors_in_tx,
    replace_appointment_additional_doctors_in_tx, validate_additional_doctors,
};
#[allow(unused_imports)]
pub(crate) use series_scheduling::{
    APPOINTMENT_ALL_DAY_WITH_TIMES, APPOINTMENT_MAX_EXTRA_DAYS, AppointmentSpan,
    appointment_last_day, appointment_time_range_refusal, ensure_all_day_without_times,
    normalize_end_date, parse_optional_end_date, parse_optional_time,
    validate_appointment_time_range,
};
#[allow(unused_imports)]
pub(crate) use workflow_artifacts::{
    complete_interpreter_assignment_tasks_in_tx, sync_interpreter_assignment_task,
};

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
