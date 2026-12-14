#![allow(clippy::result_large_err)]

use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_server_core::{audit, auth::middleware::AuthUser, realtime, state::AppState};

mod handlers;
mod operations;
mod task_sync;

use handlers::*;
use operations::*;
use task_sync::*;

#[allow(unused_imports)]
pub use handlers::{
    ORDER_CHECKLIST_CLOSED_CODE, order_checklist_closed, task_reopen_blocked_by_closed_order,
};
#[allow(unused_imports)]
pub use task_sync::{
    ChecklistItemSync, TaskCompletedChecklistItem, complete_checklist_items_for_task,
    ensure_default_order_workflow, publish_checklist_item_changes,
    resolve_items_of_cancelled_order_in_tx, resolve_passed_phase_items,
    sync_checklist_items_for_task_status,
};

pub trait WorkflowChecklistsDeps: Clone + Send + Sync + 'static {
    fn can_access_order_preparation(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
        patient_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn reads_full_orders(&self, auth: &AuthUser) -> bool;

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;
}

pub fn router_with_deps<D: WorkflowChecklistsDeps>(deps: D) -> Router<AppState> {
    let d_list_pt = deps.clone();
    let d_add_pt = deps.clone();
    let d_complete_pt = deps.clone();
    let d_not_req_pt = deps.clone();
    let d_reopen_pt = deps.clone();
    let d_list_ord = deps.clone();
    let d_add_ord = deps.clone();
    let d_complete_ord = deps.clone();
    let d_not_req_ord = deps.clone();
    let d_reopen_ord = deps;
    Router::new()
        .route(
            "/patients/{patient_id}/workflow-checklist",
            get(move |state, auth, path| {
                list_patient_workflow_checklist(state, auth, path, d_list_pt.clone())
            })
            .post(move |state, auth, path, body| {
                add_patient_workflow_item(state, auth, path, body, d_add_pt.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/workflow-checklist/{item_id}/complete",
            post(move |state, auth, path| {
                complete_patient_workflow_item(state, auth, path, d_complete_pt.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/workflow-checklist/{item_id}/not-required",
            post(move |state, auth, path| {
                mark_patient_workflow_item_not_required(state, auth, path, d_not_req_pt.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/workflow-checklist/{item_id}/reopen",
            post(move |state, auth, path| {
                reopen_patient_workflow_item(state, auth, path, d_reopen_pt.clone())
            }),
        )
        .route(
            "/orders/{order_id}/workflow-checklist",
            get(move |state, auth, path| {
                list_order_workflow_checklist(state, auth, path, d_list_ord.clone())
            })
            .post(move |state, auth, path, body| {
                add_order_workflow_item(state, auth, path, body, d_add_ord.clone())
            }),
        )
        .route(
            "/orders/{order_id}/workflow-checklist/{item_id}/complete",
            post(move |state, auth, path| {
                complete_order_workflow_item(state, auth, path, d_complete_ord.clone())
            }),
        )
        .route(
            "/orders/{order_id}/workflow-checklist/{item_id}/not-required",
            post(move |state, auth, path| {
                mark_order_workflow_item_not_required(state, auth, path, d_not_req_ord.clone())
            }),
        )
        .route(
            "/orders/{order_id}/workflow-checklist/{item_id}/reopen",
            post(move |state, auth, path| {
                reopen_order_workflow_item(state, auth, path, d_reopen_ord.clone())
            }),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotRequiredReason {
    Manual,
    PhasePassed,
    TaskCancelled,
    OrderCancelled,
}

impl NotRequiredReason {
    fn as_str(self) -> &'static str {
        match self {
            NotRequiredReason::Manual => "manual",
            NotRequiredReason::PhasePassed => "phase_passed",
            NotRequiredReason::TaskCancelled => "task_cancelled",
            NotRequiredReason::OrderCancelled => "order_cancelled",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChecklistItemChange {
    Completed,
    NotRequired(NotRequiredReason),
    Reopened,
}

impl ChecklistItemChange {
    fn audit_action(self) -> &'static str {
        match self {
            ChecklistItemChange::Completed => "workflow_checklist_item_completed",
            ChecklistItemChange::NotRequired(_) => "workflow_checklist_item_not_required",
            ChecklistItemChange::Reopened => "workflow_checklist_item_reopened",
        }
    }

    fn realtime_event(self) -> &'static str {
        match self {
            ChecklistItemChange::Completed => "workflow_checklist_item.completed",
            ChecklistItemChange::NotRequired(_) | ChecklistItemChange::Reopened => {
                "workflow_checklist_item.updated"
            }
        }
    }
}

#[derive(Clone, Copy)]
struct WorkflowTemplateItem {
    checklist_key: &'static str,
    item_key: &'static str,
    item_text: &'static str,
    owner_role: &'static str,
    priority: &'static str,
    due_days: i64,
    sort_order: i32,
    phase: Option<&'static str>,
}

const ORDER_WORKFLOW_TEMPLATE: [WorkflowTemplateItem; 10] = [
    WorkflowTemplateItem {
        checklist_key: "order_discovery",
        item_key: "scope_review",
        item_text: "Review order scope and convert needs into service blocks",
        owner_role: "patient_manager",
        priority: "high",
        due_days: 2,
        sort_order: 1,
        phase: Some("discovery"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_discovery",
        item_key: "provider_shortlist",
        item_text: "Prepare provider and doctor shortlist for execution",
        owner_role: "patient_manager",
        priority: "normal",
        due_days: 3,
        sort_order: 2,
        phase: Some("discovery"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_intake",
        item_key: "intake_prerequisites",
        item_text: "Confirm intake prerequisites and appointment dependencies",
        owner_role: "patient_manager",
        priority: "high",
        due_days: 2,
        sort_order: 1,
        phase: Some("intake"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_intake",
        item_key: "supporting_documents",
        item_text: "Check supporting documents for linked clinics or doctors",
        owner_role: "patient_manager",
        priority: "normal",
        due_days: 3,
        sort_order: 2,
        phase: Some("intake"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_execution",
        item_key: "leistungen_tracking",
        item_text: "Track delivered Leistungen and pending approvals",
        owner_role: "patient_manager",
        priority: "high",
        due_days: 5,
        sort_order: 1,
        phase: Some("execution"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_execution",
        item_key: "concierge_handoff",
        item_text: "Coordinate travel, accommodation or external support handoff",
        owner_role: "concierge",
        priority: "normal",
        due_days: 5,
        sort_order: 2,
        phase: Some("execution"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_closure",
        item_key: "closure_readiness",
        item_text: "Validate order closure and billing handoff readiness",
        owner_role: "patient_manager",
        priority: "high",
        due_days: 3,
        sort_order: 1,
        phase: Some("closure"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_closure",
        item_key: "closure_notes",
        item_text: "Capture medical and operational closure notes",
        owner_role: "patient_manager",
        priority: "normal",
        due_days: 4,
        sort_order: 2,
        phase: Some("closure"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_followup",
        item_key: "followup_plan",
        item_text: "Plan follow-up visits and post-treatment outreach",
        owner_role: "patient_manager",
        priority: "high",
        due_days: 7,
        sort_order: 1,
        phase: Some("followup"),
    },
    WorkflowTemplateItem {
        checklist_key: "order_followup",
        item_key: "final_release",
        item_text: "Confirm final document release and patient communication",
        owner_role: "patient_manager",
        priority: "normal",
        due_days: 7,
        sort_order: 2,
        phase: Some("followup"),
    },
];

#[derive(Deserialize)]
struct AddWorkflowChecklistItemRequest {
    item_text: String,
    owner_user_id: Option<Uuid>,
    priority: Option<String>,
    due_date: Option<String>,
}

#[derive(Clone, Copy)]
enum WorkflowScope {
    Patient,
    Order,
}

impl WorkflowScope {
    fn as_str(self) -> &'static str {
        match self {
            WorkflowScope::Patient => "patient",
            WorkflowScope::Order => "order",
        }
    }
}

struct ScopeContext {
    patient_id: Uuid,
    order_id: Option<Uuid>,
    created_by: Uuid,
    phase: Option<String>,
}

struct WorkflowTaskDraft<'a> {
    item_text: &'a str,
    assigned_to: Uuid,
    assigned_by: Uuid,
    priority: &'a str,
    due_date: Option<chrono::DateTime<Utc>>,
}
