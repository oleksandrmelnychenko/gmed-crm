use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

async fn test_context() -> Option<(axum::Router, PgPool, Uuid)> {
    let ctx = support::suite_context(TEST_SECRET).await?;
    Some((ctx.app, ctx.pool, ctx.admin_id))
}

async fn json_request(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(match body {
            Some(v) => Body::from(serde_json::to_vec(&v).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, value)
}

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, $2, $3, $4)
           RETURNING id"#,
    )
    .bind(format!("{tag}-{role}@example.com"))
    .bind("test-password-hash")
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn create_patient(app: &axum::Router, bearer: &str, tag: &str) -> Uuid {
    let (status, body) = json_request(
        app,
        "POST",
        "/api/v1/patients",
        bearer,
        Some(json!({
            "first_name": format!("First {tag}"),
            "last_name": format!("Last {tag}"),
            "birth_date": "1990-01-01",
            "gender": "diverse",
            "phone_primary": "+49 221 123456"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    Uuid::parse_str(body["id"].as_str().unwrap()).unwrap()
}

async fn create_order(app: &axum::Router, bearer: &str, patient_id: Uuid) -> Uuid {
    let (status, body) = json_request(
        app,
        "POST",
        "/api/v1/orders",
        bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Workflow coverage order"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    Uuid::parse_str(body["id"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn patient_workflow_starts_empty_while_order_workflow_uses_phase_templates() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-seed");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let patient_id = create_patient(&app, &pm_bearer, &tag).await;

    let (status, patient_workflow) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/workflow-checklist"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patient_workflow["scope_type"], "patient");
    assert_eq!(patient_workflow["open_count"], 0);
    assert!(patient_workflow["items"].as_array().unwrap().is_empty());

    let (status, patient_tasks) = json_request(
        &app,
        "GET",
        &format!("/api/v1/tasks?patient_id={patient_id}&mine_only=true"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!patient_tasks.as_array().unwrap().iter().any(|item| {
        item["title"]
            .as_str()
            .unwrap_or_default()
            .contains("Patient checklist")
    }));

    let order_id = create_order(&app, &pm_bearer, patient_id).await;
    let (status, order_workflow) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/workflow-checklist"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(order_workflow["scope_type"], "order");
    let order_items = order_workflow["items"].as_array().unwrap();
    assert!(
        order_items
            .iter()
            .any(|item| item["checklist_key"] == "order_discovery")
    );

    let (status, order_tasks) = json_request(
        &app,
        "GET",
        &format!("/api/v1/tasks?order_id={order_id}&mine_only=true"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(order_tasks.as_array().unwrap().iter().any(|item| {
        item["title"]
            .as_str()
            .unwrap_or_default()
            .contains("Order checklist")
    }));
}

/// The order checklist is the order pipeline: the concierge and the
/// interpreter team lead read only their projection of an order and the
/// interpreter reads no order, so every order checklist read and write answers
/// 403 for them even when they are assigned to the patient (RBAC matrix,
/// `/orders`); the patient manager and the CEO keep it.
#[tokio::test]
async fn order_checklist_is_closed_to_order_projection_readers() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-projection");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;
    let checklist_path = format!("/api/v1/orders/{order_id}/workflow-checklist");

    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    let item_id = checklist["items"][0]["id"]
        .as_str()
        .expect("order checklist item")
        .to_string();
    let ceo_bearer = auth_header_for(admin_id, "ceo");
    let (status, ceo_checklist) =
        json_request(&app, "GET", &checklist_path, &ceo_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{ceo_checklist}");

    for role in ["concierge", "teamlead_interpreter", "interpreter"] {
        let user_id = seed_user(&pool, &format!("{tag}-{role}"), role).await;
        sqlx::query(
            r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
               VALUES ($1, $2, $3)"#,
        )
        .bind(patient_id)
        .bind(user_id)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
        let bearer = auth_header_for(user_id, role);

        let (status, body) = json_request(&app, "GET", &checklist_path, &bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}: {body}");
        assert!(body.get("items").is_none(), "{role}: {body}");
        let (status, body) = json_request(
            &app,
            "POST",
            &checklist_path,
            &bearer,
            Some(json!({ "item_text": "Must not reach the pipeline" })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}: {body}");
        for action in ["complete", "not-required", "reopen"] {
            let (status, body) = json_request(
                &app,
                "POST",
                &format!("{checklist_path}/{item_id}/{action}"),
                &bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{role} {action}: {body}");
        }
    }

    let (status, unchanged) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{unchanged}");
    assert_eq!(
        unchanged["items"].as_array().map(Vec::len),
        checklist["items"].as_array().map(Vec::len)
    );
    assert_eq!(checklist_item(&unchanged, &item_id)["is_completed"], false);
}

#[tokio::test]
async fn order_phase_progression_backfills_new_workflow_groups() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-phase");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/phase"),
        &pm_bearer,
        Some(json!({ "phase": "intake" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/process-gates"),
        &pm_bearer,
        Some(json!({
            "package_coverage_status": "covered",
            "package_coverage_note": "Workflow phase coverage test"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/planning-preparation"),
        &pm_bearer,
        Some(json!({
            "treatment_plan_status": "finalized",
            "preparation_documents_status": "sent"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    sqlx::query(
        r#"INSERT INTO appointments (
                patient_id, order_id, appointment_type, title, date,
                status, checklist_phase, created_by
           ) VALUES (
                $1, $2, 'medical', $3, CURRENT_DATE + 5,
                'confirmed', 'preparation', $4
           )"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(format!("Workflow prep {tag}"))
    .bind(pm_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/phase"),
        &pm_bearer,
        Some(json!({ "phase": "execution" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/workflow-checklist"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let keys = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["checklist_key"].as_str())
        .collect::<Vec<_>>();
    assert!(keys.contains(&"order_discovery"));
    assert!(keys.contains(&"order_intake"));
    assert!(keys.contains(&"order_execution"));
}

#[tokio::test]
async fn completing_workflow_item_closes_task_and_writes_patient_timeline_event() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-complete");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;

    let (status, created_item) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/workflow-checklist"),
        &pm_bearer,
        Some(json!({
            "item_text": "Call patient after consultation",
            "priority": "normal"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let item_id = created_item["id"].as_str().unwrap();
    let task_id = created_item["task_id"].as_str().unwrap();

    let (status, checklist_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/workflow-checklist"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(checklist_body["items"].as_array().unwrap().len(), 1);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/workflow-checklist/{item_id}/complete"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, task_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/tasks/{task_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(task_body["status"], "completed");
    // The task history records the completion with its cause.
    let history: Vec<Value> = sqlx::query_scalar(
        r#"SELECT payload FROM concierge_operational_task_events
           WHERE task_id = $1::uuid AND event_type = 'status_changed'"#,
    )
    .bind(task_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(history.len(), 1, "{history:?}");
    assert_eq!(history[0]["status"], "completed");
    assert_eq!(history[0]["reason"], "checklist_item_completed");

    let (status, timeline_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        timeline_body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["category"] == "workflow"
                && item["title"] == "Workflow checklist item completed")
    );
}

#[tokio::test]
async fn completing_linked_task_updates_workflow_item_state() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-task-sync");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;

    let (status, created_item) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/workflow-checklist"),
        &pm_bearer,
        Some(json!({
            "item_text": "Verify task completion synchronization",
            "priority": "normal"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created_item}");
    let task_id = created_item["task_id"].as_str().unwrap();
    let item_id = created_item["id"].as_str().unwrap().to_string();

    // The legacy status path follows the work-center rules: every change
    // carries the optimistic-lock token and an open task is started before
    // it is completed.
    let mut task = load_work_center_task(&app, &pm_bearer, task_id).await;
    for next_status in ["in_progress", "completed"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/tasks/{task_id}/status"),
            &pm_bearer,
            Some(json!({ "expected_updated_at": task["updated_at"], "status": next_status })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{next_status}: {body}");
        task = body;
    }

    let (status, refreshed_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/workflow-checklist"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let refreshed_item = refreshed_body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_str() == Some(item_id.as_str()))
        .unwrap();
    assert_eq!(refreshed_item["is_completed"], true);
}

async fn load_work_center_task(app: &axum::Router, bearer: &str, task_id: &str) -> Value {
    let (status, detail) = json_request(
        app,
        "GET",
        &format!("/api/v1/concierge-operational-items/{task_id}"),
        bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    detail["item"].clone()
}

async fn set_work_center_task_status(
    app: &axum::Router,
    bearer: &str,
    task: &Value,
    next_status: &str,
) -> Value {
    let task_id = task["id"].as_str().unwrap();
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/concierge-operational-items/{task_id}/status"),
        bearer,
        Some(json!({ "expected_updated_at": task["updated_at"], "status": next_status })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn completing_linked_task_in_work_center_completes_order_checklist_item() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-work-center-sync");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;

    let checklist_path = format!("/api/v1/orders/{order_id}/workflow-checklist");
    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    let initial_open = checklist["open_count"].as_u64().unwrap();
    let linked: Vec<(String, String)> = checklist["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["is_completed"] == false)
        .filter_map(|item| {
            Some((
                item["id"].as_str()?.to_string(),
                item["linked_task_id"].as_str()?.to_string(),
            ))
        })
        .take(2)
        .collect();
    assert_eq!(linked.len(), 2, "{checklist}");

    // Status endpoint: the work-center board and the patient-card task dialog.
    let (first_item_id, first_task_id) = &linked[0];
    let task = load_work_center_task(&app, &pm_bearer, first_task_id).await;
    let task = set_work_center_task_status(&app, &pm_bearer, &task, "in_progress").await;
    let task = set_work_center_task_status(&app, &pm_bearer, &task, "completed").await;
    assert_eq!(task["status"], "completed");

    // Edit endpoint: the task edit dialog with a changed status.
    let (second_item_id, second_task_id) = &linked[1];
    let task = load_work_center_task(&app, &pm_bearer, second_task_id).await;
    let task = set_work_center_task_status(&app, &pm_bearer, &task, "in_progress").await;
    let (status, edited) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-operational-items/{second_task_id}/update"),
        &pm_bearer,
        Some(json!({
            "expected_updated_at": task["updated_at"],
            "kind": task["kind"],
            "title": task["title"],
            "note": task["note"],
            "due_at": task["due_at"],
            "priority": task["priority"],
            "status": "completed",
            "patient_id": task["patient_id"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["status"], "completed");

    let (status, refreshed) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    for item_id in [first_item_id, second_item_id] {
        let item = refreshed["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"].as_str() == Some(item_id.as_str()))
            .unwrap();
        assert_eq!(item["is_completed"], true, "{item}");
        assert_eq!(item["linked_task_status"], "completed", "{item}");
        assert!(item["completed_at"].is_string(), "{item}");
    }
    assert_eq!(
        refreshed["open_count"].as_u64().unwrap(),
        initial_open - 2,
        "{refreshed}"
    );
}

fn checklist_item<'a>(checklist: &'a Value, item_id: &str) -> &'a Value {
    checklist["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_str() == Some(item_id))
        .unwrap_or_else(|| panic!("checklist item {item_id} missing: {checklist}"))
}

fn first_open_linked_item(checklist: &Value, checklist_key: &str) -> (String, String) {
    checklist["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["checklist_key"] == checklist_key && item["is_completed"] == false)
        .find_map(|item| {
            Some((
                item["id"].as_str()?.to_string(),
                item["linked_task_id"].as_str()?.to_string(),
            ))
        })
        .unwrap_or_else(|| panic!("no open {checklist_key} item: {checklist}"))
}

#[tokio::test]
async fn checklist_task_cannot_be_deleted_and_not_required_closes_item_until_reopened() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-not-required");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;

    let checklist_path = format!("/api/v1/orders/{order_id}/workflow-checklist");
    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    let initial_open = checklist["open_count"].as_u64().unwrap();
    let (item_id, task_id) = first_open_linked_item(&checklist, "order_discovery");

    // The work center knows the task backs a checklist item of this order.
    let task = load_work_center_task(&app, &pm_bearer, &task_id).await;
    assert_eq!(task["order_id"], json!(order_id), "{task}");
    assert_eq!(task["workflow_checklist_item_id"], json!(item_id), "{task}");
    assert_eq!(task["workflow_checklist_scope_type"], "order", "{task}");

    let (status, refused) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/concierge-operational-items/{task_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "workflow_checklist_task_delete");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{checklist_path}/{item_id}/not-required"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    let item = checklist_item(&checklist, &item_id);
    assert_eq!(item["is_completed"], true, "{item}");
    assert_eq!(item["not_required"], true, "{item}");
    assert_eq!(item["not_required_reason"], "manual", "{item}");
    assert_eq!(item["linked_task_status"], "cancelled", "{item}");
    assert_eq!(checklist["open_count"].as_u64().unwrap(), initial_open - 1);
    assert_eq!(checklist["not_required_count"], 1);
    assert_eq!(checklist["completed_count"], 0);

    // A "not required" item is not completed on top: that would complete its
    // cancelled task.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{checklist_path}/{item_id}/complete"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (_, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    let item = checklist_item(&checklist, &item_id);
    assert_eq!(item["not_required"], true, "{item}");
    assert_eq!(item["linked_task_status"], "cancelled", "{item}");

    // Reopening brings the item and its task back.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{checklist_path}/{item_id}/reopen"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    let item = checklist_item(&checklist, &item_id);
    assert_eq!(item["is_completed"], false, "{item}");
    assert_eq!(item["not_required"], false, "{item}");
    assert!(item["not_required_reason"].is_null(), "{item}");
    assert_eq!(item["linked_task_status"], "open", "{item}");
    assert_eq!(checklist["open_count"].as_u64().unwrap(), initial_open);

    // A completed item is neither turned into "not required" nor reopened here.
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("{checklist_path}/{item_id}/complete"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for action in ["not-required", "reopen"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("{checklist_path}/{item_id}/{action}"),
            &pm_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}: {body}");
    }
}

#[tokio::test]
async fn cancelling_or_reopening_a_checklist_task_in_work_center_follows_the_item() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-task-cancel");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;

    let checklist_path = format!("/api/v1/orders/{order_id}/workflow-checklist");
    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    let (item_id, task_id) = first_open_linked_item(&checklist, "order_discovery");

    let task = load_work_center_task(&app, &pm_bearer, &task_id).await;
    let task = set_work_center_task_status(&app, &pm_bearer, &task, "cancelled").await;
    let (_, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    let item = checklist_item(&checklist, &item_id);
    assert_eq!(item["is_completed"], true, "{item}");
    assert_eq!(item["not_required"], true, "{item}");
    assert_eq!(item["not_required_reason"], "task_cancelled", "{item}");

    set_work_center_task_status(&app, &pm_bearer, &task, "open").await;
    let (_, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    let item = checklist_item(&checklist, &item_id);
    assert_eq!(item["is_completed"], false, "{item}");
    assert_eq!(item["not_required"], false, "{item}");
    assert_eq!(item["linked_task_status"], "open", "{item}");
}

#[tokio::test]
async fn passing_a_stage_resolves_its_open_items_as_not_required() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-stage-passed");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;

    let checklist_path = format!("/api/v1/orders/{order_id}/workflow-checklist");
    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    let (done_item_id, done_task_id) = first_open_linked_item(&checklist, "order_discovery");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("{checklist_path}/{done_item_id}/complete"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, custom) = json_request(
        &app,
        "POST",
        &checklist_path,
        &pm_bearer,
        Some(json!({ "item_text": "Custom follow-up call", "priority": "normal" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{custom}");
    let custom_item_id = custom["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/phase"),
        &pm_bearer,
        Some(json!({ "phase": "intake" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    for item in checklist["items"].as_array().unwrap() {
        match item["checklist_key"].as_str().unwrap() {
            "order_discovery" if item["id"].as_str() == Some(done_item_id.as_str()) => {
                assert_eq!(item["not_required"], false, "{item}");
                assert_eq!(item["linked_task_status"], "completed", "{item}");
            }
            "order_discovery" => {
                assert_eq!(item["is_completed"], true, "{item}");
                assert_eq!(item["not_required"], true, "{item}");
                assert_eq!(item["not_required_reason"], "phase_passed", "{item}");
                assert_eq!(item["linked_task_status"], "cancelled", "{item}");
            }
            "order_intake" => {
                assert_eq!(item["is_completed"], false, "{item}");
                assert_eq!(item["linked_task_status"], "open", "{item}");
            }
            "order_custom" => {
                assert_eq!(item["id"], json!(custom_item_id), "{item}");
                assert_eq!(item["is_completed"], false, "{item}");
            }
            other => panic!("unexpected checklist group {other}: {item}"),
        }
    }
    let done_task = load_work_center_task(&app, &pm_bearer, &done_task_id).await;
    assert_eq!(done_task["status"], "completed");

    // Reopening a passed stage's item brings its task back for real work.
    let passed_item_id = checklist["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["not_required_reason"] == "phase_passed")
        .and_then(|item| item["id"].as_str())
        .unwrap()
        .to_string();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{checklist_path}/{passed_item_id}/reopen"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    let item = checklist_item(&checklist, &passed_item_id);
    assert_eq!(item["is_completed"], false, "{item}");
    assert_eq!(item["linked_task_status"], "open", "{item}");
}

#[tokio::test]
async fn items_of_passed_stages_created_on_first_view_are_not_required_without_tasks() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-lazy-passed");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;

    // An order that reached a later stage before its checklist was seeded.
    sqlx::query("DELETE FROM workflow_checklist_items WHERE order_id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE orders SET phase = 'intake' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();

    let checklist_path = format!("/api/v1/orders/{order_id}/workflow-checklist");
    let (status, checklist) = json_request(&app, "GET", &checklist_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{checklist}");
    let items = checklist["items"].as_array().unwrap();
    let discovery = items
        .iter()
        .filter(|item| item["checklist_key"] == "order_discovery")
        .collect::<Vec<_>>();
    assert_eq!(discovery.len(), 2, "{checklist}");
    for item in discovery {
        assert_eq!(item["is_completed"], true, "{item}");
        assert_eq!(item["not_required"], true, "{item}");
        assert_eq!(item["not_required_reason"], "phase_passed", "{item}");
        assert!(item["linked_task_id"].is_null(), "{item}");
    }
    assert!(
        items
            .iter()
            .filter(|item| item["checklist_key"] == "order_intake")
            .all(|item| item["is_completed"] == false && item["linked_task_id"].is_string()),
        "{checklist}"
    );
    assert_eq!(checklist["not_required_count"], 2);
}

/// QA 2026-11-13, D-09: an order checklist item is internal work. The
/// patient's or a parent's portal account is assigned to the patient but
/// owns no item; billing owns billing items without an assignment.
#[tokio::test]
async fn checklist_items_are_owned_by_staff_and_billing_only() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-owner");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;
    let checklist_path = format!("/api/v1/orders/{order_id}/workflow-checklist");

    let parent_id = seed_user(&pool, &format!("{tag}-parent"), "patient").await;
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)"#,
    )
    .bind(patient_id)
    .bind(parent_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &checklist_path,
        &pm_bearer,
        Some(json!({ "item_text": "Parent must not own this", "owner_user_id": parent_id })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    let (status, body) = json_request(
        &app,
        "POST",
        &checklist_path,
        &pm_bearer,
        Some(json!({ "item_text": "Prepare the final invoice", "owner_user_id": billing_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let owner: (Option<Uuid>, String) = sqlx::query_as(
        "SELECT owner_user_id, owner_role FROM workflow_checklist_items WHERE order_id = $1 AND item_text = 'Prepare the final invoice'",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(owner, (Some(billing_id), "billing".to_string()));
}

// The limit of a checklist item is 255 characters, not bytes: a Cyrillic
// text of 200 characters (400 bytes) is taken, 256 characters are not
// (QA T2-13).
#[tokio::test]
async fn checklist_item_text_is_limited_by_characters_not_bytes() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("workflow-length");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let patient_id = create_patient(&app, &pm_bearer, &tag).await;
    let order_id = create_order(&app, &pm_bearer, patient_id).await;
    let checklist_path = format!("/api/v1/orders/{order_id}/workflow-checklist");

    let (status, body) = json_request(
        &app,
        "POST",
        &checklist_path,
        &pm_bearer,
        Some(json!({ "item_text": "ж".repeat(200) })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let (status, body) = json_request(
        &app,
        "POST",
        &checklist_path,
        &pm_bearer,
        Some(json!({ "item_text": "ж".repeat(256) })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}
