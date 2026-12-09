use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::Duration;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

fn auth_header(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn json_request(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(body.map_or_else(Body::empty, |value| {
            Body::from(serde_json::to_vec(&value).unwrap())
        }))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn multipart_request(
    app: &axum::Router,
    path: &str,
    bearer: &str,
    fields: &[(String, String)],
    filename: &str,
    mime_type: &str,
    file: &[u8],
) -> (StatusCode, Value) {
    let boundary = format!("----gmed-expense-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {mime_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("Authorization", bearer)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn multipart_fields_request(
    app: &axum::Router,
    path: &str,
    bearer: &str,
    fields: &[(String, String)],
) -> (StatusCode, Value) {
    let boundary = format!("----gmed-expense-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("Authorization", bearer)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn seed_user(pool: &PgPool, role: &str, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-hash', $2, $3) RETURNING id"#,
    )
    .bind(format!("expense-{tag}-{role}@example.test"))
    .bind(format!("Expense {role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_financial_fixture(
    pool: &PgPool,
    admin_id: Uuid,
    concierge_id: Uuid,
    tag: &str,
) -> (Uuid, Uuid, Uuid, Uuid, Uuid) {
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (
               patient_id, first_name, last_name, birth_date, gender, created_by
           ) VALUES ($1, 'Concierge', 'Receipt', '1990-01-01', 'diverse', $2)
           RETURNING id"#,
    )
    .bind(format!("CRE-{tag}"))
    .bind(admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let provider_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO providers (
               name, provider_type, address_city, address_country, is_active
           ) VALUES ($1, 'non_medical', 'Berlin', 'Germany', true)
           RETURNING id"#,
    )
    // The partner is the vendor the fixture receipts name (`submission_fields`).
    .bind("Berlin Driver GmbH")
    .fetch_one(pool)
    .await
    .unwrap();
    let service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, provider_id, assigned_concierge_id, service_kind,
               title, currency, created_by
           ) VALUES ($1, $2, $3, 'transfer', 'Airport transfer', 'EUR', $4)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(concierge_id)
    .bind(admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO tasks (
               title, assigned_to, assigned_by, patient_id, provider_id,
               concierge_service_id, currency
           ) VALUES ('Airport transfer', $1, $2, $3, $4, $5, 'EUR')"#,
    )
    .bind(concierge_id)
    .bind(admin_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(service_id)
    .execute(pool)
    .await
    .unwrap();
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (
               order_number, patient_id, phase, status, currency, created_by
           ) VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("CRE-ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let order_leistung_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price,
               currency, vat_rate, provider_id, status,
               agency_service_name_snapshot, agency_service_description_snapshot
           ) VALUES (
               $1, $2, 'Airport transfer snapshot', 1, 100,
               'EUR', 19, $3, 'approved',
               'Airport transfer', 'Private driver and pickup'
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (
        patient_id,
        provider_id,
        service_id,
        order_id,
        order_leistung_id,
    )
}

fn submission_fields(
    request_id: Uuid,
    paid_by: &str,
    service_delivered: bool,
    expense_date: chrono::NaiveDate,
) -> Vec<(String, String)> {
    vec![
        ("request_id".to_string(), request_id.to_string()),
        ("vendor".to_string(), "Berlin Driver GmbH".to_string()),
        ("expense_date".to_string(), expense_date.to_string()),
        ("amount_net".to_string(), "100.00".to_string()),
        ("amount_vat".to_string(), "19.00".to_string()),
        ("amount_gross".to_string(), "119.00".to_string()),
        ("currency".to_string(), "EUR".to_string()),
        ("paid_by".to_string(), paid_by.to_string()),
        (
            "service_delivered".to_string(),
            service_delivered.to_string(),
        ),
        ("note".to_string(), "Airport receipt".to_string()),
    ]
}

fn pdf_receipt(tag: &str) -> Vec<u8> {
    format!("%PDF-1.4\n% GMED receipt {tag}\n%%EOF\n").into_bytes()
}

#[allow(clippy::too_many_arguments)]
async fn submit_fixture_expense(
    app: &axum::Router,
    bearer: &str,
    service_id: Uuid,
    request_id: Uuid,
    paid_by: &str,
    delivered: bool,
    expense_date: chrono::NaiveDate,
    receipt_tag: &str,
) -> (StatusCode, Value) {
    multipart_request(
        app,
        &format!("/api/v1/concierge-services/{service_id}/expenses"),
        bearer,
        &submission_fields(request_id, paid_by, delivered, expense_date),
        &format!("receipt-{receipt_tag}.pdf"),
        "application/pdf",
        &pdf_receipt(receipt_tag),
    )
    .await
}

async fn linked_task_id(pool: &PgPool, service_id: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"SELECT id FROM tasks
           WHERE concierge_service_id = $1 AND deleted_at IS NULL
           ORDER BY created_at, id
           LIMIT 1"#,
    )
    .bind(service_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn task_expense_endpoints_use_task_context_and_owner_permissions() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let assignee_id = seed_user(&context.pool, "concierge", &format!("task-owner-{tag}")).await;
    let outsider_id = seed_user(&context.pool, "concierge", &format!("task-other-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("task-billing-{tag}")).await;
    let (patient_id, provider_id, service_id, _order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, assignee_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let assignee = auth_header(assignee_id, "concierge");
    let outsider = auth_header(outsider_id, "concierge");
    let billing = auth_header(billing_id, "billing");

    let (status, expense_context) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/tasks/{task_id}/expense-context"),
        &assignee,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{expense_context}");
    assert_eq!(expense_context["task"]["id"], task_id.to_string());
    assert_eq!(
        expense_context["task"]["provider_id"],
        provider_id.to_string()
    );
    assert_eq!(expense_context["task"]["currency"], "EUR");
    assert_eq!(expense_context["patient"]["id"], patient_id.to_string());

    let (status, forbidden) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &outsider,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    let fields = submission_fields(
        Uuid::new_v4(),
        "unpaid",
        false,
        gmed_server::app_time::today() - Duration::days(1),
    );
    let (status, created) = multipart_request(
        &context.app,
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &assignee,
        &fields,
        "task-receipt.pdf",
        "application/pdf",
        &pdf_receipt(&format!("task-{tag}")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["item"]["task_id"], task_id.to_string());
    assert!(created["item"]["concierge_service_id"].is_null());
    let expense_id = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();
    let stored = sqlx::query(
        r#"SELECT task_id, concierge_service_id
           FROM concierge_expense_submissions WHERE id = $1"#,
    )
    .bind(expense_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(stored.try_get::<Uuid, _>("task_id").unwrap(), task_id);
    assert!(
        stored
            .try_get::<Option<Uuid>, _>("concierge_service_id")
            .unwrap()
            .is_none()
    );

    let receipt_request = Request::builder()
        .method("GET")
        .uri(format!(
            "/api/v1/tasks/{task_id}/expenses/{expense_id}/receipt"
        ))
        .header("Authorization", &assignee)
        .body(Body::empty())
        .unwrap();
    let receipt_response = context.app.clone().oneshot(receipt_request).await.unwrap();
    assert_eq!(receipt_response.status(), StatusCode::OK);

    let (status, listed) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["items"].as_array().map(Vec::len), Some(1));
    // The service's own list names the receipt sent from its task as well
    // (release QA 2026-11-13, F-B3: the posted-receipts hint stayed empty).
    let (status, service_listed) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/concierge-services/{service_id}/expenses"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{service_listed}");
    assert_eq!(
        service_listed["items"][0]["id"],
        expense_id.to_string(),
        "{service_listed}"
    );

    let reject_path = format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/reject");
    let rejection = json!({
        "request_id": Uuid::new_v4(),
        "reason": "Task receipt does not match"
    });
    let (status, forbidden) = json_request(
        &context.app,
        "POST",
        &reject_path,
        &assignee,
        Some(rejection.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");
    let (status, rejected) = json_request(
        &context.app,
        "POST",
        &reject_path,
        &billing,
        Some(rejection),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["item"]["status"], "rejected");
}

#[tokio::test]
async fn legacy_service_submission_resolves_and_persists_the_linked_task() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("legacy-task-{tag}")).await;
    let (_patient_id, _provider_id, service_id, _order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let bearer = auth_header(concierge_id, "concierge");
    let mut fields = submission_fields(
        Uuid::new_v4(),
        "unpaid",
        false,
        gmed_server::app_time::today() - Duration::days(1),
    );
    fields.push(("document_missing".to_string(), "true".to_string()));

    let (status, created) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/concierge-services/{service_id}/expenses"),
        &bearer,
        &fields,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(
        created["item"]["concierge_service_id"],
        service_id.to_string()
    );
    assert_eq!(created["item"]["task_id"], task_id.to_string());

    let (status, listed) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/concierge-services/{service_id}/expenses"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["items"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn finance_can_post_and_reverse_a_task_native_expense() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("task-post-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("task-review-{tag}")).await;
    let (_patient_id, _provider_id, service_id, _order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let assignee = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);
    let mut fields = submission_fields(Uuid::new_v4(), "patient", true, expense_date);
    fields.push(("document_missing".to_string(), "true".to_string()));
    let (status, created) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &assignee,
        &fields,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let expense_id = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();

    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/post"),
        &billing,
        Some(json!({ "request_id": Uuid::new_v4() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert_eq!(posted["item"]["status"], "posted");

    let (status, reversed) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/reverse"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "reason": "Task settlement correction",
            "reversed_on": gmed_server::app_time::today(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversed}");
    assert_eq!(reversed["item"]["status"], "reversed");
}

/// QA 2026-12-08 (T7-03): a receipt of another vendor, typed by the concierge
/// on the task of a service that has a partner, was booked as the partner's
/// supplier invoice (hotel owed 473,80 instead of 450,00). The supplier
/// invoice belongs to the vendor the receipt names; only a receipt naming the
/// partner is the partner's, and an unpaid one of an unregistered vendor is
/// refused as on a task without a partner.
#[tokio::test]
async fn a_receipt_of_another_vendor_is_not_booked_on_the_service_partner() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("vendor-own-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("vendor-rev-{tag}")).await;
    let (_patient_id, partner_id, service_id, _order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let assignee = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);

    let mut supplier = Vec::new();
    for (vendor, paid_by, expected) in [
        ("Taxi Mustermann GmbH", "patient", StatusCode::OK),
        ("  berlin driver gmbh ", "patient", StatusCode::OK),
        (
            "Taxi Mustermann GmbH",
            "unpaid",
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let mut fields = submission_fields(Uuid::new_v4(), paid_by, true, expense_date);
        for field in fields.iter_mut().filter(|field| field.0 == "vendor") {
            field.1 = vendor.to_string();
        }
        fields.push(("document_missing".to_string(), "true".to_string()));
        let (status, created) = multipart_fields_request(
            &context.app,
            &format!("/api/v1/tasks/{task_id}/expenses"),
            &assignee,
            &fields,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let expense_id = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();
        let (status, posted) = json_request(
            &context.app,
            "POST",
            &format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/post"),
            &billing,
            Some(json!({ "request_id": Uuid::new_v4() })),
        )
        .await;
        assert_eq!(status, expected, "{vendor} / {paid_by}: {posted}");
        let booked: Option<(Option<Uuid>, Option<String>)> = sqlx::query_as(
            "SELECT provider_id, supplier_name FROM external_invoices
             WHERE source_concierge_expense_id = $1",
        )
        .bind(expense_id)
        .fetch_optional(&context.pool)
        .await
        .unwrap();
        supplier.push(booked);
    }
    assert_eq!(
        supplier[0],
        Some((None, Some("Taxi Mustermann GmbH".to_string()))),
        "another vendor's receipt is that vendor's invoice"
    );
    assert_eq!(
        supplier[1],
        Some((Some(partner_id), None)),
        "a receipt naming the partner is the partner's invoice"
    );
    assert_eq!(supplier[2], None, "nothing is booked on a refusal");
    let partner_invoices: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_invoices WHERE provider_id = $1")
            .bind(partner_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
    assert_eq!(partner_invoices, 1);
}

/// QA 2026-12-08 (T7-04): the concierge changed the actual cost of a service
/// and cancelled it after accounting had approved, paid and re-billed its
/// receipt. An approved receipt locks the costs and the cancellation for the
/// concierge (409 `concierge_service_receipt_posted`, on the service form and
/// through the task); unchanged amounts still save, the CEO keeps the path,
/// and a reversal by accounting opens the service again.
#[tokio::test]
async fn an_approved_receipt_locks_the_costs_and_the_cancellation_for_the_concierge() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("lock-own-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("lock-rev-{tag}")).await;
    let (patient_id, _provider_id, service_id, _order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    // The concierge authored the task: cancelling it is the concierge's step.
    sqlx::query("UPDATE tasks SET assigned_by = $2 WHERE id = $1")
        .bind(task_id)
        .bind(concierge_id)
        .execute(&context.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(concierge_id)
    .bind(context.admin_id)
    .execute(&context.pool)
    .await
    .unwrap();
    let concierge = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let ceo = auth_header(context.admin_id, "ceo");
    let service_path = format!("/api/v1/concierge-services/{service_id}");
    let update_path = format!("/api/v1/concierge-services/{service_id}/update");

    let (status, before) = json_request(&context.app, "GET", &service_path, &concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert_eq!(before["has_posted_receipt"], false, "{before}");
    assert_eq!(before["financial_locked"], false, "{before}");

    let mut fields = submission_fields(
        Uuid::new_v4(),
        "patient",
        true,
        gmed_server::app_time::today() - Duration::days(1),
    );
    fields.push(("document_missing".to_string(), "true".to_string()));
    let (status, created) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &concierge,
        &fields,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let expense_id = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();
    // A pending receipt locks nothing yet.
    let (status, pending) = json_request(
        &context.app,
        "POST",
        &update_path,
        &concierge,
        Some(json!({ "actual_cost": 90 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/post"),
        &billing,
        Some(json!({ "request_id": Uuid::new_v4() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");

    let (status, locked) = json_request(&context.app, "GET", &service_path, &concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    assert_eq!(locked["has_posted_receipt"], true, "{locked}");
    assert_eq!(locked["financial_locked"], true, "{locked}");
    assert!(
        !locked["allowed_statuses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value == "cancelled"),
        "{locked}"
    );
    let (status, ceo_view) = json_request(&context.app, "GET", &service_path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{ceo_view}");
    assert_eq!(ceo_view["financial_locked"], false, "{ceo_view}");

    for body in [
        json!({ "actual_cost": 150 }),
        json!({ "cost_estimate": 200 }),
        json!({ "status": "cancelled" }),
    ] {
        let (status, refused) = json_request(
            &context.app,
            "POST",
            &update_path,
            &concierge,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}: {refused}");
        assert_eq!(refused["code"], "concierge_service_receipt_posted");
        assert_eq!(refused["error"], "concierge_service_receipt_posted");
    }
    let task_updated_at: String = sqlx::query_scalar(
        r#"SELECT to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
           FROM tasks WHERE id = $1"#,
    )
    .bind(task_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let (status, refused) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-operational-items/{task_id}/status"),
        &concierge,
        Some(json!({ "status": "cancelled", "expected_updated_at": task_updated_at })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "concierge_service_receipt_posted");
    let (service_status, actual_cost): (String, Option<Decimal>) =
        sqlx::query_as("SELECT status, actual_cost FROM concierge_services WHERE id = $1")
            .bind(service_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
    assert_eq!(service_status, "planned");
    assert_eq!(actual_cost, Some(Decimal::new(90, 0)));

    // The form resends unchanged amounts with every save.
    let (status, saved) = json_request(
        &context.app,
        "POST",
        &update_path,
        &concierge,
        Some(json!({ "status": "planned", "actual_cost": 90, "booking_reference": "LOCK-1" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    // The CEO is not locked out.
    let (status, ceo_saved) = json_request(
        &context.app,
        "POST",
        &update_path,
        &ceo,
        Some(json!({ "actual_cost": 119 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ceo_saved}");

    // Accounting reverses the receipt: the concierge may change and cancel again.
    let (status, reversed) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/reverse"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "reason": "Receipt booked on the wrong service",
            "reversed_on": gmed_server::app_time::today(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversed}");
    for body in [
        json!({ "actual_cost": 120 }),
        json!({ "status": "cancelled" }),
    ] {
        let (status, saved) = json_request(
            &context.app,
            "POST",
            &update_path,
            &concierge,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}: {saved}");
    }
    let service_status: String =
        sqlx::query_scalar("SELECT status FROM concierge_services WHERE id = $1")
            .bind(service_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
    assert_eq!(service_status, "cancelled");
}

#[tokio::test]
async fn assigned_concierge_can_submit_expense_without_document_when_declared_missing() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("missing-{tag}")).await;
    let (_patient_id, _provider_id, service_id, _order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let bearer = auth_header(concierge_id, "concierge");
    let mut fields = submission_fields(
        Uuid::new_v4(),
        "unpaid",
        true,
        gmed_server::app_time::today() - Duration::days(1),
    );
    fields.push(("document_missing".to_string(), "true".to_string()));

    let (status, body) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/concierge-services/{service_id}/expenses"),
        &bearer,
        &fields,
    )
    .await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["item"]["document_missing"], json!(true));
    assert!(body["item"]["receipt"].is_null());
    let expense_id = Uuid::parse_str(body["item"]["id"].as_str().unwrap()).unwrap();
    let stored = sqlx::query(
        r#"SELECT receipt_document_id, receipt_sha256
           FROM concierge_expense_submissions WHERE id = $1"#,
    )
    .bind(expense_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert!(
        stored
            .try_get::<Option<Uuid>, _>("receipt_document_id")
            .unwrap()
            .is_none()
    );
    assert!(
        stored
            .try_get::<Option<String>, _>("receipt_sha256")
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn assigned_concierge_submits_private_idempotent_pending_receipt() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("owner-{tag}")).await;
    let other_concierge_id = seed_user(&context.pool, "concierge", &format!("other-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("review-{tag}")).await;
    let (patient_id, provider_id, service_id, order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    sqlx::query("DELETE FROM tasks WHERE concierge_service_id = $1")
        .bind(service_id)
        .execute(&context.pool)
        .await
        .unwrap();
    let owner = auth_header(concierge_id, "concierge");
    let other = auth_header(other_concierge_id, "concierge");
    let request_id = Uuid::new_v4();
    let expense_date = gmed_server::app_time::today() - Duration::days(2);

    let unrelated_external_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, external_invoice_number,
               invoice_date, amount_net, amount_vat, amount_gross, currency,
               status, paid_by, service_delivered, created_by
           ) VALUES ($1, $2, $3, $4, $5, 10, 1.90, 11.90, 'EUR',
                     'received', 'unpaid', false, $6)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(format!("UNRELATED-{tag}"))
    .bind(expense_date)
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let deleted = sqlx::query("DELETE FROM external_invoices WHERE id = $1")
        .bind(unrelated_external_id)
        .execute(&context.pool)
        .await
        .unwrap();
    assert_eq!(
        deleted.rows_affected(),
        1,
        "unlinked invoice delete must not be suppressed"
    );

    let (status, private_context) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/concierge-services/{service_id}/expense-context"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{private_context}");
    assert_eq!(private_context["service"]["id"], service_id.to_string());
    let canonical_task_id = linked_task_id(&context.pool, service_id).await;
    assert!(private_context["mapped_order"].is_null());
    assert_eq!(
        private_context["eligible_orders"].as_array().unwrap().len(),
        0
    );

    let mut oversized_money_fields =
        submission_fields(Uuid::new_v4(), "patient", true, expense_date);
    for (name, value) in &mut oversized_money_fields {
        if name == "amount_net" || name == "amount_gross" {
            *value = "10000000000.00".to_string();
        } else if name == "amount_vat" {
            *value = "0.00".to_string();
        }
    }
    let (status, oversized_money) = multipart_request(
        &context.app,
        &format!("/api/v1/concierge-services/{service_id}/expenses"),
        &owner,
        &oversized_money_fields,
        "oversized.pdf",
        "application/pdf",
        &pdf_receipt(&format!("oversized-{tag}")),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{oversized_money}"
    );

    let (status, created) = submit_fixture_expense(
        &context.app,
        &owner,
        service_id,
        request_id,
        "agency",
        true,
        expense_date,
        &tag,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["item"]["status"], "pending_review");
    assert_eq!(created["item"]["task_id"], canonical_task_id.to_string());
    assert!(created["item"]["order_id"].is_null());
    assert_eq!(
        created["item"]["balance_consequence"]["patient_receivable_gross"],
        "0"
    );
    assert_eq!(
        created["item"]["balance_consequence"]["intended_patient_receivable_gross"],
        "119.00"
    );
    let expense_id = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();
    for user_id in [context.admin_id, billing_id] {
        let notification_count: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM user_notifications
               WHERE user_id = $1
                 AND kind = 'concierge_expense_submitted'
                 AND entity_type = 'concierge_expense'
                 AND entity_id = $2"#,
        )
        .bind(user_id)
        .bind(expense_id)
        .fetch_one(&context.pool)
        .await
        .unwrap();
        assert_eq!(
            notification_count, 1,
            "finance must receive one review notification"
        );
    }
    for user_id in [concierge_id, other_concierge_id] {
        let notification_count: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM user_notifications
               WHERE user_id = $1
                 AND entity_type = 'concierge_expense'
                 AND entity_id = $2"#,
        )
        .bind(user_id)
        .bind(expense_id)
        .fetch_one(&context.pool)
        .await
        .unwrap();
        assert_eq!(
            notification_count, 0,
            "submission notification must stay finance-only"
        );
    }
    let receipt_document_id =
        Uuid::parse_str(created["item"]["receipt"]["document_id"].as_str().unwrap()).unwrap();
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)"#,
    )
    .bind(patient_id)
    .bind(other_concierge_id)
    .bind(context.admin_id)
    .execute(&context.pool)
    .await
    .unwrap();
    let (status, _) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/documents/{receipt_document_id}/download"),
        &other,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "patient assignment must not bypass receipt-specific access"
    );

    let external_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM concierge_expense_review_events
           WHERE expense_id = $1 AND action = 'posted'"#,
    )
    .bind(expense_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(
        external_count, 0,
        "pending review must not create financial state"
    );

    let (status, replay) = submit_fixture_expense(
        &context.app,
        &owner,
        service_id,
        request_id,
        "agency",
        true,
        expense_date,
        &tag,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["idempotent_replay"], true);
    assert_eq!(replay["item"]["id"], expense_id.to_string());
    let replay_notification_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM user_notifications
           WHERE user_id = $1
             AND kind = 'concierge_expense_submitted'
             AND entity_id = $2"#,
    )
    .bind(billing_id)
    .bind(expense_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(
        replay_notification_count, 1,
        "idempotent replay must not notify twice"
    );

    let (status, duplicate_receipt) = submit_fixture_expense(
        &context.app,
        &owner,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        expense_date,
        &tag,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate_receipt}");
    assert_eq!(
        duplicate_receipt["error"], "concierge_expense_duplicate_receipt",
        "{duplicate_receipt}"
    );

    let (status, forbidden) = submit_fixture_expense(
        &context.app,
        &other,
        service_id,
        Uuid::new_v4(),
        "patient",
        true,
        expense_date,
        &format!("forbidden-{tag}"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    let submission_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM concierge_expense_submissions WHERE concierge_service_id = $1",
    )
    .bind(service_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let document_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM documents
           WHERE ursprung = 'concierge_expense_receipt'
             AND id IN (SELECT receipt_document_id FROM concierge_expense_submissions WHERE concierge_service_id = $1)"#,
    )
    .bind(service_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(submission_count, 1);
    assert_eq!(document_count, 1);

    for (index, (submitted_delivered, external_delivered)) in
        [(false, true), (true, false)].into_iter().enumerate()
    {
        let mismatch_tag = format!("delivery-mismatch-{tag}-{index}");
        let (status, mismatch_submission) = submit_fixture_expense(
            &context.app,
            &owner,
            service_id,
            Uuid::new_v4(),
            "patient",
            submitted_delivered,
            expense_date,
            &mismatch_tag,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{mismatch_submission}");
        let mismatch_expense_id =
            Uuid::parse_str(mismatch_submission["item"]["id"].as_str().unwrap()).unwrap();
        let mismatch_external_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO external_invoices (
                   order_id, patient_id, provider_id, external_invoice_number,
                   invoice_date, amount_net, amount_vat, amount_gross, currency,
                   status, paid_by, service_delivered, paid_at, created_by
               ) VALUES ($1, $2, $3, $4, $5, 100, 19, 119, 'EUR',
                         'paid', 'patient', $6, now(), $7)
               RETURNING id"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .bind(provider_id)
        .bind(format!("MISMATCH-{tag}-{index}"))
        .bind(expense_date)
        .bind(external_delivered)
        .bind(context.admin_id)
        .fetch_one(&context.pool)
        .await
        .unwrap();
        let result = sqlx::query(
            r#"INSERT INTO concierge_expense_review_events (
                   expense_id, request_id, action, external_invoice_id,
                   payload_hash, decided_by
               ) VALUES ($1, $2, 'posted', $3, $4, $5)"#,
        )
        .bind(mismatch_expense_id)
        .bind(Uuid::new_v4())
        .bind(mismatch_external_id)
        .bind("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        .bind(context.admin_id)
        .execute(&context.pool)
        .await;
        assert!(
            result.is_err(),
            "review trigger must reject delivery snapshot mismatch in either direction"
        );
    }
}

#[tokio::test]
async fn finance_posting_preserves_all_payer_and_delivery_balance_semantics() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("payer-{tag}")).await;
    let (_patient_id, _provider_id, service_id, order_id, order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let account_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO company_financial_accounts (
               name, account_type, currency, opening_balance, opening_balance_on,
               is_default, is_active, created_by
           ) VALUES ($1, 'bank', 'EUR', 0, '2020-01-01', false, true, $2)
           RETURNING id"#,
    )
    .bind(format!("Concierge receipts {tag}"))
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let concierge = auth_header(concierge_id, "concierge");
    let finance = auth_header(context.admin_id, "ceo");
    let expense_date = gmed_server::app_time::today() - Duration::days(3);
    let paid_on = expense_date + Duration::days(2);

    for (index, (paid_by, delivered, expected_receivable, expected_liability)) in [
        ("patient", false, Decimal::ZERO, Decimal::ZERO),
        ("patient", true, Decimal::ZERO, Decimal::ZERO),
        ("agency", false, Decimal::new(119, 0), Decimal::ZERO),
        ("agency", true, Decimal::new(119, 0), Decimal::ZERO),
        ("unpaid", false, Decimal::ZERO, Decimal::new(119, 0)),
        ("unpaid", true, Decimal::new(119, 0), Decimal::new(119, 0)),
    ]
    .into_iter()
    .enumerate()
    {
        let without_order = paid_by == "agency" && !delivered;
        let mapped_order_id = (!without_order).then_some(order_id);
        let mapped_order_leistung_id = (!without_order).then_some(order_leistung_id);
        let receipt_tag = format!("{tag}-{index}-{paid_by}-{delivered}");
        let (status, created) = submit_fixture_expense(
            &context.app,
            &concierge,
            service_id,
            Uuid::new_v4(),
            paid_by,
            delivered,
            expense_date,
            &receipt_tag,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let expense_id = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();
        let post_request_id = Uuid::new_v4();
        let (status, posted) = json_request(
            &context.app,
            "POST",
            &format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/post"),
            &finance,
            Some(json!({
                "request_id": post_request_id,
                "order_id": mapped_order_id,
                "order_leistung_id": mapped_order_leistung_id,
                "financial_account_id": if paid_by == "agency" { Some(account_id) } else { None },
                "paid_on": if paid_by == "agency" { Some(paid_on) } else { None },
                "payment_method": "bank_transfer",
                "payment_reference": format!("BANK-{index}"),
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(posted["item"]["status"], "posted");
        assert_eq!(posted["item"]["service_delivered"], delivered);
        // A receipt mapped to the order service the patient is billed for is
        // GMED's cost of that service: the payer-based receivable stays on the
        // external invoice, the patient owes nothing on top of the service.
        assert_eq!(
            posted["item"]["balance_consequence"]["order_service_billed"],
            !without_order
        );
        assert_eq!(
            posted["item"]["balance_consequence"]["patient_receivable_gross"],
            if expected_receivable == Decimal::ZERO || !without_order {
                "0"
            } else {
                "119.00"
            }
        );
        assert_eq!(
            posted["item"]["balance_consequence"]["provider_liability_gross"],
            if expected_liability == Decimal::ZERO {
                "0"
            } else {
                "119.00"
            }
        );

        let external_invoice_id =
            Uuid::parse_str(posted["item"]["external_invoice"]["id"].as_str().unwrap()).unwrap();
        let external = sqlx::query(
            r#"SELECT order_id, source_concierge_expense_id,
                      invoice_date, paid_at::date AS paid_on, paid_by,
                      service_delivered, patient_receivable_gross,
                      provider_liability_gross
               FROM external_invoices WHERE id = $1"#,
        )
        .bind(external_invoice_id)
        .fetch_one(&context.pool)
        .await
        .unwrap();
        assert_eq!(
            external.try_get::<Option<Uuid>, _>("order_id").unwrap(),
            mapped_order_id,
        );
        assert_eq!(
            external
                .try_get::<Option<Uuid>, _>("source_concierge_expense_id")
                .unwrap(),
            Some(expense_id),
        );
        assert_eq!(
            external
                .try_get::<chrono::NaiveDate, _>("invoice_date")
                .unwrap(),
            expense_date
        );
        assert_eq!(external.try_get::<String, _>("paid_by").unwrap(), paid_by);
        assert_eq!(
            external.try_get::<bool, _>("service_delivered").unwrap(),
            delivered
        );
        assert_eq!(
            external
                .try_get::<Decimal, _>("patient_receivable_gross")
                .unwrap(),
            expected_receivable
        );
        assert_eq!(
            external
                .try_get::<Decimal, _>("provider_liability_gross")
                .unwrap(),
            expected_liability
        );

        let payment_count: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM external_invoice_provider_payment_transactions
               WHERE external_invoice_id = $1 AND transaction_type = 'payment'"#,
        )
        .bind(external_invoice_id)
        .fetch_one(&context.pool)
        .await
        .unwrap();
        let accounting_gross: Decimal = sqlx::query_scalar(
            r#"SELECT COALESCE(sum(amount_gross), 0)
               FROM accounting_entries
               WHERE source_external_invoice_id = $1
                 AND entry_kind = 'external_invoice_payment'"#,
        )
        .bind(external_invoice_id)
        .fetch_one(&context.pool)
        .await
        .unwrap();
        if paid_by == "agency" {
            assert_eq!(payment_count, 1);
            assert_eq!(accounting_gross, Decimal::new(119, 0));
            let accounting_order_id: Option<Uuid> = sqlx::query_scalar(
                r#"SELECT order_id FROM accounting_entries
                   WHERE source_external_invoice_id = $1
                     AND entry_kind = 'external_invoice_payment'"#,
            )
            .bind(external_invoice_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
            assert_eq!(accounting_order_id, mapped_order_id);
            assert_eq!(
                external
                    .try_get::<Option<chrono::NaiveDate>, _>("paid_on")
                    .unwrap(),
                Some(paid_on)
            );
            let journal_paid_on: chrono::NaiveDate = sqlx::query_scalar(
                r#"SELECT paid_on FROM external_invoice_provider_payment_transactions
                   WHERE external_invoice_id = $1 AND transaction_type = 'payment'"#,
            )
            .bind(external_invoice_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
            let accounting_on: chrono::NaiveDate = sqlx::query_scalar(
                r#"SELECT entry_date FROM accounting_entries
                   WHERE source_external_invoice_id = $1
                     AND entry_kind = 'external_invoice_payment'"#,
            )
            .bind(external_invoice_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
            assert_eq!(journal_paid_on, paid_on);
            assert_eq!(accounting_on, paid_on);
        } else {
            assert_eq!(payment_count, 0);
            assert_eq!(accounting_gross, Decimal::ZERO);
        }

        let (status, replay) = json_request(
            &context.app,
            "POST",
            &format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/post"),
            &finance,
            Some(json!({
                "request_id": post_request_id,
                "order_id": mapped_order_id,
                "order_leistung_id": mapped_order_leistung_id,
                "financial_account_id": if paid_by == "agency" { Some(account_id) } else { None },
                "paid_on": if paid_by == "agency" { Some(paid_on) } else { None },
                "payment_method": "bank_transfer",
                "payment_reference": format!("BANK-{index}"),
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay["idempotent_replay"], true);

        if without_order {
            let (status, reversed) = json_request(
                &context.app,
                "POST",
                &format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/reverse"),
                &finance,
                Some(json!({
                    "request_id": Uuid::new_v4(),
                    "reason": "Orderless expense lifecycle regression",
                    "reversed_on": gmed_server::app_time::today(),
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{reversed}");
            assert_eq!(reversed["item"]["status"], "reversed");

            let order_ids = sqlx::query_scalar::<_, Option<Uuid>>(
                r#"SELECT order_id
                   FROM accounting_entries
                   WHERE source_external_invoice_id = $1
                   ORDER BY created_at"#,
            )
            .bind(external_invoice_id)
            .fetch_all(&context.pool)
            .await
            .unwrap();
            assert_eq!(order_ids, vec![None, None]);
            // The orderless lifecycle is already reversed; do not reverse its payment twice.
            continue;
        }

        if paid_by == "unpaid" && !delivered {
            let (status, delivered_later) = json_request(
                &context.app,
                "POST",
                &format!(
                    "/api/v1/orders/{order_id}/external-invoices/{external_invoice_id}/update"
                ),
                &finance,
                Some(json!({ "service_delivered": true })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{delivered_later}");
            let receivable: Decimal = sqlx::query_scalar(
                "SELECT patient_receivable_gross FROM external_invoices WHERE id = $1",
            )
            .bind(external_invoice_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
            assert_eq!(receivable, Decimal::new(119, 0));
            let (status, refreshed) = json_request(
                &context.app,
                "GET",
                &format!("/api/v1/concierge-services/{service_id}/expenses"),
                &finance,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{refreshed}");
            let updated = refreshed["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"] == expense_id.to_string())
                .unwrap();
            assert_eq!(updated["external_invoice"]["service_delivered"], true);
            // Delivered, but the mapped order service is what the patient pays.
            assert_eq!(
                updated["balance_consequence"]["patient_receivable_gross"],
                "0"
            );
            assert!(
                sqlx::query("UPDATE external_invoices SET service_delivered = false WHERE id = $1")
                    .bind(external_invoice_id)
                    .execute(&context.pool)
                    .await
                    .is_err(),
                "posted delivery state must not move backwards"
            );
        }

        if paid_by == "unpaid" && delivered {
            let provider_payment_request_id = Uuid::new_v4();
            let (status, provider_payment) = json_request(
                &context.app,
                "POST",
                &format!("/api/v1/company-provider-liabilities/{external_invoice_id}/settlements"),
                &finance,
                Some(json!({
                    "request_id": provider_payment_request_id,
                    "financial_account_id": account_id,
                    "amount_gross": "119.00",
                    "paid_on": paid_on,
                    "payment_method": "bank_transfer",
                    "reference": "LATER-SETTLEMENT"
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{provider_payment}");
            let payment_id =
                Uuid::parse_str(provider_payment["transaction"]["id"].as_str().unwrap()).unwrap();

            let (status, blocked_reverse) = json_request(
                &context.app,
                "POST",
                &format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/reverse"),
                &finance,
                Some(json!({
                    "request_id": Uuid::new_v4(),
                    "reason": "Must reverse later provider payment first",
                    "reversed_on": gmed_server::app_time::today()
                })),
            )
            .await;
            assert_eq!(status, StatusCode::CONFLICT, "{blocked_reverse}");

            let (status, provider_reversal) = json_request(
                &context.app,
                "POST",
                &format!(
                    "/api/v1/company-provider-liabilities/{external_invoice_id}/settlements/{payment_id}/reversal"
                ),
                &finance,
                Some(json!({
                    "request_id": Uuid::new_v4(),
                    "paid_on": gmed_server::app_time::today(),
                    "note": "Settlement corrected before expense reversal"
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{provider_reversal}");
            let restored = sqlx::query(
                "SELECT status, paid_by, patient_receivable_gross FROM external_invoices WHERE id = $1",
            )
            .bind(external_invoice_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
            assert_eq!(restored.try_get::<String, _>("status").unwrap(), "approved");
            assert_eq!(restored.try_get::<String, _>("paid_by").unwrap(), "unpaid");
            assert_eq!(
                restored
                    .try_get::<Decimal, _>("patient_receivable_gross")
                    .unwrap(),
                Decimal::new(119, 0)
            );
        }

        if paid_by == "agency" && !delivered {
            let payment_id: Uuid = sqlx::query_scalar(
                r#"SELECT id FROM external_invoice_provider_payment_transactions
                   WHERE external_invoice_id = $1 AND transaction_type = 'payment'"#,
            )
            .bind(external_invoice_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
            let (status, canonical_reversal) = json_request(
                &context.app,
                "POST",
                &format!(
                    "/api/v1/company-provider-liabilities/{external_invoice_id}/settlements/{payment_id}/reversal"
                ),
                &finance,
                Some(json!({
                    "request_id": Uuid::new_v4(),
                    "paid_on": gmed_server::app_time::today(),
                    "note": "Canonical reversal before expense reversal"
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{canonical_reversal}");
            let (status, expense_reversal) = json_request(
                &context.app,
                "POST",
                &format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/reverse"),
                &finance,
                Some(json!({
                    "request_id": Uuid::new_v4(),
                    "reason": "Expense is no longer valid",
                    "reversed_on": gmed_server::app_time::today()
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{expense_reversal}");
            assert_eq!(expense_reversal["item"]["status"], "reversed");
            let status: String =
                sqlx::query_scalar("SELECT status FROM external_invoices WHERE id = $1")
                    .bind(external_invoice_id)
                    .fetch_one(&context.pool)
                    .await
                    .unwrap();
            assert_eq!(status, "cancelled");
        }
    }
}

#[tokio::test]
async fn finance_rejects_or_reverses_without_losing_receipt_or_duplicating_ledgers() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("review-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("review-{tag}")).await;
    let (patient_id, _provider_id, service_id, order_id, order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let account_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO company_financial_accounts (
               name, account_type, currency, opening_balance, opening_balance_on,
               is_default, is_active, created_by
           ) VALUES ($1, 'bank', 'EUR', 0, '2020-01-01', false, true, $2)
           RETURNING id"#,
    )
    .bind(format!("Concierge review {tag}"))
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let concierge = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let expense_date = gmed_server::app_time::today() - Duration::days(2);
    let paid_on = expense_date + Duration::days(1);

    let (status, rejected_submission) = submit_fixture_expense(
        &context.app,
        &concierge,
        service_id,
        Uuid::new_v4(),
        "patient",
        true,
        expense_date,
        &format!("reject-{tag}"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rejected_submission}");
    let rejected_id = Uuid::parse_str(rejected_submission["item"]["id"].as_str().unwrap()).unwrap();
    let reject_request_id = Uuid::new_v4();
    let reject_path =
        format!("/api/v1/concierge-services/{service_id}/expenses/{rejected_id}/reject");
    let (status, rejected) = json_request(
        &context.app,
        "POST",
        &reject_path,
        &billing,
        Some(json!({ "request_id": reject_request_id, "reason": "Duplicate vendor receipt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["item"]["status"], "rejected");
    let (status, reject_replay) = json_request(
        &context.app,
        "POST",
        &reject_path,
        &billing,
        Some(json!({ "request_id": reject_request_id, "reason": "Duplicate vendor receipt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reject_replay}");
    assert_eq!(reject_replay["idempotent_replay"], true);
    let rejection_notification_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM user_notifications
           WHERE user_id = $1
             AND kind = 'concierge_expense_rejected'
             AND entity_type = 'concierge_expense'
             AND entity_id = $2"#,
    )
    .bind(concierge_id)
    .bind(rejected_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(
        rejection_notification_count, 1,
        "Concierge must receive one durable decision notification",
    );
    let (status, cannot_post_rejected) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/expenses/{rejected_id}/post"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "order_leistung_id": order_leistung_id,
            "payment_method": "other"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{cannot_post_rejected}");

    let (status, agency_submission) = submit_fixture_expense(
        &context.app,
        &concierge,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        expense_date,
        &format!("reverse-{tag}"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{agency_submission}");
    let agency_id = Uuid::parse_str(agency_submission["item"]["id"].as_str().unwrap()).unwrap();
    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/expenses/{agency_id}/post"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "order_leistung_id": order_leistung_id,
            "financial_account_id": account_id,
            "paid_on": paid_on,
            "payment_method": "card",
            "payment_reference": "CARD-REVERSAL"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    let external_id =
        Uuid::parse_str(posted["item"]["external_invoice"]["id"].as_str().unwrap()).unwrap();
    assert!(
        sqlx::query("DELETE FROM external_invoices WHERE id = $1")
            .bind(external_id)
            .execute(&context.pool)
            .await
            .is_err(),
        "active posted expense must protect its canonical external invoice"
    );
    let patient_invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status,
               total_net, total_vat, total_gross, line_items, created_by
           ) SELECT order_id, patient_id, $2, 'final', 'sent',
                    100, 19, 119, '[]'::jsonb, $3
             FROM external_invoices WHERE id = $1
           RETURNING id"#,
    )
    .bind(external_id)
    .bind(format!("CRE-PATIENT-{tag}"))
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let allocation_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO external_invoice_patient_invoice_allocations (
               external_invoice_id, patient_invoice_id, amount_gross, created_by
           ) VALUES ($1, $2, 119, $3) RETURNING id"#,
    )
    .bind(external_id)
    .bind(patient_invoice_id)
    .bind(billing_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let reversal_request_id = Uuid::new_v4();
    let reverse_path =
        format!("/api/v1/concierge-services/{service_id}/expenses/{agency_id}/reverse");
    let (status, allocated_block) = json_request(
        &context.app,
        "POST",
        &reverse_path,
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "reason": "Patient invoice still uses this receipt",
            "reversed_on": gmed_server::app_time::today()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{allocated_block}");
    sqlx::query(
        r#"UPDATE external_invoice_patient_invoice_allocations
           SET reversed_at = now(), reversed_by = $2,
               reversal_note = 'Release before Concierge expense reversal'
           WHERE id = $1"#,
    )
    .bind(allocation_id)
    .bind(billing_id)
    .execute(&context.pool)
    .await
    .unwrap();
    let (status, uncredited_invoice_block) = json_request(
        &context.app,
        "POST",
        &reverse_path,
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "reason": "Allocation was released but patient invoice still charges it",
            "reversed_on": gmed_server::app_time::today()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{uncredited_invoice_block}");
    sqlx::query("UPDATE invoices SET status = 'cancelled' WHERE id = $1")
        .bind(patient_invoice_id)
        .execute(&context.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE company_financial_accounts SET is_active = false WHERE id = $1")
        .bind(account_id)
        .execute(&context.pool)
        .await
        .unwrap();
    let (status, reversed) = json_request(
        &context.app,
        "POST",
        &reverse_path,
        &billing,
        Some(json!({
            "request_id": reversal_request_id,
            "reason": "Card payment was voided",
            "reversed_on": gmed_server::app_time::today()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversed}");
    assert_eq!(reversed["item"]["status"], "reversed");
    assert_eq!(
        reversed["item"]["balance_consequence"]["patient_receivable_gross"],
        "0"
    );
    let external_status: String =
        sqlx::query_scalar("SELECT status FROM external_invoices WHERE id = $1")
            .bind(external_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
    let net_accounting: Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(sum(amount_gross), 0) FROM accounting_entries
           WHERE source_external_invoice_id = $1"#,
    )
    .bind(external_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let provider_journal_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_invoice_provider_payment_transactions WHERE external_invoice_id = $1",
    )
    .bind(external_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(external_status, "cancelled");
    assert_eq!(net_accounting, Decimal::ZERO);
    assert_eq!(provider_journal_count, 2);
    let (status, statement) = json_request(
        &context.app,
        "GET",
        &format!(
            "/api/v1/patients/{patient_id}/account-statement?currency=EUR&order_id={order_id}"
        ),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{statement}");
    assert_eq!(statement["summary"]["closing_balance"], "0");

    let (status, reversal_replay) = json_request(
        &context.app,
        "POST",
        &reverse_path,
        &billing,
        Some(json!({
            "request_id": reversal_request_id,
            "reason": "Card payment was voided",
            "reversed_on": gmed_server::app_time::today()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversal_replay}");
    assert_eq!(reversal_replay["idempotent_replay"], true);

    let receipt_document_id = Uuid::parse_str(
        agency_submission["item"]["receipt"]["document_id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert!(
        sqlx::query("UPDATE documents SET notes = 'tampered' WHERE id = $1")
            .bind(receipt_document_id)
            .execute(&context.pool)
            .await
            .is_err(),
        "receipt provenance must be immutable"
    );
    let (status, receipt_bytes) = {
        let request = Request::builder()
            .method("GET")
            .uri(format!(
                "/api/v1/concierge-services/{service_id}/expenses/{agency_id}/receipt"
            ))
            .header("Authorization", &billing)
            .body(Body::empty())
            .unwrap();
        let response = context.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        (status, bytes)
    };
    assert_eq!(status, StatusCode::OK);
    assert!(receipt_bytes.starts_with(b"%PDF-"));
}

#[tokio::test]
async fn receipt_upload_limit_accepts_camera_size_and_rejects_above_twenty_five_megabytes() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("upload-{tag}")).await;
    let (_patient_id, _provider_id, service_id, _order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let bearer = auth_header(concierge_id, "concierge");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);
    let fields = submission_fields(Uuid::new_v4(), "patient", true, expense_date);
    let mut camera_jpeg = vec![0_u8; 3 * 1024 * 1024];
    camera_jpeg[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
    let (status, created) = multipart_request(
        &context.app,
        &format!("/api/v1/concierge-services/{service_id}/expenses"),
        &bearer,
        &fields,
        "camera.jpg",
        "image/jpeg",
        &camera_jpeg,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");

    let too_large_fields = submission_fields(Uuid::new_v4(), "patient", true, expense_date);
    let mut too_large = vec![0_u8; 26 * 1024 * 1024];
    too_large[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
    let (status, _) = multipart_request(
        &context.app,
        &format!("/api/v1/concierge-services/{service_id}/expenses"),
        &bearer,
        &too_large_fields,
        "too-large.jpg",
        "image/jpeg",
        &too_large,
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn finance_review_queue_is_global_paginated_and_finance_only() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("queue-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("queue-{tag}")).await;
    let concierge = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);

    for index in 0..2 {
        let fixture_tag = format!("{tag}-{index}");
        let (_patient_id, _provider_id, service_id, _order_id, _order_leistung_id) =
            seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &fixture_tag)
                .await;
        let (status, submitted) = submit_fixture_expense(
            &context.app,
            &concierge,
            service_id,
            Uuid::new_v4(),
            "unpaid",
            true,
            expense_date,
            &format!("queue-{index}"),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{submitted}");
    }

    let (status, first_page) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses?page=1&page_size=1",
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first_page}");
    assert_eq!(first_page["page"], 1);
    assert_eq!(first_page["page_size"], 1);
    assert_eq!(first_page["total"], 2);
    assert_eq!(first_page["has_more"], true);
    assert_eq!(first_page["items"].as_array().map(Vec::len), Some(1));
    assert!(first_page["items"][0]["service"]["patient_name"].is_string());
    assert!(first_page["items"][0]["service"]["patient_pid"].is_string());
    assert!(first_page["items"][0]["service"]["title"].is_string());

    let (status, second_page) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses?page=2&page_size=1",
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second_page}");
    assert_eq!(second_page["total"], 2);
    assert_eq!(second_page["has_more"], false);
    assert_eq!(second_page["items"].as_array().map(Vec::len), Some(1));
    assert_ne!(first_page["items"][0]["id"], second_page["items"][0]["id"]);

    let (status, forbidden) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses?page=1&page_size=100",
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    let (status, invalid_page) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses?page=0&page_size=101",
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{invalid_page}");
}

#[tokio::test]
async fn receipts_of_an_appointment_task_land_on_its_order_and_gmed_paid_ones_need_no_partner() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("vendor-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("vendor-review-{tag}")).await;
    let (patient_id, _provider_id, service_id, order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    // A restaurant booking of the order's appointment, with a vendor that is
    // no registered partner.
    let appointment_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (
               patient_id, order_id, appointment_type, title, date, status, created_by
           ) VALUES ($1, $2, 'non_medical', 'Dinner', CURRENT_DATE - 1, 'completed', $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE concierge_services SET provider_id = NULL, appointment_id = $2 WHERE id = $1",
    )
    .bind(service_id)
    .bind(appointment_id)
    .execute(&context.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE tasks SET provider_id = NULL, appointment_id = $2 WHERE concierge_service_id = $1",
    )
    .bind(service_id)
    .bind(appointment_id)
    .execute(&context.pool)
    .await
    .unwrap();
    let account_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO company_financial_accounts (
               name, account_type, currency, opening_balance, opening_balance_on,
               is_default, is_active, created_by
           ) VALUES ($1, 'bank', 'EUR', 0, '2020-01-01', false, true, $2)
           RETURNING id"#,
    )
    .bind(format!("Vendor receipts {tag}"))
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let concierge = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);

    // The review dialog proposes the order of the service's appointment
    // (QA 2026-11-12 C-1), for the service and its task alike.
    let (status, service_context) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/concierge-services/{service_id}/expense-context"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{service_context}");
    assert_eq!(
        service_context["mapped_order"]["id"],
        json!(order_id),
        "{service_context}"
    );
    let task_id = linked_task_id(&context.pool, service_id).await;
    let (status, task_context) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/tasks/{task_id}/expense-context"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{task_context}");
    assert_eq!(
        task_context["mapped_order"]["id"],
        json!(order_id),
        "{task_context}"
    );

    // A receipt dated in the future is refused, not booked for today
    // (QA 2026-12-08 T7-02).
    let (status, future) = submit_fixture_expense(
        &context.app,
        &concierge,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        gmed_server::app_time::today() + Duration::days(1),
        &format!("{tag}-future"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{future}");

    let (status, created) = submit_fixture_expense(
        &context.app,
        &concierge,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        expense_date,
        &format!("{tag}-agency"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["item"]["order_id"], json!(order_id), "{created}");
    let expense_id = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();

    // The finance notification carries the receipt facts for the staff UI.
    let body: String = sqlx::query_scalar(
        r#"SELECT body FROM user_notifications
           WHERE user_id = $1 AND kind = 'concierge_expense_submitted' AND entity_id = $2"#,
    )
    .bind(billing_id)
    .bind(expense_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["vendor"], "Berlin Driver GmbH");
    assert_eq!(body["amount_gross"], "119.00");
    assert_eq!(body["currency"], "EUR");

    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/post"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "financial_account_id": account_id,
            "paid_on": expense_date,
            "payment_method": "bank_transfer",
            "payment_reference": "VENDOR-1",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert_eq!(posted["item"]["status"], "posted");
    let external_invoice_id =
        Uuid::parse_str(posted["item"]["external_invoice"]["id"].as_str().unwrap()).unwrap();
    let (provider_id, supplier_name): (Option<Uuid>, Option<String>) =
        sqlx::query_as("SELECT provider_id, supplier_name FROM external_invoices WHERE id = $1")
            .bind(external_invoice_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
    assert!(provider_id.is_none());
    // Without a partner the receipt's vendor is the supplier of the payable.
    assert_eq!(supplier_name.as_deref(), Some("Berlin Driver GmbH"));

    // Re-billed to the patient, the line is named after the Concierge
    // service, not supplier + CON-<id> (QA 2026-11-12 C-4): Billing sees that
    // default text and may write its own (QA 2026-12-08 T7-06).
    let (status, workspace) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/billing-workspace"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{workspace}");
    let expense = workspace["expenses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(external_invoice_id))
        .expect("the posted receipt is billable");
    assert_eq!(expense["line_description"], "Airport transfer", "{expense}");
    let (status, too_long) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/billing-invoices"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "invoice_type": "interim",
            "external_invoice_ids": [external_invoice_id],
            "external_invoice_descriptions": { external_invoice_id.to_string(): "x".repeat(501) },
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{too_long}");
    let (status, rebilled) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/billing-invoices"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "invoice_type": "interim",
            "external_invoice_ids": [external_invoice_id],
            "external_invoice_descriptions": {
                external_invoice_id.to_string(): "  Transfer zum Flughafen  ",
            },
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rebilled}");
    let rebilled_id = Uuid::parse_str(rebilled["id"].as_str().unwrap()).unwrap();
    let description: Option<String> =
        sqlx::query_scalar("SELECT line_items->0->>'description' FROM invoices WHERE id = $1")
            .bind(rebilled_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
    assert_eq!(description.as_deref(), Some("Transfer zum Flughafen"));

    // A receipt nobody has paid yet stays owed to a partner, so it needs one;
    // its patient share is the full amount, booked once delivered.
    let (status, unpaid) = submit_fixture_expense(
        &context.app,
        &concierge,
        service_id,
        Uuid::new_v4(),
        "unpaid",
        false,
        expense_date,
        &format!("{tag}-unpaid"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{unpaid}");
    assert_eq!(
        unpaid["item"]["balance_consequence"]["intended_patient_receivable_gross"],
        "119.00"
    );
    assert_eq!(
        unpaid["item"]["balance_consequence"]["patient_receivable_after_delivery"],
        true
    );
    let unpaid_id = unpaid["item"]["id"].as_str().unwrap();
    let (status, refused) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/expenses/{unpaid_id}/post"),
        &billing,
        Some(json!({ "request_id": Uuid::new_v4(), "order_id": order_id })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
}

/// An agency-paid expense booked on a cash account (Kasse) never takes it
/// below zero, like transfers and supplier payments.
#[tokio::test]
async fn agency_paid_expense_from_a_cash_account_needs_the_cash() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("cash-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("cash-{tag}")).await;
    let (_patient_id, _provider_id, service_id, order_id, order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let cash_account = |name: String, opening: i64| {
        let pool = context.pool.clone();
        let admin_id = context.admin_id;
        async move {
            sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO company_financial_accounts (
                       name, account_type, currency, opening_balance, opening_balance_on,
                       is_default, is_active, created_by
                   ) VALUES ($1, 'cash', 'EUR', $2, '2020-01-01', false, true, $3)
                   RETURNING id"#,
            )
            .bind(name)
            .bind(Decimal::new(opening, 0))
            .bind(admin_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let small_cash = cash_account(format!("Kasse klein {tag}"), 100).await;
    let large_cash = cash_account(format!("Kasse groß {tag}"), 200).await;
    let concierge = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);

    let (status, submitted) = submit_fixture_expense(
        &context.app,
        &concierge,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        expense_date,
        &format!("cash-{tag}"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{submitted}");
    let expense_id = submitted["item"]["id"].as_str().unwrap().to_string();
    let post_path = format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/post");
    let post_body = |account_id: Uuid| {
        json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "order_leistung_id": order_leistung_id,
            "financial_account_id": account_id,
            "paid_on": expense_date,
            "payment_method": "cash"
        })
    };

    // 119,00 € from a Kasse holding 100,00 €: refused, nothing posted.
    let (status, refused) = json_request(
        &context.app,
        "POST",
        &post_path,
        &billing,
        Some(post_body(small_cash)),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "cash_account_insufficient_balance");
    assert_eq!(
        refused["available_balance"]
            .as_str()
            .unwrap()
            .parse::<Decimal>()
            .unwrap(),
        Decimal::new(100, 0)
    );
    let posted_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_invoices WHERE source_concierge_expense_id = $1",
    )
    .bind(Uuid::parse_str(&expense_id).unwrap())
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(posted_count, 0);

    let (status, posted) = json_request(
        &context.app,
        "POST",
        &post_path,
        &billing,
        Some(post_body(large_cash)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
}

/// Money QA 2026-11-15 D-02 (owner 2026-11-12, concierge decisions 1 and 7):
/// a concierge service is billed one way only — at its sale price or through
/// its receipt re-billed at cost. Both in one draft, or one while a live
/// invoice bills the other, is refused; cancelling one frees the other; the
/// database refuses a second path written past the API.
#[tokio::test]
async fn a_concierge_service_is_billed_by_its_sale_price_or_its_receipt_never_both() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("once-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("once-review-{tag}")).await;
    let (patient_id, _provider_id, service_id, order_id, _order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    // A released invoice needs the recipient's postal address.
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Teststraße 1', address_zip = '10115',
               address_city = 'Berlin', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&context.pool)
    .await
    .unwrap();
    // The service follows its task: the task is completed first.
    sqlx::query(
        "UPDATE tasks SET provider_id = NULL, status = 'completed' WHERE concierge_service_id = $1",
    )
    .bind(service_id)
    .execute(&context.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE concierge_services
           SET provider_id = NULL, order_id = $2, status = 'completed',
               completed_at = COALESCE(completed_at, now()), billing_status = 'ready',
               quantity = 1, unit_price = 150
           WHERE id = $1"#,
    )
    .bind(service_id)
    .bind(order_id)
    .execute(&context.pool)
    .await
    .unwrap();
    let account_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO company_financial_accounts (
               name, account_type, currency, opening_balance, opening_balance_on,
               is_default, is_active, created_by
           ) VALUES ($1, 'bank', 'EUR', 0, '2020-01-01', false, true, $2)
           RETURNING id"#,
    )
    .bind(format!("Billed once {tag}"))
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let concierge = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);
    let (status, created) = submit_fixture_expense(
        &context.app,
        &concierge,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        expense_date,
        &format!("{tag}-once"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let expense_id = created["item"]["id"].as_str().unwrap().to_string();
    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/post"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "financial_account_id": account_id,
            "paid_on": expense_date,
            "payment_method": "bank_transfer",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    let receipt_id =
        Uuid::parse_str(posted["item"]["external_invoice"]["id"].as_str().unwrap()).unwrap();

    let billing_path = format!("/api/v1/patients/{patient_id}/billing-invoices");
    let workspace_path = format!("/api/v1/patients/{patient_id}/billing-workspace");
    let draft = |receipts: Vec<Uuid>, services: Vec<Uuid>| {
        json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "currency": "EUR",
            "invoice_type": "interim",
            "external_invoice_ids": receipts,
            "concierge_service_ids": services,
        })
    };

    // Both paths in one draft: refused.
    let (status, body) = json_request(
        &context.app,
        "POST",
        &billing_path,
        &billing,
        Some(draft(vec![receipt_id], vec![service_id])),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "concierge_service_with_its_receipt");

    // The sale price on a draft: the receipt is no longer offered.
    let (status, sale_draft) = json_request(
        &context.app,
        "POST",
        &billing_path,
        &billing,
        Some(draft(vec![], vec![service_id])),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sale_draft}");
    let sale_draft_id = sale_draft["id"].as_str().unwrap().to_string();
    let (status, listed) = json_request(&context.app, "GET", &workspace_path, &billing, None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let receipt = listed["expenses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == receipt_id.to_string())
        .expect("the receipt is listed")
        .clone();
    assert_eq!(receipt["concierge_sale_billed"], true, "{receipt}");
    assert_eq!(receipt["concierge_sale_invoice_id"], sale_draft_id);
    assert_eq!(receipt["concierge_service_id"], service_id.to_string());
    assert_eq!(receipt["billable"], false);
    assert_eq!(receipt["remaining_receivable_gross"], "0.00");
    let (status, body) = json_request(
        &context.app,
        "POST",
        &billing_path,
        &billing,
        Some(draft(vec![receipt_id], vec![])),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "concierge_receipt_service_billed");

    // Cancelling the sale-price draft frees the receipt.
    let (status, body) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/invoices/{sale_draft_id}/status"),
        &billing,
        Some(json!({ "status": "cancelled", "reason": "Über den Beleg abrechnen" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, receipt_draft) = json_request(
        &context.app,
        "POST",
        &billing_path,
        &billing,
        Some(draft(vec![receipt_id], vec![])),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{receipt_draft}");
    let receipt_draft_id = Uuid::parse_str(receipt_draft["id"].as_str().unwrap()).unwrap();

    // The receipt re-billed: the sale price is not offered, nor accepted.
    let (status, listed) = json_request(&context.app, "GET", &workspace_path, &billing, None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let service = listed["concierge_services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == service_id.to_string())
        .expect("the ready service is listed")
        .clone();
    assert_eq!(service["receipt_invoice_id"], receipt_draft_id.to_string());
    assert_eq!(service["billable"], false);
    assert_eq!(service["receipt_external_invoice_ids"], json!([receipt_id]));
    let (status, body) = json_request(
        &context.app,
        "POST",
        &billing_path,
        &billing,
        Some(draft(vec![], vec![service_id])),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "concierge_service_billed_by_receipt");

    // Past the API the database refuses the second path as well.
    let error = sqlx::query(
        r#"INSERT INTO invoice_concierge_service_lines (
               invoice_id, concierge_service_id, invoice_line_index, quantity,
               unit_price_net, vat_rate, amount_net, amount_vat, amount_gross, created_by)
           VALUES ($1, $2, 7, 1, 150, 19, 150, 28.50, 178.50, $3)"#,
    )
    .bind(receipt_draft_id)
    .bind(service_id)
    .bind(context.admin_id)
    .execute(&context.pool)
    .await
    .expect_err("a sale-price line beside the re-billed receipt is refused");
    assert_eq!(
        error
            .as_database_error()
            .and_then(|database| database.constraint()),
        Some("concierge_service_billed_once"),
        "{error}"
    );

    // QA T7-11: the order no longer offers the sale price as «готово к
    // выставлению счёта»; the billing list shows «По чеку» while the
    // re-billing invoice is a draft and drops the service once it is issued.
    let (status, economics) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{economics}");
    assert!(
        !economics["concierge_sales"]["services"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == service_id.to_string()),
        "{economics}"
    );
    let queue_path = format!("/api/v1/concierge-billing-queue?patient_id={patient_id}");
    let (status, queue) = json_request(&context.app, "GET", &queue_path, &billing, None).await;
    assert_eq!(status, StatusCode::OK, "{queue}");
    let queued = queue["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == service_id.to_string())
        .expect("the draft re-billing keeps the service listed")
        .clone();
    assert_eq!(queued["receipt_invoice_id"], receipt_draft_id.to_string());
    let (status, body) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/invoices/{receipt_draft_id}/status"),
        &billing,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, queue) = json_request(&context.app, "GET", &queue_path, &billing, None).await;
    assert_eq!(status, StatusCode::OK, "{queue}");
    assert!(
        !queue["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == service_id.to_string()),
        "{queue}"
    );
}

/// Owner 2026-11-30: a Concierge receipt posted onto an order with
/// pass-through lines names the order service it pays, as
/// `POST /orders/{id}/external-invoices` requires (422
/// `external_invoice_service_required`); nothing of the refused posting
/// stays. A cancelled pass-through line or no order needs no service.
#[tokio::test]
async fn posting_onto_an_order_with_pass_through_lines_names_the_order_service() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &context.pool;
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(pool, "concierge", &format!("transit-post-{tag}")).await;
    let billing_id = seed_user(pool, "billing", &format!("transit-review-{tag}")).await;
    let (patient_id, _provider_id, service_id, order_id, order_leistung_id) =
        seed_financial_fixture(pool, context.admin_id, concierge_id, &tag).await;
    let pass_through: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, status
           ) VALUES ($1, $2, 'Hotel (Durchlaufposten)', 1, 321, 'EUR', 0, true, 'approved')
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let task_id = linked_task_id(pool, service_id).await;
    let assignee = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);
    let submit = || async {
        let mut fields = submission_fields(Uuid::new_v4(), "patient", true, expense_date);
        fields.push(("document_missing".to_string(), "true".to_string()));
        let (status, created) = multipart_fields_request(
            &context.app,
            &format!("/api/v1/tasks/{task_id}/expenses"),
            &assignee,
            &fields,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap()
    };
    let post = |expense_id: Uuid, body: Value| {
        let billing = billing.clone();
        let app = context.app.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/post"),
                &billing,
                Some(body),
            )
            .await
        }
    };
    let invoices_of = |expense_id: Uuid| async move {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM external_invoices WHERE source_concierge_expense_id = $1",
        )
        .bind(expense_id)
        .fetch_one(pool)
        .await
        .unwrap()
    };

    // The order has a pass-through line: no service named, nothing posted.
    let expense_id = submit().await;
    let (status, refused) = post(
        expense_id,
        json!({ "request_id": Uuid::new_v4(), "order_id": order_id }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(
        refused["code"], "external_invoice_service_required",
        "{refused}"
    );
    assert_eq!(
        refused["error"], "external_invoice_service_required",
        "{refused}"
    );
    assert_eq!(refused["field"], "order_leistung_id", "{refused}");
    assert_eq!(invoices_of(expense_id).await, 0);
    let reviews: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM concierge_expense_review_events WHERE expense_id = $1",
    )
    .bind(expense_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(reviews, 0, "the refused posting reviews nothing");

    // With the order service named, the same receipt posts.
    let (status, posted) = post(
        expense_id,
        json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "order_leistung_id": order_leistung_id,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert_eq!(posted["item"]["status"], "posted", "{posted}");
    let linked: Option<Uuid> = sqlx::query_scalar(
        "SELECT order_leistung_id FROM external_invoices WHERE source_concierge_expense_id = $1",
    )
    .bind(expense_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(linked, Some(order_leistung_id));

    // Without an order the receipt needs no order service.
    let expense_id = submit().await;
    let (status, posted) = post(expense_id, json!({ "request_id": Uuid::new_v4() })).await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert_eq!(invoices_of(expense_id).await, 1);

    // A cancelled pass-through line no longer asks for one.
    sqlx::query("UPDATE order_leistungen SET status = 'cancelled' WHERE id = $1")
        .bind(pass_through)
        .execute(pool)
        .await
        .unwrap();
    let expense_id = submit().await;
    let (status, posted) = post(
        expense_id,
        json!({ "request_id": Uuid::new_v4(), "order_id": order_id }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert_eq!(invoices_of(expense_id).await, 1);
}

/// QA T7-17: posting a Concierge expense links its receipt onto
/// `external_invoices.source_document_id` (even when submitted without an order
/// and mapped to an order at posting time), exposes the document to authorized
/// supplier-invoice viewers, keeps receipt provenance immutable, and allows
/// paying and reversing a patient invoice that re-bills the receipt without
/// tripping the receipt immutability trigger.
#[tokio::test]
async fn posted_concierge_receipt_links_supplier_document_and_survives_payment_reversal() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &context.pool;
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(pool, "concierge", &format!("t717-concierge-{tag}")).await;
    let other_concierge_id = seed_user(pool, "concierge", &format!("t717-other-{tag}")).await;
    let billing_id = seed_user(pool, "billing", &format!("t717-billing-{tag}")).await;
    let ceo_assistant_id = seed_user(pool, "ceo_assistant", &format!("t717-asst-{tag}")).await;
    let manager_id = seed_user(pool, "patient_manager", &format!("t717-pm-{tag}")).await;
    let unassigned_manager_id =
        seed_user(pool, "patient_manager", &format!("t717-pm-other-{tag}")).await;
    let (patient_id, _provider_id, service_id, order_id, _order_leistung_id) =
        seed_financial_fixture(pool, context.admin_id, concierge_id, &tag).await;
    // A released invoice needs the recipient's postal address.
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Teststraße 1', address_zip = '10115',
               address_city = 'Berlin', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(pool)
    .await
    .unwrap();

    for user_id in [manager_id, other_concierge_id] {
        sqlx::query(
            r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
               VALUES ($1, $2, $3)"#,
        )
        .bind(patient_id)
        .bind(user_id)
        .bind(context.admin_id)
        .execute(pool)
        .await
        .unwrap();
    }

    let account_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO company_financial_accounts (
               name, account_type, currency, opening_balance, opening_balance_on,
               is_default, is_active, created_by
           ) VALUES ($1, 'bank', 'EUR', 1000, '2020-01-01', false, true, $2)
           RETURNING id"#,
    )
    .bind(format!("T7-17 Bank {tag}"))
    .bind(context.admin_id)
    .fetch_one(pool)
    .await
    .unwrap();

    let ceo = auth_header(context.admin_id, "ceo");
    let concierge = auth_header(concierge_id, "concierge");
    let other_concierge = auth_header(other_concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let ceo_assistant = auth_header(ceo_assistant_id, "ceo_assistant");
    let manager = auth_header(manager_id, "patient_manager");
    let unassigned_manager = auth_header(unassigned_manager_id, "patient_manager");
    let today = gmed_server::app_time::today();
    let expense_date = today - Duration::days(1);

    // 1. Submit an agency-paid delivered receipt WITHOUT order_id (documents.order_id IS NULL).
    let (status, created) = submit_fixture_expense(
        &context.app,
        &concierge,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        expense_date,
        &format!("t717-{tag}"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert!(created["item"]["order_id"].is_null(), "{created}");
    let expense_id = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();
    let receipt_document_id =
        Uuid::parse_str(created["item"]["receipt"]["document_id"].as_str().unwrap()).unwrap();

    let download_document = |bearer: &str| {
        let app = context.app.clone();
        let bearer = bearer.to_string();
        async move {
            let request = Request::builder()
                .method("GET")
                .uri(format!("/api/v1/documents/{receipt_document_id}/download"))
                .header("Authorization", &bearer)
                .body(Body::empty())
                .unwrap();
            let response = app.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
                .await
                .unwrap();
            (status, bytes)
        }
    };

    // Before posting, assigned Patient Manager and another Concierge cannot open the receipt.
    assert_eq!(download_document(&manager).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        download_document(&other_concierge).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(download_document(&ceo_assistant).await.0, StatusCode::OK);

    // 2. Post the receipt WITH order_id mapped at review time: succeeds and links source_document_id.
    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/post"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "financial_account_id": account_id,
            "paid_on": expense_date,
            "payment_method": "bank_transfer",
            "payment_reference": "T717-SUPPLIER-1",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert_eq!(
        posted["item"]["external_invoice"]["source_document_id"],
        json!(receipt_document_id),
        "{posted}"
    );
    let external_invoice_id =
        Uuid::parse_str(posted["item"]["external_invoice"]["id"].as_str().unwrap()).unwrap();
    let stored_source_doc: Option<Uuid> =
        sqlx::query_scalar("SELECT source_document_id FROM external_invoices WHERE id = $1")
            .bind(external_invoice_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(stored_source_doc, Some(receipt_document_id));

    // Supplier invoice listings and order details surface source_document_id.
    let (status, incoming_list) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/external-invoices?patient_id={patient_id}"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{incoming_list}");
    let listed_row = incoming_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(external_invoice_id))
        .expect("posted concierge invoice listed for assigned manager");
    assert_eq!(
        listed_row["source_document_id"],
        json!(receipt_document_id),
        "{listed_row}"
    );

    // Authorized supplier-invoice viewers can open the linked receipt; unauthorized roles stay blocked.
    for bearer in [&billing, &ceo_assistant, &manager] {
        let (status, bytes) = download_document(bearer).await;
        assert_eq!(status, StatusCode::OK);
        assert!(bytes.starts_with(b"%PDF-"));
    }
    assert_eq!(
        download_document(&unassigned_manager).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        download_document(&other_concierge).await.0,
        StatusCode::FORBIDDEN
    );

    // 3. Receipt provenance remains immutable against staff edits, raw tampering, and deletion.
    let (status, edit_refused) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/documents/{receipt_document_id}/update"),
        &ceo,
        Some(json!({ "financial_status": "reimbursed" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{edit_refused}");
    assert!(
        sqlx::query("UPDATE documents SET notes = 'tampered' WHERE id = $1")
            .bind(receipt_document_id)
            .execute(pool)
            .await
            .is_err(),
        "metadata tampering on concierge receipt must fail"
    );
    assert!(
        sqlx::query("DELETE FROM documents WHERE id = $1")
            .bind(receipt_document_id)
            .execute(pool)
            .await
            .is_err(),
        "deleting concierge receipt must fail"
    );
    assert!(
        sqlx::query("UPDATE external_invoices SET source_document_id = NULL WHERE id = $1")
            .bind(external_invoice_id)
            .execute(pool)
            .await
            .is_err(),
        "clearing source_document_id on posted concierge external invoice must fail"
    );

    // 4. Re-bill the posted receipt onto a patient invoice, release it, and pay it in full.
    let (status, rebilled) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/billing-invoices"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "invoice_type": "interim",
            "external_invoice_ids": [external_invoice_id],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rebilled}");
    let patient_invoice_id = Uuid::parse_str(rebilled["id"].as_str().unwrap()).unwrap();
    let line_source_doc: Option<String> = sqlx::query_scalar(
        "SELECT line_items->0->>'source_document_id' FROM invoices WHERE id = $1",
    )
    .bind(patient_invoice_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        line_source_doc.as_deref(),
        Some(receipt_document_id.to_string().as_str())
    );

    let (status, released) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/invoices/{patient_invoice_id}/status"),
        &billing,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");

    let (status, paid) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/invoices/{patient_invoice_id}/payments"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "119.00",
            "payment_method": "bank_transfer",
            "payment_reference": "T717-PAT-PAY-1",
            "received_on": today.to_string(),
            "financial_account_id": account_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{paid}");
    assert_eq!(paid["invoice"]["status"], "paid", "{paid}");
    let payment_id = Uuid::parse_str(paid["payment_transaction_id"].as_str().unwrap()).unwrap();

    // Paying the patient invoice cleanly marks the receipt reimbursed (no trigger crash).
    let (receipt_status, receipt_pay_date, receipt_pay_method): (
        Option<String>,
        Option<chrono::NaiveDate>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT financial_status, payment_date, payment_method FROM documents WHERE id = $1",
    )
    .bind(receipt_document_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(receipt_status.as_deref(), Some("reimbursed"));
    assert!(receipt_pay_date.is_some());
    assert_eq!(receipt_pay_method.as_deref(), Some("bank_transfer"));

    // 5. Reversing the patient invoice payment cleanly restores the receipt to open.
    let (status, reversed) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/invoices/{patient_invoice_id}/payments/{payment_id}/reversal"),
        &billing,
        Some(json!({
            "reversed_on": today.to_string(),
            "note": "Patient transfer returned",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversed}");
    let (restored_status, restored_pay_date, restored_pay_method): (
        Option<String>,
        Option<chrono::NaiveDate>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT financial_status, payment_date, payment_method FROM documents WHERE id = $1",
    )
    .bind(receipt_document_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(restored_status.as_deref(), Some("open"));
    assert!(restored_pay_date.is_none());
    assert!(restored_pay_method.is_none());
}
