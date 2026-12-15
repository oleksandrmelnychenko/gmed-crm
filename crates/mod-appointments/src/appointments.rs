use crate::interpreter_booking_links as booking_links;
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::Datelike;
use gmed_doc_engine::patient_notice_language::Texts as PatientNoticeTexts;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::access::resource_access::{
    AccessCapability, ResourceAccessDecision, ResourceAccessRequest, ResourceType,
};
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;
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

#[derive(Debug, Clone, Default)]
pub struct PatientViewRuleSummary {
    pub denied_record_ids: Vec<Uuid>,
    pub allowed_record_ids: Vec<Uuid>,
    pub all_decision: Option<bool>,
}

impl PatientViewRuleSummary {
    pub fn decision(&self, patient_id: Uuid) -> Option<bool> {
        if self.denied_record_ids.contains(&patient_id) {
            Some(false)
        } else if self.allowed_record_ids.contains(&patient_id) {
            Some(true)
        } else {
            self.all_decision
        }
    }

    pub fn all_decision(&self) -> Option<bool> {
        self.all_decision
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct AutoPreparationDocumentSendSummary {
    pub template_count: usize,
    pub generated_document_count: usize,
    pub reused_document_count: usize,
    pub portal_release_count: usize,
    pub marked_sent: bool,
}

pub struct ReverseServiceInput<'a> {
    pub leistung_id: Uuid,
    pub reason: &'a str,
    pub allow_credit_note: bool,
    pub actor: &'a AuthUser,
    pub origin: &'static str,
    pub origin_id: Option<Uuid>,
}

pub trait AppointmentsDeps: Clone + Send + Sync + 'static {
    type ServiceReversal: Send + Sync;
    type ClosedVideoCalls: Send + Sync;

    fn ensure_assigned_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn ensure_patient_processing_allows(
        &self,
        state: &AppState,
        patient_id: Uuid,
        blocked: &str,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<PatientViewRuleSummary, axum::response::Response>> + Send;

    fn order_paused_for_new_work(&self) -> axum::response::Response;

    fn line_billed_sql(&self) -> &'static str;

    fn sync_order_total_estimated(
        &self,
        conn: &mut sqlx::PgConnection,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), sqlx::Error>> + Send;

    fn ensure_order_steps_open(
        &self,
        state: &AppState,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn can_access_order_preparation(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
        patient_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn auto_send_provider_preparation_documents(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        appointment_id: Uuid,
    ) -> impl std::future::Future<
        Output = Result<AutoPreparationDocumentSendSummary, axum::response::Response>,
    > + Send;

    fn is_valid_reversal_reason(&self, reason: &str) -> bool;

    fn preview_order_service_reversal_json(
        &self,
        conn: &mut sqlx::PgConnection,
        line_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Option<serde_json::Value>, sqlx::Error>> + Send;

    fn reverse_order_service_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        request: ReverseServiceInput<'_>,
    ) -> impl std::future::Future<Output = Result<Self::ServiceReversal, axum::response::Response>> + Send;

    fn reversal_order_id(&self, reversal: &Self::ServiceReversal) -> Uuid;

    fn reversal_credit_notes_json(
        &self,
        reversal: &Self::ServiceReversal,
    ) -> Vec<serde_json::Value>;

    fn reversal_to_json(&self, reversal: &Self::ServiceReversal) -> serde_json::Value;

    fn discard_reversal_documents(
        &self,
        reversal: &mut Self::ServiceReversal,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn publish_reversal(
        &self,
        state: &AppState,
        user_id: Uuid,
        reversal: &Self::ServiceReversal,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send;

    fn close_appointment_video_calls_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        appointment_ids: &[Uuid],
        actor: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<Self::ClosedVideoCalls, sqlx::Error>> + Send;

    fn publish_closed_video_calls(
        &self,
        state: &AppState,
        closed: Self::ClosedVideoCalls,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn publish_recently_closed_appointment_video_calls(
        &self,
        state: &AppState,
        appointment_ids: &[Uuid],
    ) -> impl std::future::Future<Output = ()> + Send;
}

#[allow(unused_imports)]
pub use access_helpers::{
    CEO_INTERPRETER_SELF_ONLY_CODE, CEO_INTERPRETER_SELF_ONLY_MESSAGE, coded_err,
    initial_interpreter_response, is_active_ceo, patient_denied_by_explicit_rule,
};
pub use billing_sync::{
    run_interpreter_report_billing_sync_once_with_deps,
    spawn_interpreter_report_billing_sync_scheduler_with_deps,
};
#[allow(unused_imports)]
pub use cancellation_artifacts::{
    OrderAppointmentCancellation, cancel_open_appointments_in_tx_with_deps,
    cancel_open_order_appointments_in_tx_with_deps,
    cancel_slot_of_cancelled_service_in_tx_with_deps, order_appointments_to_cancel_preview,
    publish_cancelled_order_appointments_with_deps, publish_cancelled_service_slot_with_deps,
};
pub use checklists_comms::{
    run_appointment_reminder_delivery_once, spawn_appointment_reminder_delivery_scheduler,
};
#[allow(unused_imports)]
pub use listing_meta::is_blocked_slot;
#[allow(unused_imports)]
pub use models::{
    AdditionalAppointmentDoctorInput, InterpreterReportBillingSyncSummary, MAX_ADDITIONAL_DOCTORS,
};
#[allow(unused_imports)]
pub use requests_portal::cancel_open_appointment_request_with_deps;
#[allow(unused_imports)]
pub use series_conflicts::{
    collect_appointment_doctor_ids, load_appointments_additional_doctors_in_tx,
    normalize_additional_doctors, replace_appointment_additional_doctors_in_tx,
    validate_additional_doctors,
};
#[allow(unused_imports)]
pub use series_scheduling::{
    APPOINTMENT_ALL_DAY_WITH_TIMES, APPOINTMENT_MAX_EXTRA_DAYS, APPOINTMENT_ONLINE_INVALID_CODE,
    AppointmentSpan, ONLINE_APPOINTMENT_WINDOW_AFTER_MINUTES,
    ONLINE_APPOINTMENT_WINDOW_BEFORE_MINUTES, appointment_last_day, appointment_time_range_refusal,
    ensure_all_day_without_times, normalize_end_date, online_appointment_call_allowed_at,
    online_appointment_window_utc, parse_optional_end_date, parse_optional_time,
    validate_appointment_online, validate_appointment_time_range,
};
#[allow(unused_imports)]
pub use workflow_artifacts::{
    complete_interpreter_assignment_tasks_in_tx, sync_interpreter_assignment_task,
};

pub fn router_with_deps<D: AppointmentsDeps>(deps: D) -> Router<AppState> {
    let d_my_apts = deps.clone();
    let d_my_reqs = deps.clone();
    let d_create_my_req = deps.clone();
    let d_withdraw_req = deps.clone();
    let d_cancel_req = deps.clone();
    let d_release_portal = deps.clone();
    let d_conflicts = deps.clone();
    let d_attention = deps.clone();
    let d_list_reqs = deps.clone();
    let d_review_req = deps.clone();
    let d_convert_req = deps.clone();
    let d_list_apts = deps.clone();
    let d_create_apt = deps.clone();
    let d_get_apt = deps.clone();
    let d_delete_apt = deps.clone();
    let d_update_apt = deps.clone();
    let d_update_status = deps.clone();
    let d_order_batch = deps.clone();
    let d_order_busy = deps.clone();
    let d_approve_report = deps;

    Router::new()
        .route(
            "/me/appointments",
            get(move |state, auth| list_my_appointments(state, auth, d_my_apts.clone())),
        )
        .route(
            "/me/appointment-requests",
            get(move |state, auth| list_my_appointment_requests(state, auth, d_my_reqs.clone()))
                .post(move |state, auth, body| {
                    create_my_appointment_request(state, auth, body, d_create_my_req.clone())
                }),
        )
        .route(
            "/me/appointment-requests/{id}/withdraw",
            post(move |state, auth, path, body| {
                withdraw_my_appointment_request(state, auth, path, body, d_withdraw_req.clone())
            }),
        )
        .route(
            "/appointments/requests/{id}/cancel",
            post(move |state, auth, path, body| {
                cancel_appointment_request(state, auth, path, body, d_cancel_req.clone())
            }),
        )
        .route(
            "/orders/{id}/appointments/release-to-portal",
            post(move |state, auth, path| {
                release_order_appointments_to_portal(state, auth, path, d_release_portal.clone())
            }),
        )
        .route("/appointments/meta/interpreters", get(list_interpreters))
        .route("/appointments/meta/staff", get(list_staff))
        .route(
            "/appointments/meta/conflicts",
            get(move |state, auth, query| get_conflicts(state, auth, query, d_conflicts.clone())),
        )
        .route(
            "/appointments/meta/attention",
            get(move |state, auth, query| {
                list_attention_items(state, auth, query, d_attention.clone())
            }),
        )
        .route(
            "/appointments/requests",
            get(move |state, auth, query| {
                list_appointment_requests(state, auth, query, d_list_reqs.clone())
            }),
        )
        .route("/appointments/my-reports", get(list_my_reports))
        .route(
            "/appointments/requests/{id}/review",
            post(move |state, auth, path, body| {
                review_appointment_request(state, auth, path, body, d_review_req.clone())
            }),
        )
        .route(
            "/appointments/requests/{id}/convert",
            post(move |state, auth, path, body| {
                convert_appointment_request(state, auth, path, body, d_convert_req.clone())
            }),
        )
        .route(
            "/appointments",
            get(move |state, auth, query| {
                list_appointments(state, auth, query, d_list_apts.clone())
            })
            .post(move |state, auth, body| {
                create_appointment(state, auth, body, d_create_apt.clone())
            }),
        )
        .route(
            "/appointments/{id}",
            get(move |state, auth, path| get_appointment(state, auth, path, d_get_apt.clone()))
                .delete(move |state, auth, path| {
                    delete_appointment(state, auth, path, d_delete_apt.clone())
                }),
        )
        .route(
            "/appointments/{id}/update",
            post(move |state, auth, path, body| {
                update_appointment(state, auth, path, body, d_update_apt.clone())
            }),
        )
        .route(
            "/appointments/{id}/status",
            post(move |state, auth, path, body| {
                update_status(state, auth, path, body, d_update_status.clone())
            }),
        )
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
            post(move |state, auth, path, body| {
                order_batch::create_order_appointments(
                    state,
                    auth,
                    path,
                    body,
                    d_order_batch.clone(),
                )
            }),
        )
        .route(
            "/orders/{id}/appointments/busy",
            get(move |state, auth, path, query| {
                order_batch::list_order_busy_time(state, auth, path, query, d_order_busy.clone())
            }),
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
        .route(
            "/appointments/{id}/report/approve",
            post(move |state, auth, path, body| {
                approve_report(state, auth, path, body, d_approve_report.clone())
            }),
        )
        .route("/appointments/{id}/report/reject", post(reject_report))
}
