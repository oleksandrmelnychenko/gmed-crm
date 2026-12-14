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

use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

mod handlers;
mod operations;
mod task_sync;

use handlers::*;
use operations::*;
use task_sync::*;

#[allow(unused_imports)]
pub(crate) use handlers::{
    ORDER_CHECKLIST_CLOSED_CODE, order_checklist_closed, task_reopen_blocked_by_closed_order,
};
#[allow(unused_imports)]
pub(crate) use task_sync::{
    ChecklistItemSync, TaskCompletedChecklistItem, complete_checklist_items_for_task,
    ensure_default_order_workflow, publish_checklist_item_changes,
    resolve_items_of_cancelled_order_in_tx, resolve_passed_phase_items,
    sync_checklist_items_for_task_status,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/patients/{patient_id}/workflow-checklist",
            get(list_patient_workflow_checklist).post(add_patient_workflow_item),
        )
        .route(
            "/patients/{patient_id}/workflow-checklist/{item_id}/complete",
            post(complete_patient_workflow_item),
        )
        .route(
            "/patients/{patient_id}/workflow-checklist/{item_id}/not-required",
            post(mark_patient_workflow_item_not_required),
        )
        .route(
            "/patients/{patient_id}/workflow-checklist/{item_id}/reopen",
            post(reopen_patient_workflow_item),
        )
        .route(
            "/orders/{order_id}/workflow-checklist",
            get(list_order_workflow_checklist).post(add_order_workflow_item),
        )
        .route(
            "/orders/{order_id}/workflow-checklist/{item_id}/complete",
            post(complete_order_workflow_item),
        )
        .route(
            "/orders/{order_id}/workflow-checklist/{item_id}/not-required",
            post(mark_order_workflow_item_not_required),
        )
        .route(
            "/orders/{order_id}/workflow-checklist/{item_id}/reopen",
            post(reopen_order_workflow_item),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotRequiredReason {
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
pub(crate) enum ChecklistItemChange {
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
