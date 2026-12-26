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

/// A receipt of the time before 2026-12-26, when a concierge could pay with his
/// own money or spend more than he held. No request creates one any more.
async fn mark_paid_by_concierge(pool: &PgPool, expense_id: &str, from_advance: bool) {
    let mut transaction = pool.begin().await.unwrap();
    // Receipts are append-only.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *transaction)
        .await
        .unwrap();
    sqlx::query(
        r#"UPDATE concierge_expense_submissions
           SET paid_by_submitter = true, from_advance = $2 WHERE id = $1::uuid"#,
    )
    .bind(expense_id)
    .bind(from_advance)
    .execute(&mut *transaction)
    .await
    .unwrap();
    transaction.commit().await.unwrap();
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
    let mut refused_expense = None;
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
            // Naming the task's own partner does not get around the refusal.
            Some(json!({ "request_id": Uuid::new_v4(), "provider_id": partner_id })),
        )
        .await;
        assert_eq!(status, expected, "{vendor} / {paid_by}: {posted}");
        if expected != StatusCode::OK {
            refused_expense = Some(expense_id);
        }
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

    // The reviewer names the vendor of the foreign unpaid receipt (owner 2026-12-20).
    let taxi: Uuid = sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, address_country, is_active)
           VALUES ($1, 'non_medical', 'Berlin', 'Germany', true) RETURNING id"#,
    )
    .bind(format!("{tag} Taxi"))
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let refused_expense = refused_expense.unwrap();
    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/tasks/{task_id}/expenses/{refused_expense}/post"),
        &billing,
        Some(json!({ "request_id": Uuid::new_v4(), "provider_id": taxi })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    let creditor: Option<Uuid> = sqlx::query_scalar(
        "SELECT provider_id FROM external_invoices WHERE source_concierge_expense_id = $1",
    )
    .bind(refused_expense)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(creditor, Some(taxi));

    // Nobody pays for GMED with his own money.
    let mut fields = submission_fields(Uuid::new_v4(), "submitter", true, expense_date);
    fields.push(("document_missing".to_string(), "true".to_string()));
    let (status, own) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &assignee,
        &fields,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{own}");
    assert_eq!(own["error"], "own_money_not_accepted", "{own}");
}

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

    let (status, saved) = json_request(
        &context.app,
        "POST",
        &update_path,
        &concierge,
        Some(json!({ "status": "planned", "actual_cost": 90, "booking_reference": "LOCK-1" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, ceo_saved) = json_request(
        &context.app,
        "POST",
        &update_path,
        &ceo,
        Some(json!({ "actual_cost": 119 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ceo_saved}");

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
    assert_eq!(supplier_name.as_deref(), Some("Berlin Driver GmbH"));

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
    // Once the concierge writes what was done, Billing is offered that text.
    sqlx::query("UPDATE tasks SET work_summary = 'Drove the patient to the airport' WHERE id = $1")
        .bind(task_id)
        .execute(&context.pool)
        .await
        .unwrap();
    let (status, workspace) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/billing-workspace"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{workspace}");
    let offered = workspace["expenses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(external_invoice_id))
        .expect("the posted receipt is still billable");
    assert_eq!(
        offered["line_description"], "Drove the patient to the airport",
        "{offered}"
    );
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

    // The reviewer names the creditor himself: the dead end is gone.
    let clinic: Uuid = sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, address_country, is_active)
           VALUES ($1, 'medical', 'Berlin', 'Germany', true) RETURNING id"#,
    )
    .bind(format!("{tag} Klinik"))
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let hotel: Uuid = sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, address_country, is_active)
           VALUES ($1, 'non_medical', 'Berlin', 'Germany', true) RETURNING id"#,
    )
    .bind(format!("{tag} Hotel"))
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let post_path = format!("/api/v1/concierge-services/{service_id}/expenses/{unpaid_id}/post");
    let (status, refused) = json_request(
        &context.app,
        "POST",
        &post_path,
        &billing,
        Some(json!({ "request_id": Uuid::new_v4(), "order_id": order_id, "provider_id": clinic })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    let (status, expense_context) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/concierge-services/{service_id}/expense-context"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{expense_context}");
    let partners = expense_context["partners"].as_array().unwrap();
    assert!(partners.iter().any(|partner| partner["id"] == json!(hotel)));
    assert!(
        !partners
            .iter()
            .any(|partner| partner["id"] == json!(clinic))
    );
    let (status, posted) = json_request(
        &context.app,
        "POST",
        &post_path,
        &billing,
        Some(json!({ "request_id": Uuid::new_v4(), "order_id": order_id, "provider_id": hotel })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    let creditor: Option<Uuid> = sqlx::query_scalar(
        "SELECT provider_id FROM external_invoices WHERE source_concierge_expense_id = $1",
    )
    .bind(Uuid::parse_str(unpaid_id).unwrap())
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(creditor, Some(hotel));
}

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

    let expense_id = submit().await;
    let (status, posted) = post(expense_id, json!({ "request_id": Uuid::new_v4() })).await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert_eq!(invoices_of(expense_id).await, 1);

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

    assert_eq!(download_document(&manager).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        download_document(&other_concierge).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(download_document(&ceo_assistant).await.0, StatusCode::OK);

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

    // What the concierge wrote was done names the line on the patient invoice.
    sqlx::query(
        r#"UPDATE tasks SET work_summary = 'Bought the medicine at the pharmacy'
           WHERE id = (SELECT submission.task_id
                       FROM external_invoices external
                       JOIN concierge_expense_submissions submission
                         ON submission.id = external.source_concierge_expense_id
                       WHERE external.id = $1)"#,
    )
    .bind(external_invoice_id)
    .execute(pool)
    .await
    .unwrap();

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
    let line_text: Option<String> =
        sqlx::query_scalar("SELECT line_items->0->>'description' FROM invoices WHERE id = $1")
            .bind(patient_invoice_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(
        line_text.as_deref(),
        Some("Bought the medicine at the pharmacy")
    );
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

    // From now on the task keeps that text; the hours may still be corrected.
    let task_id = linked_task_id(pool, service_id).await;
    let task_path = format!("/api/v1/concierge-operational-items/{task_id}");
    let (_, task) = json_request(&context.app, "GET", &task_path, &concierge, None).await;
    let record = |summary: &str, version: &Value| {
        json!({
            "service_type": "purchase", "work_summary": summary, "spent_minutes": 40,
            "mileage_km": null, "expected_updated_at": version,
        })
    };
    let version = &task["item"]["updated_at"];
    let (status, locked) = json_request(
        &context.app,
        "POST",
        &format!("{task_path}/work-log"),
        &concierge,
        Some(record("Something else", version)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{locked}");
    assert_eq!(locked["code"], "work_summary_billed", "{locked}");
    let (status, corrected) = json_request(
        &context.app,
        "POST",
        &format!("{task_path}/work-log"),
        &concierge,
        Some(record("Bought the medicine at the pharmacy", version)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{corrected}");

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

#[tokio::test]
async fn a_concierge_sees_only_his_own_receipts_and_what_is_still_owed_to_him() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("mine-{tag}")).await;
    let other_concierge_id =
        seed_user(&context.pool, "concierge", &format!("mine-other-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("mine-{tag}")).await;
    let (_patient_id, _provider_id, service_id, order_id, order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let account_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO company_financial_accounts (
               name, account_type, currency, opening_balance, opening_balance_on,
               is_default, is_active, created_by
           ) VALUES ($1, 'bank', 'EUR', 1000, '2020-01-01', false, true, $2)
           RETURNING id"#,
    )
    .bind(format!("Mine Bank {tag}"))
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let concierge = auth_header(concierge_id, "concierge");
    let other_concierge = auth_header(other_concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let ceo = auth_header(context.admin_id, "ceo");
    let expense_date = gmed_server::app_time::today() - Duration::days(1);

    let mut expense_ids = Vec::new();
    for paid_by in ["agency", "patient"] {
        let mut fields = submission_fields(Uuid::new_v4(), paid_by, true, expense_date);
        fields.push(("document_missing".to_string(), "true".to_string()));
        let (status, created) = multipart_fields_request(
            &context.app,
            &format!("/api/v1/tasks/{task_id}/expenses"),
            &concierge,
            &fields,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        expense_ids.push(created["item"]["id"].as_str().unwrap().to_string());
    }
    let own_pocket_id = expense_ids[0].clone();
    mark_paid_by_concierge(&context.pool, &own_pocket_id, false).await;
    let patient_paid_id = expense_ids[1].clone();

    let (status, mine) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses/mine",
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    let items = mine["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{mine}");
    let item = |id: &str| {
        items
            .iter()
            .find(|item| item["id"] == id)
            .unwrap_or_else(|| panic!("expense {id} missing in {mine}"))
    };
    let own_pocket = item(&own_pocket_id);
    assert_eq!(own_pocket["task_id"], task_id.to_string(), "{mine}");
    assert_eq!(own_pocket["task_title"], "Airport transfer", "{mine}");
    assert_eq!(own_pocket["patient_name"], "Concierge Receipt", "{mine}");
    // No order yet: this service is not tied to one, the reviewer picks it.
    assert!(own_pocket["order_id"].is_null(), "{mine}");
    // The patient is named, so his order page can list the receipt meanwhile.
    assert!(own_pocket["patient_id"].is_string(), "{mine}");
    assert_eq!(own_pocket["vendor"], "Berlin Driver GmbH", "{mine}");
    assert_eq!(
        own_pocket["expense_date"],
        expense_date.to_string(),
        "{mine}"
    );
    assert_eq!(own_pocket["amount_gross"], "119.00", "{mine}");
    assert_eq!(own_pocket["currency"], "EUR", "{mine}");
    assert_eq!(own_pocket["paid_by"], "agency", "{mine}");
    assert_eq!(own_pocket["paid_by_submitter"], true, "{mine}");
    assert_eq!(own_pocket["status"], "pending_review", "{mine}");
    assert_eq!(own_pocket["reimbursed"], false, "{mine}");
    assert!(own_pocket["reimbursed_on"].is_null(), "{mine}");
    let patient_paid = item(&patient_paid_id);
    assert_eq!(patient_paid["paid_by"], "patient", "{mine}");
    assert_eq!(patient_paid["paid_by_submitter"], false, "{mine}");
    assert_eq!(patient_paid["reimbursed"], false, "{mine}");
    assert_eq!(
        mine["totals"],
        json!([{
            "currency": "EUR",
            "spent_own": "119.00",
            "reimbursed": "0.00",
            "outstanding": "119.00",
        }]),
        "{mine}"
    );
    let serialized = mine.to_string();
    for forbidden in ["receivable", "liability", "settlement", "company_paid"] {
        assert!(!serialized.contains(forbidden), "{forbidden} in {mine}");
    }

    let (status, foreign) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses/mine",
        &other_concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{foreign}");
    assert_eq!(foreign["items"], json!([]), "{foreign}");
    assert_eq!(foreign["totals"], json!([]), "{foreign}");

    for bearer in [&billing, &ceo] {
        let (status, refused) = json_request(
            &context.app,
            "GET",
            "/api/v1/concierge-expenses/mine",
            bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    }

    // The CEO approves the own-pocket receipt. The approval is not the
    // reimbursement: the money goes back with a payout.
    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/tasks/{task_id}/expenses/{own_pocket_id}/post"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "order_leistung_id": order_leistung_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    let (status, mine) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses/mine",
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(
        mine["totals"],
        json!([{
            "currency": "EUR",
            "spent_own": "119.00",
            "reimbursed": "0.00",
            "outstanding": "119.00",
        }]),
        "{mine}"
    );
    let (status, payout) = json_request(
        &context.app,
        "POST",
        "/api/v1/concierge-expense-payouts",
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "concierge_user_id": concierge_id,
            "expense_ids": [own_pocket_id],
            "source_account_id": account_id,
            "paid_on": expense_date,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payout}");

    let (status, mine) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses/mine",
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    let own_pocket = mine["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == own_pocket_id.as_str())
        .unwrap();
    assert_eq!(own_pocket["status"], "posted", "{mine}");
    assert_eq!(own_pocket["order_id"], order_id.to_string(), "{mine}");
    assert_eq!(own_pocket["reimbursed"], true, "{mine}");
    assert_eq!(
        own_pocket["reimbursed_on"],
        expense_date.to_string(),
        "{mine}"
    );
    assert_eq!(
        mine["totals"],
        json!([{
            "currency": "EUR",
            "spent_own": "119.00",
            "reimbursed": "119.00",
            "outstanding": "0.00",
        }]),
        "{mine}"
    );

    // Only orders he opens himself are offered: none of a patient he is not
    // assigned to, and no draft.
    let context_path = format!("/api/v1/tasks/{task_id}/expense-context");
    let (status, unassigned) =
        json_request(&context.app, "GET", &context_path, &concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{unassigned}");
    assert_eq!(unassigned["eligible_orders"], json!([]), "{unassigned}");
    let mut hidden = submission_fields(Uuid::new_v4(), "patient", true, expense_date);
    hidden.push(("document_missing".to_string(), "true".to_string()));
    hidden.push(("order_id".to_string(), order_id.to_string()));
    let (status, refused) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &concierge,
        &hidden,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           SELECT patient_id, $2, $3 FROM orders WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(concierge_id)
    .bind(context.admin_id)
    .execute(&context.pool)
    .await
    .unwrap();
    let (intake, phase): (String, String) =
        sqlx::query_as("SELECT intake_state, phase FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
    sqlx::query("UPDATE orders SET intake_state = 'draft', phase = 'discovery' WHERE id = $1")
        .bind(order_id)
        .execute(&context.pool)
        .await
        .unwrap();
    let (status, drafted) =
        json_request(&context.app, "GET", &context_path, &concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{drafted}");
    assert_eq!(drafted["eligible_orders"], json!([]), "{drafted}");
    // The work center filters by patients whose order is under way.
    let task_path = format!("/api/v1/concierge-operational-items/{task_id}");
    let (_, task) = json_request(&context.app, "GET", &task_path, &concierge, None).await;
    assert_eq!(task["item"]["patient_has_active_order"], false, "{task}");
    sqlx::query("UPDATE orders SET intake_state = $2, phase = $3 WHERE id = $1")
        .bind(order_id)
        .bind(intake)
        .bind(phase)
        .execute(&context.pool)
        .await
        .unwrap();
    let (_, task) = json_request(&context.app, "GET", &task_path, &concierge, None).await;
    assert_eq!(task["item"]["patient_has_active_order"], true, "{task}");

    // The concierge picks the order of his receipt, but sees no order positions.
    let (status, own_context) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/tasks/{task_id}/expense-context"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own_context}");
    let offered = own_context["eligible_orders"].as_array().unwrap();
    assert!(!offered.is_empty(), "{own_context}");
    assert!(
        offered.iter().all(|order| order["leistungen"] == json!([])),
        "{own_context}"
    );
    let mut picked = submission_fields(Uuid::new_v4(), "patient", true, expense_date);
    picked.push(("document_missing".to_string(), "true".to_string()));
    picked.push((
        "order_id".to_string(),
        offered[0]["id"].as_str().unwrap().to_string(),
    ));
    let (status, with_order) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &concierge,
        &picked,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{with_order}");
    assert_eq!(
        with_order["item"]["order_id"], offered[0]["id"],
        "{with_order}"
    );
    let mut foreign = submission_fields(Uuid::new_v4(), "patient", true, expense_date);
    foreign.push(("document_missing".to_string(), "true".to_string()));
    foreign.push(("order_id".to_string(), Uuid::new_v4().to_string()));
    let (status, refused) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &concierge,
        &foreign,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // The work passes to a colleague: the sums stay, the names do not.
    sqlx::query("UPDATE concierge_services SET assigned_concierge_id = $2 WHERE id = $1")
        .bind(service_id)
        .bind(other_concierge_id)
        .execute(&context.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE tasks SET assigned_to = $2 WHERE id = $1")
        .bind(task_id)
        .bind(other_concierge_id)
        .execute(&context.pool)
        .await
        .unwrap();
    let (status, after) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses/mine",
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after}");
    for item in after["items"].as_array().unwrap() {
        assert!(item["task_id"].is_null(), "{after}");
        assert_eq!(item["task_title"], "", "{after}");
        assert_eq!(item["patient_name"], "", "{after}");
        assert!(item["patient_id"].is_null(), "{after}");
        assert!(item["order_id"].is_null(), "{after}");
    }
    assert_eq!(after["totals"][0]["spent_own"], "119.00", "{after}");
}

#[tokio::test]
async fn own_pocket_receipts_are_reimbursed_by_one_payout_not_by_the_approval() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("payout-{tag}")).await;
    let other_concierge_id =
        seed_user(&context.pool, "concierge", &format!("payout-other-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("payout-{tag}")).await;
    let (_patient_id, _provider_id, service_id, order_id, order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let bank_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO company_financial_accounts (
               name, account_type, currency, opening_balance, opening_balance_on,
               is_default, is_active, created_by
           ) VALUES ($1, 'bank', 'EUR', 1000, '2020-01-01', false, true, $2)
           RETURNING id"#,
    )
    .bind(format!("Payout Bank {tag}"))
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let concierge = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let ceo = auth_header(context.admin_id, "ceo");
    let today = gmed_server::app_time::today();
    let expense_date = today - Duration::days(1);

    // Three older receipts out of his own pocket, approved with no date and no
    // account.
    let mut receipts = Vec::new();
    for _ in 0..3 {
        let mut fields = submission_fields(Uuid::new_v4(), "agency", true, expense_date);
        fields.push(("document_missing".to_string(), "true".to_string()));
        let (status, created) = multipart_fields_request(
            &context.app,
            &format!("/api/v1/tasks/{task_id}/expenses"),
            &concierge,
            &fields,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let expense_id = created["item"]["id"].as_str().unwrap().to_string();
        mark_paid_by_concierge(&context.pool, &expense_id, false).await;
        let (status, posted) = json_request(
            &context.app,
            "POST",
            &format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/post"),
            &billing,
            Some(json!({
                "request_id": Uuid::new_v4(),
                "order_id": order_id,
                "order_leistung_id": order_leistung_id,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        receipts.push(expense_id);
    }

    // The supplier invoice is paid by the agency (so it can be re-billed), but
    // no bank account moved.
    let booked: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT external.status, external.paid_by
           FROM external_invoices external
           WHERE external.source_concierge_expense_id = ANY($1::uuid[])"#,
    )
    .bind(&receipts)
    .fetch_all(&context.pool)
    .await
    .unwrap();
    assert_eq!(booked.len(), 3);
    assert!(
        booked
            .iter()
            .all(|(status, paid_by)| status == "paid" && paid_by == "agency"),
        "{booked:?}"
    );
    let bank_entries: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM accounting_entries WHERE financial_account_id = $1",
    )
    .bind(bank_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(bank_entries, 0);
    let clearing_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM company_financial_accounts WHERE is_concierge_clearing AND currency = 'EUR'",
    )
    .fetch_one(&context.pool)
    .await
    .unwrap();

    let mine = |label: &'static str| {
        let app = context.app.clone();
        let concierge = concierge.clone();
        async move {
            let (status, mine) = json_request(
                &app,
                "GET",
                "/api/v1/concierge-expenses/mine",
                &concierge,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{label}: {mine}");
            mine
        }
    };
    let reimbursed = |mine: &Value, id: &str| {
        mine["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
            .unwrap_or_else(|| panic!("expense {id} missing in {mine}"))["reimbursed"]
            .clone()
    };
    let after_approval = mine("after approval").await;
    for id in &receipts {
        assert_eq!(reimbursed(&after_approval, id), false, "{after_approval}");
    }
    assert_eq!(
        after_approval["totals"],
        json!([{
            "currency": "EUR",
            "spent_own": "357.00",
            "reimbursed": "0.00",
            "outstanding": "357.00",
        }]),
        "{after_approval}"
    );

    // The clearing account is nobody's account to pick.
    let (status, accounts) = json_request(
        &context.app,
        "GET",
        "/api/v1/company-financial-accounts?currency=EUR&include_inactive=true",
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accounts}");
    assert!(
        !accounts.to_string().contains(&clearing_id.to_string()),
        "{accounts}"
    );
    let (status, refused) = json_request(
        &context.app,
        "POST",
        "/api/v1/company-financial-account-transfers",
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "source_account_id": bank_id,
            "target_account_id": clearing_id,
            "amount": "1.00",
            "effective_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // What is owed is listed for finance only.
    let (status, refused) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expense-payouts",
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, listed) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expense-payouts",
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let open_group = |listed: &Value| {
        listed["open"]
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["concierge_user_id"] == concierge_id.to_string())
            .cloned()
    };
    let group = open_group(&listed).expect("open receipts of the concierge");
    assert_eq!(group["total"], "357.00", "{listed}");
    assert_eq!(group["items"].as_array().unwrap().len(), 3, "{listed}");

    let payout_body = |expense_ids: &[&String], concierge_user_id: Uuid| {
        json!({
            "request_id": Uuid::new_v4(),
            "concierge_user_id": concierge_user_id,
            "expense_ids": expense_ids,
            "source_account_id": bank_id,
            "paid_on": today,
            "reference": format!("ERST-{tag}"),
        })
    };
    let (status, refused) = json_request(
        &context.app,
        "POST",
        "/api/v1/concierge-expense-payouts",
        &concierge,
        Some(payout_body(&[&receipts[0]], concierge_id)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = json_request(
        &context.app,
        "POST",
        "/api/v1/concierge-expense-payouts",
        &billing,
        Some(payout_body(&[&receipts[2]], other_concierge_id)),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // One bank line for two receipts, also when the same request arrives twice
    // at once; the same request with other receipts is not taken for a repeat.
    let request = payout_body(&[&receipts[0], &receipts[1]], concierge_id);
    let send = |body: Value| {
        json_request(
            &context.app,
            "POST",
            "/api/v1/concierge-expense-payouts",
            &billing,
            Some(body),
        )
    };
    let ((first, payout), (second, repeated)) =
        tokio::join!(send(request.clone()), send(request.clone()));
    let mut statuses = [first, second];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CREATED],
        "{payout} {repeated}"
    );
    assert_eq!(payout["id"], repeated["id"]);
    let mut other_receipts = request;
    other_receipts["expense_ids"] = json!([receipts[2]]);
    let (status, refused) = send(other_receipts).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    let payout_id = payout["id"].as_str().unwrap().to_string();
    // He is told the money was sent: the sum and how many receipts.
    let notice: String = sqlx::query_scalar(
        r#"SELECT body FROM user_notifications
           WHERE user_id = $1 AND kind = 'concierge_payout_created'
             AND entity_type = 'concierge_expense_payout' AND entity_id = $2"#,
    )
    .bind(concierge_id)
    .bind(Uuid::parse_str(&payout_id).unwrap())
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&notice).unwrap(),
        json!({ "amount_gross": "238.00", "currency": "EUR", "receipts": 2 }),
    );
    let bank_lines: Vec<Decimal> = sqlx::query_scalar(
        "SELECT amount FROM company_financial_account_transfers WHERE source_account_id = $1",
    )
    .bind(bank_id)
    .fetch_all(&context.pool)
    .await
    .unwrap();
    assert_eq!(bank_lines, vec![Decimal::new(238, 0)]);
    let (status, twice) = json_request(
        &context.app,
        "POST",
        "/api/v1/concierge-expense-payouts",
        &billing,
        Some(payout_body(&[&receipts[0]], concierge_id)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{twice}");

    let after_payout = mine("after payout").await;
    assert_eq!(
        reimbursed(&after_payout, &receipts[0]),
        true,
        "{after_payout}"
    );
    assert_eq!(
        reimbursed(&after_payout, &receipts[1]),
        true,
        "{after_payout}"
    );
    assert_eq!(
        reimbursed(&after_payout, &receipts[2]),
        false,
        "{after_payout}"
    );
    let paid_item = after_payout["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == receipts[0].as_str())
        .unwrap();
    assert_eq!(
        paid_item["reimbursed_on"],
        today.to_string(),
        "{after_payout}"
    );
    assert_eq!(
        after_payout["totals"],
        json!([{
            "currency": "EUR",
            "spent_own": "357.00",
            "reimbursed": "238.00",
            "outstanding": "119.00",
        }]),
        "{after_payout}"
    );

    // A receipt he already has the money for is not taken back under the payout.
    let (status, blocked) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/tasks/{task_id}/expenses/{}/reverse", receipts[0]),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "reason": "Wrong receipt",
            "reversed_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "expense_in_concierge_payout", "{blocked}");
    let (paid_external_id, paid_payment_id): (Uuid, Uuid) = sqlx::query_as(
        r#"SELECT external_invoice_id, provider_payment_transaction_id
           FROM concierge_expense_review_events
           WHERE expense_id = $1::uuid AND action = 'posted'"#,
    )
    .bind(&receipts[0])
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let (status, blocked) = json_request(
        &context.app,
        "POST",
        &format!(
            "/api/v1/company-provider-liabilities/{paid_external_id}/settlements/{paid_payment_id}/reversal"
        ),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "paid_on": today,
            "note": "Around the payout",
        })),
    )
    .await;
    assert_ne!(status, StatusCode::OK, "{blocked}");

    // The payout is undone by a mirrored transfer, once.
    let (status, refused) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-expense-payouts/{payout_id}/reversal"),
        &concierge,
        Some(json!({ "request_id": Uuid::new_v4(), "effective_on": today, "reason": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, reversed) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-expense-payouts/{payout_id}/reversal"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "effective_on": today,
            "reason": "Wrong account",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversed}");
    let reversal_notices: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM user_notifications
           WHERE user_id = $1 AND kind = 'concierge_payout_reversed' AND entity_id = $2"#,
    )
    .bind(concierge_id)
    .bind(Uuid::parse_str(&payout_id).unwrap())
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(reversal_notices, 1);
    let (status, twice) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/concierge-expense-payouts/{payout_id}/reversal"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "effective_on": today,
            "reason": "Wrong account",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{twice}");
    let bank_balance: Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(CASE WHEN source_account_id = $1 THEN -amount ELSE amount END), 0)
           FROM company_financial_account_transfers
           WHERE source_account_id = $1 OR target_account_id = $1"#,
    )
    .bind(bank_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(bank_balance, Decimal::ZERO);
    let after_reversal = mine("after payout reversal").await;
    for id in &receipts {
        assert_eq!(reimbursed(&after_reversal, id), false, "{after_reversal}");
    }
    let (status, listed) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expense-payouts",
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(
        open_group(&listed).expect("receipts open again")["total"],
        "357.00",
        "{listed}"
    );
    let stored = listed["payouts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == payout_id.as_str())
        .expect("payout kept in the history");
    assert_eq!(stored["amount"], "238.00", "{listed}");
    assert_eq!(stored["items"].as_array().unwrap().len(), 2, "{listed}");
    assert_eq!(stored["reversal"]["reason"], "Wrong account", "{listed}");

    // A receipt paid straight from a real account (the way receipts were
    // approved before payouts) stays reimbursed by that payment.
    let (legacy_external_id, legacy_payment_id): (Uuid, Uuid) = sqlx::query_as(
        r#"SELECT external_invoice_id, provider_payment_transaction_id
           FROM concierge_expense_review_events
           WHERE expense_id = $1::uuid AND action = 'posted'"#,
    )
    .bind(&receipts[2])
    .fetch_one(&context.pool)
    .await
    .unwrap();
    let (status, unbooked) = json_request(
        &context.app,
        "POST",
        &format!(
            "/api/v1/company-provider-liabilities/{legacy_external_id}/settlements/{legacy_payment_id}/reversal"
        ),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "paid_on": today,
            "note": "Paid directly instead",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unbooked}");
    // Out of the payout list, but not lost: GMED owes the invoice again.
    let (status, owed) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/company-provider-liabilities/{legacy_external_id}/settlements"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{owed}");
    assert_eq!(owed["status"], "approved", "{owed}");
    assert_eq!(owed["remaining_provider_liability_gross"], "119", "{owed}");
    let (status, direct) = json_request(
        &context.app,
        "POST",
        &format!("/api/v1/company-provider-liabilities/{legacy_external_id}/settlements"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "financial_account_id": bank_id,
            "amount_gross": "119.00",
            "paid_on": today,
            "payment_method": "bank_transfer",
            "reference": "DIRECT",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{direct}");
    let after_direct = mine("after direct payment").await;
    assert_eq!(
        reimbursed(&after_direct, &receipts[2]),
        true,
        "{after_direct}"
    );
    assert_eq!(
        reimbursed(&after_direct, &receipts[0]),
        false,
        "{after_direct}"
    );
    let (status, listed) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expense-payouts",
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(
        open_group(&listed).expect("two receipts still open")["total"],
        "238.00",
        "{listed}"
    );
}

#[tokio::test]
async fn an_advance_pays_receipts_and_a_dearer_purchase_is_marked_not_refused() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("advance-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("advance-{tag}")).await;
    let (_patient_id, _provider_id, service_id, order_id, order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let cash_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO company_financial_accounts (
               name, account_type, currency, opening_balance, opening_balance_on,
               is_default, is_active, created_by
           ) VALUES ($1, 'cash', 'EUR', 300, '2020-01-01', false, true, $2)
           RETURNING id"#,
    )
    .bind(format!("Advance Cash {tag}"))
    .bind(context.admin_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE tasks SET purchase_limit = 100 WHERE id = $1")
        .bind(task_id)
        .execute(&context.pool)
        .await
        .unwrap();
    let concierge = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let today = gmed_server::app_time::today();
    let expense_date = today - Duration::days(1);

    let get = |path: String, bearer: String| {
        let app = context.app.clone();
        async move { json_request(&app, "GET", &path, &bearer, None).await }
    };
    let post = |path: String, bearer: String, body: Value| {
        let app = context.app.clone();
        async move { json_request(&app, "POST", &path, &bearer, Some(body)).await }
    };
    let advance = |kind: &str, amount: &str| {
        json!({
            "request_id": Uuid::new_v4(),
            "kind": kind,
            "concierge_user_id": concierge_id,
            "account_id": cash_id,
            "amount": amount,
            "effective_on": today,
        })
    };
    let advances = "/api/v1/concierge-advances".to_string();
    let mine = "/api/v1/concierge-expenses/mine".to_string();

    // He neither lists nor hands out money; the cash box cannot go below zero.
    let (status, body) = get(advances.clone(), concierge.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = post(
        advances.clone(),
        concierge.clone(),
        advance("issue", "10.00"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = post(
        advances.clone(),
        billing.clone(),
        advance("issue", "300.01"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let request = advance("issue", "200.00");
    let (status, issued) = post(advances.clone(), billing.clone(), request.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let (status, again) = post(advances.clone(), billing.clone(), request).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], issued["id"]);
    assert_eq!(again["idempotent_replay"], true);

    let (status, form) = get(
        format!("/api/v1/tasks/{task_id}/expense-context"),
        concierge.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{form}");
    assert_eq!(form["own_advance"]["balance"], "200.00", "{form}");
    assert_eq!(
        form["purchase"],
        json!({ "limit": "100.00", "receipts_total": "0.00" }),
        "{form}"
    );

    // 119 on a limit of 100 is taken; the reviewer sees both sums.
    let submit = |paid_by: &'static str| {
        let app = context.app.clone();
        let concierge = concierge.clone();
        async move {
            let mut fields = submission_fields(Uuid::new_v4(), paid_by, true, expense_date);
            fields.push(("document_missing".to_string(), "true".to_string()));
            let (status, created) = multipart_fields_request(
                &app,
                &format!("/api/v1/tasks/{task_id}/expenses"),
                &concierge,
                &fields,
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{created}");
            created
        }
    };
    let approve = |id: String| {
        post(
            format!("/api/v1/tasks/{task_id}/expenses/{id}/post"),
            billing.clone(),
            json!({
                "request_id": Uuid::new_v4(),
                "order_id": order_id,
                "order_leistung_id": order_leistung_id,
            }),
        )
    };
    let first = submit("advance").await;
    assert_eq!(first["item"]["from_advance"], true, "{first}");
    assert_eq!(first["item"]["purchase_limit"], "100.00", "{first}");
    assert_eq!(first["item"]["task_receipts_total"], "119.00", "{first}");
    let (_, body) = get(mine.clone(), concierge.clone()).await;
    assert_eq!(body["advances"][0]["balance"], "200.00", "{body}");
    assert_eq!(body["advances"][0]["pending"], "119.00", "{body}");
    assert_eq!(body["totals"], json!([]), "{body}");

    let first_id = first["item"]["id"].as_str().unwrap().to_string();
    let (status, body) = approve(first_id.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = get(mine.clone(), concierge.clone()).await;
    assert_eq!(body["advances"][0]["balance"], "81.00", "{body}");
    assert_eq!(body["advances"][0]["pending"], "0.00", "{body}");

    // Nothing of it is reimbursed again, and he returns no more than he holds.
    let (_, payouts) = get(
        "/api/v1/concierge-expense-payouts".to_string(),
        billing.clone(),
    )
    .await;
    assert!(!payouts["open"].to_string().contains(&first_id));
    let (status, body) = post(
        advances.clone(),
        billing.clone(),
        advance("return", "81.01"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "concierge_advance_return_exceeds_balance");
    let (status, returned) = post(
        advances.clone(),
        billing.clone(),
        advance("return", "81.00"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{returned}");
    let account_balance = || async {
        let mut conn = context.pool.acquire().await.unwrap();
        gmed_mod_finance_ops::company_financial_accounts::account_balance(&mut conn, cash_id)
            .await
            .unwrap()
            .to_string()
    };
    assert_eq!(account_balance().await, "181.00");

    // Nothing is left in his hands: such a receipt would be his own money.
    let mut uncovered = submission_fields(Uuid::new_v4(), "advance", true, expense_date);
    uncovered.push(("document_missing".to_string(), "true".to_string()));
    let (status, body) = multipart_fields_request(
        &context.app,
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &concierge,
        &uncovered,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "advance_exceeded", "{body}");

    // An older receipt above the balance still shows what GMED owes him.
    let second = submit("agency").await;
    let second_id = second["item"]["id"].as_str().unwrap().to_string();
    mark_paid_by_concierge(&context.pool, &second_id, true).await;
    let (status, body) = approve(second_id.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, listed) = get(advances.clone(), billing.clone()).await;
    let held = |listed: &Value| {
        listed["balances"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["concierge_user_id"] == concierge_id.to_string())
            .unwrap()["balance"]
            .clone()
    };
    assert_eq!(held(&listed), "-119.00", "{listed}");

    // A reversed receipt gives the money back to his balance.
    let (status, body) = post(
        format!("/api/v1/tasks/{task_id}/expenses/{second_id}/reverse"),
        billing.clone(),
        json!({ "request_id": Uuid::new_v4(), "reason": "Synthetic", "reversed_on": today }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, listed) = get(advances.clone(), billing.clone()).await;
    assert_eq!(held(&listed), "0.00", "{listed}");

    // The money he handed back came out of this issue: the issue stays while
    // the return stands.
    let (status, body) = post(
        format!(
            "/api/v1/concierge-advances/{}/reversal",
            issued["id"].as_str().unwrap()
        ),
        billing.clone(),
        json!({ "request_id": Uuid::new_v4(), "effective_on": today, "reason": "Synthetic" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "concierge_advance_already_returned", "{body}");

    // A wrong entry is undone once, and the cash box has its money again.
    let reversal = format!(
        "/api/v1/concierge-advances/{}/reversal",
        returned["id"].as_str().unwrap()
    );
    let undo =
        json!({ "request_id": Uuid::new_v4(), "effective_on": today, "reason": "Synthetic" });
    let (status, body) = post(reversal.clone(), concierge.clone(), undo.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = post(reversal.clone(), billing.clone(), undo).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = post(
        reversal,
        billing.clone(),
        json!({ "request_id": Uuid::new_v4(), "effective_on": today, "reason": "Twice" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(account_balance().await, "100.00");
    let notices: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_notifications WHERE user_id = $1 AND entity_type = 'concierge_advance'",
    )
    .bind(concierge_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(notices, 3);

    // Without the return the issue is a plain wrong entry, also when a
    // receipt was already paid from it.
    let (status, body) = post(
        format!(
            "/api/v1/concierge-advances/{}/reversal",
            issued["id"].as_str().unwrap()
        ),
        billing.clone(),
        json!({ "request_id": Uuid::new_v4(), "effective_on": today, "reason": "Synthetic" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(account_balance().await, "300.00");

    // An interpreter who takes the task over gets neither the limit nor the
    // sum of the receipts with it.
    let interpreter_id = seed_user(&context.pool, "interpreter", &format!("advance-{tag}")).await;
    let interpreter = auth_header(interpreter_id, "interpreter");
    sqlx::query("UPDATE tasks SET assigned_to = $2 WHERE id = $1")
        .bind(task_id)
        .bind(interpreter_id)
        .execute(&context.pool)
        .await
        .unwrap();
    let (status, form) = get(
        format!("/api/v1/tasks/{task_id}/expense-context"),
        interpreter.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{form}");
    assert!(form["purchase"].is_null(), "{form}");
    let (status, listed) = get(format!("/api/v1/tasks/{task_id}/expenses"), interpreter).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let rows = listed["items"].as_array().unwrap();
    assert!(!rows.is_empty(), "{listed}");
    for row in rows {
        assert!(row["purchase_limit"].is_null(), "{row}");
        assert!(row["task_receipts_total"].is_null(), "{row}");
    }
}

#[tokio::test]
async fn an_author_corrects_a_receipt_only_until_it_is_reviewed() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("correct-{tag}")).await;
    let other_id = seed_user(&context.pool, "concierge", &format!("other-{tag}")).await;
    let (_, _, service_id, _, _) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let own = auth_header(concierge_id, "concierge");
    let ceo = auth_header(context.admin_id, "ceo");
    let day = gmed_server::app_time::today() - Duration::days(5);

    let (status, first) = submit_fixture_expense(
        &context.app,
        &own,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        day,
        &tag,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let first_id = first["item"]["id"].as_str().unwrap().to_string();
    let correct = |id: &str| format!("/api/v1/tasks/{task_id}/expenses/{id}/correct");
    let mut fields = submission_fields(Uuid::new_v4(), "agency", true, day - Duration::days(1));
    for (name, value) in &mut fields {
        match name.as_str() {
            "amount_net" => *value = "10.00".to_string(),
            "amount_vat" => *value = "1.90".to_string(),
            "amount_gross" => *value = "11.90".to_string(),
            _ => {}
        }
    }

    // Nobody but the author, the CEO included.
    for stranger in [&auth_header(other_id, "concierge"), &ceo] {
        let (status, body) =
            multipart_fields_request(&context.app, &correct(&first_id), stranger, &fields).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }

    // Without a new file the receipt keeps its own; a repeat adds nothing.
    let (status, second) =
        multipart_fields_request(&context.app, &correct(&first_id), &own, &fields).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let second_id = second["item"]["id"].as_str().unwrap().to_string();
    assert_ne!(second_id, first_id);
    assert_eq!(second["item"]["amount_gross"], json!("11.90"));
    assert_eq!(second["item"]["paid_by"], json!("agency"));
    assert_eq!(second["item"]["corrected"], json!(true));
    assert_eq!(
        second["item"]["receipt"]["document_id"],
        first["item"]["receipt"]["document_id"]
    );
    let (status, replay) =
        multipart_fields_request(&context.app, &correct(&first_id), &own, &fields).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["item"]["id"], json!(second_id));

    // The kept file still counts: the same photo is no second receipt.
    let (status, body) = submit_fixture_expense(
        &context.app,
        &own,
        service_id,
        Uuid::new_v4(),
        "agency",
        true,
        day,
        &tag,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Only the corrected receipt is listed and counted, for both sides.
    let (_, listed) = json_request(
        &context.app,
        "GET",
        &format!("/api/v1/tasks/{task_id}/expenses"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["items"][0]["id"], json!(second_id));
    let (_, mine) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses/mine",
        &own,
        None,
    )
    .await;
    assert_eq!(mine["items"].as_array().unwrap().len(), 1, "{mine}");
    assert_eq!(mine["totals"], json!([]), "{mine}");
    assert_eq!(mine["items"][0]["billing_outcome"], json!(null));
    let total: rust_decimal::Decimal =
        sqlx::query_scalar("SELECT concierge_task_receipts_total($1)")
            .bind(task_id)
            .fetch_one(&context.pool)
            .await
            .unwrap();
    assert_eq!(total.to_string(), "11.90");

    mark_paid_by_concierge(&context.pool, &first_id, false).await;
    // The replaced receipt is closed: neither booked nor corrected again.
    let post = |id: &str| format!("/api/v1/tasks/{task_id}/expenses/{id}/post");
    let booking = |request_id: Uuid| json!({ "request_id": request_id });
    let (status, body) = json_request(
        &context.app,
        "POST",
        &post(&first_id),
        &ceo,
        Some(booking(Uuid::new_v4())),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    fields[0].1 = Uuid::new_v4().to_string();
    let (status, body) =
        multipart_fields_request(&context.app, &correct(&first_id), &own, &fields).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Once booked, the receipt is final and names who bears the cost.
    mark_paid_by_concierge(&context.pool, &second_id, false).await;
    let (status, body) = json_request(
        &context.app,
        "POST",
        &post(&second_id),
        &ceo,
        Some(booking(Uuid::new_v4())),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    fields[0].1 = Uuid::new_v4().to_string();
    let (status, body) =
        multipart_fields_request(&context.app, &correct(&second_id), &own, &fields).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], json!("concierge_expense_already_reviewed"));
    let (_, mine) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses/mine",
        &own,
        None,
    )
    .await;
    assert_eq!(mine["items"][0]["billing_outcome"], json!("open"), "{mine}");
}

#[tokio::test]
async fn a_mixed_up_photo_is_free_again_once_the_receipt_was_corrected() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("mixed-{tag}")).await;
    let (_, _, service_id, _, _) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let own = auth_header(concierge_id, "concierge");
    let day = gmed_server::app_time::today() - Duration::days(2);
    let send = async |path: String, photo: &str| {
        multipart_request(
            &context.app,
            &path,
            &own,
            &submission_fields(Uuid::new_v4(), "agency", true, day),
            "receipt.pdf",
            "application/pdf",
            &pdf_receipt(&format!("{tag}-{photo}")),
        )
        .await
    };
    let new = format!("/api/v1/tasks/{task_id}/expenses");
    let correct = |body: &Value| {
        format!(
            "/api/v1/tasks/{task_id}/expenses/{}/correct",
            body["item"]["id"].as_str().unwrap()
        )
    };

    let (status, wrong) = send(new.clone(), "x").await;
    assert_eq!(status, StatusCode::CREATED, "{wrong}");
    let (status, right) = send(correct(&wrong), "y").await;
    assert_eq!(status, StatusCode::CREATED, "{right}");
    // Corrected once more with the photo it already has.
    let (status, again) = send(correct(&right), "y").await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    let (status, other) = send(new.clone(), "x").await;
    assert_eq!(status, StatusCode::CREATED, "{other}");
    for photo in ["x", "y"] {
        let (status, body) = send(new.clone(), photo).await;
        assert_eq!(status, StatusCode::CONFLICT, "{photo}: {body}");
    }
}

#[tokio::test]
async fn a_billing_suggestion_reaches_finance_and_decides_nothing() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("suggest-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("suggest-{tag}")).await;
    let (_, _, service_id, _, _) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let own = auth_header(concierge_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let path = format!("/api/v1/tasks/{task_id}/expenses");
    let day = gmed_server::app_time::today();
    let send = async |paid_by: &str, suggestion: &str| {
        let mut fields = submission_fields(Uuid::new_v4(), paid_by, true, day);
        fields.push(("document_missing".to_string(), "true".to_string()));
        fields.push(("billing_suggestion".to_string(), suggestion.to_string()));
        multipart_fields_request(&context.app, &path, &own, &fields).await
    };

    let (status, body) = send("agency", "company").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    // The patient paid himself: there is nothing to propose.
    let (status, body) = send("patient", "agency").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["item"]["billing_suggestion"], json!(null));
    let (status, body) = send("agency", "agency").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let expense_id = body["item"]["id"].as_str().unwrap().to_string();

    let (_, queue) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses?page_size=100",
        &billing,
        None,
    )
    .await;
    let row = queue["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == json!(expense_id))
        .unwrap();
    assert_eq!(row["billing_suggestion"], json!("agency"));

    // Approved like any other: who bears it stays open until Billing says so.
    mark_paid_by_concierge(&context.pool, &expense_id, false).await;
    let (status, posted) = json_request(
        &context.app,
        "POST",
        &format!("{path}/{expense_id}/post"),
        &billing,
        Some(json!({ "request_id": Uuid::new_v4() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    let (_, mine) = json_request(
        &context.app,
        "GET",
        "/api/v1/concierge-expenses/mine",
        &own,
        None,
    )
    .await;
    let own_row = mine["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == json!(expense_id))
        .unwrap();
    assert_eq!(own_row["billing_outcome"], json!("open"), "{own_row}");
}

#[tokio::test]
async fn a_concierge_pays_with_the_company_card_he_carries() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&context.pool, "concierge", &format!("card-{tag}")).await;
    let other_id = seed_user(&context.pool, "concierge", &format!("card-other-{tag}")).await;
    let billing_id = seed_user(&context.pool, "billing", &format!("card-{tag}")).await;
    let (_, _, service_id, order_id, order_leistung_id) =
        seed_financial_fixture(&context.pool, context.admin_id, concierge_id, &tag).await;
    let task_id = linked_task_id(&context.pool, service_id).await;
    let concierge = auth_header(concierge_id, "concierge");
    let other = auth_header(other_id, "concierge");
    let billing = auth_header(billing_id, "billing");
    let today = gmed_server::app_time::today();
    let day = today - Duration::days(1);
    let get = |path: String, bearer: String| {
        let app = context.app.clone();
        async move { json_request(&app, "GET", &path, &bearer, None).await }
    };
    let post = |path: String, bearer: String, body: Value| {
        let app = context.app.clone();
        async move { json_request(&app, "POST", &path, &bearer, Some(body)).await }
    };

    // Only a card has a holder, and only a concierge is one.
    let accounts = "/api/v1/company-financial-accounts".to_string();
    let account = |kind: &str, holder: Uuid| {
        json!({
            "name": format!("{kind} {tag}"), "account_type": kind, "currency": "EUR",
            "opening_balance": "500", "opening_balance_on": "2020-01-01",
            "holder_user_id": holder,
        })
    };
    for bad in [account("bank", concierge_id), account("card", billing_id)] {
        let (status, body) = post(accounts.clone(), billing.clone(), bad).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    let (status, card) = post(
        accounts.clone(),
        billing.clone(),
        account("card", concierge_id),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{card}");
    let card_id = card["id"].as_str().unwrap().to_string();

    // He sees his card by name, a colleague does not, and cannot name it.
    let mine = "/api/v1/concierge-expenses/mine".to_string();
    let (_, own) = get(mine.clone(), concierge.clone()).await;
    assert_eq!(
        own["cards"],
        json!([{ "id": card_id, "name": format!("card {tag}"), "currency": "EUR" }]),
        "{own}"
    );
    let (_, foreign) = get(mine.clone(), other.clone()).await;
    assert_eq!(foreign["cards"], json!([]), "{foreign}");
    let (status, form) = get(
        format!("/api/v1/tasks/{task_id}/expense-context"),
        concierge.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{form}");
    assert_eq!(form["own_cards"][0]["id"], json!(card_id), "{form}");
    let submit = |paid_by: &'static str, account_id: String| {
        let app = context.app.clone();
        let concierge = concierge.clone();
        async move {
            let mut fields = submission_fields(Uuid::new_v4(), paid_by, true, day);
            fields.push(("document_missing".to_string(), "true".to_string()));
            fields.push(("paid_account_id".to_string(), account_id));
            multipart_fields_request(
                &app,
                &format!("/api/v1/tasks/{task_id}/expenses"),
                &concierge,
                &fields,
            )
            .await
        }
    };
    let (status, body) = submit("patient", card_id.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, receipt) = submit("agency", card_id.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    assert_eq!(receipt["item"]["paid_account_id"], json!(card_id));
    assert_eq!(
        receipt["item"]["paid_account_name"],
        json!(format!("card {tag}"))
    );

    // Approved without naming an account, it is booked on the card.
    let expense_id = receipt["item"]["id"].as_str().unwrap();
    let (status, posted) = post(
        format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/post"),
        billing.clone(),
        json!({
            "request_id": Uuid::new_v4(), "order_id": order_id,
            "order_leistung_id": order_leistung_id, "paid_on": day,
            "payment_method": "card", "payment_reference": "Card",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    let booked: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM external_invoice_provider_payment_transactions
           WHERE financial_account_id = $1::uuid AND amount_gross = 119"#,
    )
    .bind(&card_id)
    .fetch_one(&context.pool)
    .await
    .unwrap();
    assert_eq!(booked, 1);

    // Taken from him, the card pays no receipt of his any more.
    let (status, body) = post(
        format!("{accounts}/{card_id}"),
        billing.clone(),
        json!({ "holder_user_id": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = submit("agency", card_id.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "company_card_not_yours", "{body}");
}
