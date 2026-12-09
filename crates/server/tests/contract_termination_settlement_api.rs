use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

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

fn auth_header(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

/// A contract becomes "signed" only with its signed document (owner decision
/// 2026-10-11): record the scan, then set the status.
async fn sign_framework_contract(
    app: &axum::Router,
    pool: &PgPool,
    bearer: &str,
    contract_id: &str,
    patient_id: Uuid,
) {
    let uploaded_by: Uuid =
        sqlx::query_scalar("SELECT created_by FROM framework_contracts WHERE id = $1::uuid")
            .bind(contract_id)
            .fetch_one(pool)
            .await
            .unwrap();
    support::seed_signed_framework_contract_document(pool, Some(patient_id), None, uploaded_by)
        .await;
    let (status, signed) = json_request(
        app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "sign contract: {signed:?}");
}

fn money(value: &Value) -> Decimal {
    value
        .as_str()
        .unwrap_or_else(|| panic!("money value expected, got {value:?}"))
        .parse::<Decimal>()
        .unwrap()
}

fn cents(value: i64) -> Decimal {
    Decimal::new(value, 2)
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!("{tag}-{role}@example.com"))
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_assignment(pool: &PgPool, patient_id: Uuid, user_id: Uuid, assigned_by: Uuid) {
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(assigned_by)
    .execute(pool)
    .await
    .unwrap();
}

#[allow(clippy::too_many_arguments)]
async fn seed_service(
    pool: &PgPool,
    order_id: Uuid,
    patient_id: Uuid,
    description: &str,
    quantity: i64,
    unit_price: i64,
    status: &str,
    agency_service_id: Option<Uuid>,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, status, delivered_at, agency_service_id
           ) VALUES ($1, $2, $3, $4, $5, 'EUR', 19, $6,
                     CASE WHEN $6 = 'planned' THEN NULL ELSE now() END, $7)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(description)
    .bind(Decimal::new(quantity, 0))
    .bind(Decimal::new(unit_price, 0))
    .bind(status)
    .bind(agency_service_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn service_status(pool: &PgPool, service_id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
        .bind(service_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn record_payment(app: &axum::Router, bearer: &str, invoice_id: &str, amount: &str) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments"),
        bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": amount,
            "payment_method": "bank_transfer",
            "payment_reference": "TERMINATION-TEST",
            "received_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "payment response: {body:?}");
    body
}

#[tokio::test]
async fn contract_termination_stops_open_orders_and_settles_what_accrued() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();

    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                               address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Termination', 'Settlement', '1985-05-05', 'diverse', $2, 'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    for user_id in [manager_id, billing_id, interpreter_id] {
        seed_assignment(&pool, patient_id, user_id, admin_id).await;
    }
    let manager = auth_header(manager_id, "patient_manager");
    let billing = auth_header(billing_id, "billing");
    let interpreter = auth_header(interpreter_id, "interpreter");

    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &manager,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "contract: {contract:?}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    sign_framework_contract(&app, &pool, &manager, &contract_id, patient_id).await;

    let flat_fee_catalog_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO agency_service_catalog (
               service_key, service_name, unit_label, unit_price, currency, vat_rate,
               is_active, valid_from, created_by, due_in_full_on_termination
           ) VALUES ($1, 'Organisation der Behandlung (bis 5 Ärzte)', 'Einheit', 450, 'EUR', 19,
                     true, CURRENT_DATE, $2, true)
           RETURNING id"#,
    )
    .bind(format!("organisation_treatment_5doc-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (
               order_number, patient_id, contract_id, phase, status, currency, created_by,
               package_coverage_status, package_coverage_decided_by, package_coverage_decided_at
           ) VALUES ($1, $2, $3::uuid, 'execution', 'active', 'EUR', $4,
                     'not_covered', $4, now())
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 2 h interpreter delivered (142.80), one doctor appointment still planned
    // (cancelled on termination), the organisation flat fee still planned but
    // due in full (535.50).
    let delivered = seed_service(
        &pool,
        order_id,
        patient_id,
        "Dolmetscher-/Betreuungsleistung",
        2,
        60,
        "delivered",
        None,
    )
    .await;
    let planned = seed_service(
        &pool,
        order_id,
        patient_id,
        "Organisation der Behandlung (je 1 Arzt)",
        1,
        100,
        "planned",
        None,
    )
    .await;
    let flat_fee = seed_service(
        &pool,
        order_id,
        patient_id,
        "Organisation der Behandlung (bis 5 Ärzte)",
        1,
        450,
        "planned",
        Some(flat_fee_catalog_id),
    )
    .await;
    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &manager,
        Some(json!({ "notes": "Termination settlement quote" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "quote: {quote:?}");
    let quote_id = quote["id"].as_str().unwrap().to_string();
    // Interpreter hours approved after the quote: billed from the order line.
    let late_hours = seed_service(
        &pool,
        order_id,
        patient_id,
        "Dolmetscher-/Betreuungsleistung (Bericht)",
        1,
        60,
        "approved",
        None,
    )
    .await;

    // Paid advance of 200.
    let advance_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status, due_date,
               total_net, total_vat, total_gross, paid_amount, line_items, created_by
           ) VALUES ($1, $2, $3, 'advance', 'sent', CURRENT_DATE + 14,
                     168.07, 31.93, 200, 0, '[]', $4)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("ADV-{tag}"))
    .bind(billing_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    record_payment(&app, &billing, &advance_id.to_string(), "200").await;

    let accrued = cents(14280) + cents(53550) + cents(7140);
    let paid = cents(20000);

    // Preview: nothing written, same figures as the later snapshot.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts/{contract_id}/termination-preview"),
        &interpreter,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "interpreter preview: {body:?}"
    );
    let (status, preview) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts/{contract_id}/termination-preview"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "preview: {preview:?}");
    let open_orders = preview["open_orders"].as_array().unwrap();
    assert_eq!(open_orders.len(), 1, "preview: {preview:?}");
    let preview_order = &open_orders[0];
    assert_eq!(preview_order["id"], order_id.to_string());
    assert_eq!(money(&preview_order["accrued_gross"]), accrued);
    assert_eq!(money(&preview_order["accrued_net"]), cents(63000));
    assert_eq!(money(&preview_order["paid_gross"]), paid);
    assert_eq!(money(&preview_order["invoiced_gross"]), Decimal::ZERO);
    assert_eq!(money(&preview_order["balance_gross"]), accrued - paid);
    assert_eq!(money(&preview_order["uninvoiced_gross"]), accrued);
    assert_eq!(preview_order["lines"].as_array().unwrap().len(), 3);
    assert_eq!(
        preview_order["cancelled_lines"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        preview_order["cancelled_lines"][0]["order_leistung_id"],
        planned.to_string()
    );
    assert_eq!(service_status(&pool, planned).await, "planned");

    // Termination during the running order.
    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &manager,
        Some(json!({ "reason": "Patient terminated the contract" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "terminate: {terminated:?}");
    assert_eq!(terminated["status"], "terminated");
    let settlements = terminated["settlements"].as_array().unwrap();
    assert_eq!(settlements.len(), 1, "terminate: {terminated:?}");
    assert_eq!(settlements[0]["order_id"], order_id.to_string());
    assert_eq!(settlements[0]["settlement_status"], "open");
    assert_eq!(money(&settlements[0]["accrued_gross"]), accrued);
    assert_eq!(money(&settlements[0]["paid_gross"]), paid);
    assert_eq!(money(&settlements[0]["balance_gross"]), accrued - paid);
    assert_eq!(money(&settlements[0]["uninvoiced_gross"]), accrued);
    // The issued advance is named beside «invoiced» (QA T2-02).
    assert_eq!(
        money(&settlements[0]["advance_invoiced_gross"]),
        cents(20000)
    );
    assert_eq!(settlements[0]["cancelled_services"], 1);
    assert_eq!(settlements[0]["flat_fees_due"], 1);

    let (order_status, cancellation_reason): (String, Option<String>) =
        sqlx::query_as("SELECT status, cancellation_reason FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(order_status, "cancelled");
    assert_eq!(cancellation_reason.as_deref(), Some("contract_terminated"));
    assert_eq!(service_status(&pool, planned).await, "cancelled");
    assert_eq!(service_status(&pool, flat_fee).await, "delivered");
    assert_eq!(service_status(&pool, delivered).await, "delivered");

    let (status, preview_after) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts/{contract_id}/termination-preview"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview_after["open_orders"].as_array().unwrap().len(), 0);

    // Settlement views.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &interpreter,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "interpreter view: {body:?}");
    let (status, settlement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "settlement: {settlement:?}");
    assert_eq!(settlement["status"], "open");
    assert_eq!(settlement["contract_id"], contract_id);
    assert_eq!(money(&settlement["snapshot"]["accrued_gross"]), accrued);
    assert_eq!(money(&settlement["current"]["accrued_gross"]), accrued);
    assert_eq!(
        money(&settlement["current"]["balance_gross"]),
        accrued - paid
    );
    assert_eq!(
        money(&settlement["current"]["advance_invoiced_gross"]),
        cents(20000)
    );
    assert_eq!(settlement["can_settle"], false);
    assert!(settlement["final_invoice"].is_null());
    assert_eq!(settlement["lines"].as_array().unwrap().len(), 3);

    let (status, queue) = json_request(
        &app,
        "GET",
        "/api/v1/invoices/termination-settlements",
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "queue: {queue:?}");
    assert!(
        queue
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["order_id"] == order_id.to_string()),
        "queue: {queue:?}"
    );
    let (status, patient_settlements) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/termination-settlements"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patient_settlements.as_array().unwrap().len(), 1);
    let (status, workspace) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/billing-workspace"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "workspace: {workspace:?}");
    let workspace_order = workspace["orders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == order_id.to_string())
        .expect("terminated order stays in the billing workspace while open");
    assert_eq!(
        workspace_order["cancellation_reason"],
        "contract_terminated"
    );
    assert_eq!(workspace_order["termination_settlement"]["status"], "open");

    // Not balanced yet: plain settle is refused, a write-off needs a note.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/termination-settlement/settle"),
        &billing,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "unbalanced settle: {body:?}");
    assert_eq!(body["error"], "termination_settlement_not_balanced");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/termination-settlement/settle"),
        &billing,
        Some(json!({ "force": true })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "force: {body:?}");
    for bearer in [&manager, &interpreter] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/orders/{order_id}/termination-settlement/settle"),
            bearer,
            Some(json!({ "force": true, "note": "Write-off" })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "settle permission: {body:?}");
    }
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/termination-settlement/final-invoice"),
        &interpreter,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "interpreter invoice: {body:?}"
    );

    // Final invoice: quote lines for the delivered service and the flat fee,
    // the late interpreter hours from the order line, the cancelled doctor
    // appointment is left out; the paid advance is applied.
    let (status, final_invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/termination-settlement/final-invoice"),
        &billing,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "final invoice: {final_invoice:?}"
    );
    assert_eq!(final_invoice["invoice_type"], "final");
    assert_eq!(final_invoice["status"], "draft");
    assert_eq!(final_invoice["quote_id"], quote_id);
    assert_eq!(money(&final_invoice["total_gross"]), accrued);
    assert_eq!(final_invoice["idempotent_replay"], false);
    let final_invoice_id = final_invoice["id"].as_str().unwrap().to_string();
    let allocated_services: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT order_leistung_id FROM invoice_order_line_allocations
           WHERE invoice_id = $1::uuid ORDER BY order_leistung_id"#,
    )
    .bind(&final_invoice_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut expected_allocated = vec![delivered, flat_fee];
    expected_allocated.sort();
    assert_eq!(allocated_services, expected_allocated);
    let direct_lines = final_invoice["line_items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["source"] == "termination_order_service")
        .collect::<Vec<_>>();
    assert_eq!(direct_lines.len(), 1, "invoice: {final_invoice:?}");
    assert_eq!(
        direct_lines[0]["source_order_leistung_id"],
        late_hours.to_string()
    );
    // The draft reserves the services; they are invoiced when it is released.
    for service in [delivered, flat_fee, late_hours] {
        assert_ne!(service_status(&pool, service).await, "invoiced");
    }
    assert_eq!(service_status(&pool, planned).await, "cancelled");

    let (status, replay) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/termination-settlement/final-invoice"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "replay: {replay:?}");
    assert_eq!(replay["id"], final_invoice_id);
    assert_eq!(replay["idempotent_replay"], true);

    // Release, collect the rest, then close the settlement.
    let (status, sent) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{final_invoice_id}/status"),
        &billing,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "send final invoice: {sent:?}");
    for service in [delivered, flat_fee, late_hours] {
        assert_eq!(service_status(&pool, service).await, "invoiced");
    }
    // Releasing the final invoice credits the paid advance automatically.
    assert_eq!(money(&sent["prepayment_applied_amount"]), paid);
    assert_eq!(
        sent["prepayment_allocations"][0]["advance_invoice_id"],
        advance_id.to_string()
    );
    let remaining = accrued - paid;
    record_payment(&app, &billing, &final_invoice_id, &remaining.to_string()).await;

    let (status, settlement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(money(&settlement["current"]["invoiced_gross"]), accrued);
    assert_eq!(money(&settlement["current"]["paid_gross"]), accrued);
    assert_eq!(
        money(&settlement["current"]["balance_gross"]),
        Decimal::ZERO
    );
    assert_eq!(
        money(&settlement["current"]["uninvoiced_gross"]),
        Decimal::ZERO
    );
    assert_eq!(settlement["can_settle"], true);
    assert_eq!(settlement["final_invoice"]["id"], final_invoice_id);

    let (status, settled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/termination-settlement/settle"),
        &billing,
        Some(json!({ "note": "Final invoice paid" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "settle: {settled:?}");
    assert_eq!(settled["status"], "settled");
    assert_eq!(settled["settlement_forced"], false);
    assert!(settled["settled_at"].is_string());
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/termination-settlement/settle"),
        &billing,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "second settle: {body:?}");

    let (status, settled_queue) = json_request(
        &app,
        "GET",
        "/api/v1/invoices/termination-settlements?status=settled",
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        settled_queue
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["order_id"] == order_id.to_string())
    );
}

#[tokio::test]
async fn terminating_a_contract_without_activity_closes_the_empty_settlement() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                               address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Empty', 'Settlement', '1985-05-05', 'diverse', $2, 'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let manager = auth_header(manager_id, "patient_manager");
    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &manager,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "contract: {contract:?}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    sign_framework_contract(&app, &pool, &manager, &contract_id, patient_id).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, contract_id, status, currency, created_by)
           VALUES ($1, $2, $3::uuid, 'paused', 'EUR', $4)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let planned = seed_service(
        &pool, order_id, patient_id, "Transfer", 1, 100, "planned", None,
    )
    .await;

    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &manager,
        Some(json!({ "reason": "Patient moved abroad" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "terminate: {terminated:?}");
    assert_eq!(terminated["settlements"][0]["settlement_status"], "settled");
    assert_eq!(service_status(&pool, planned).await, "cancelled");
    let settlement_status: String =
        sqlx::query_scalar("SELECT status FROM order_termination_settlements WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(settlement_status, "settled");
}

/// A stopped order releases what was still scheduled for it, like a manual
/// order cancellation: upcoming appointments are cancelled, and so are past
/// ones nothing shows to have taken place (QA T2-06); a past visit with a
/// booked interpreter stays open for the report. Pending amount amendments
/// are rejected.
#[tokio::test]
async fn contract_termination_cancels_upcoming_appointments_and_pending_amendments() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                               address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Scheduled', 'Work', '1980-03-03', 'diverse', $2, 'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let manager = auth_header(manager_id, "patient_manager");
    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &manager,
        Some(json!({ "patient_id": patient_id, "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "contract: {contract:?}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    sign_framework_contract(&app, &pool, &manager, &contract_id, patient_id).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, contract_id, status, phase, currency, created_by)
           VALUES ($1, $2, $3::uuid, 'active', 'execution', 'EUR', $4)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let today = gmed_server::app_time::today();
    let appointment = |date: chrono::NaiveDate, status: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO appointments (
                        patient_id, order_id, appointment_type, title, date, status, created_by
                   ) VALUES ($1, $2, 'non_medical', 'Transfer', $3, $4, $5)
                   RETURNING id"#,
            )
            .bind(patient_id)
            .bind(order_id)
            .bind(date)
            .bind(status)
            .bind(admin_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let upcoming = appointment(today + chrono::Duration::days(7), "confirmed").await;
    let past = appointment(today - chrono::Duration::days(7), "confirmed").await;
    // Past and unfinished, but an interpreter is booked on it: it may have
    // taken place and stays open for the interpreter's report.
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let past_booked: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, order_id, appointment_type, title, date, status, created_by,
                interpreter_id, interpreter_response
           ) VALUES ($1, $2, 'medical', 'Visit', $3, 'confirmed', $4, $5, 'accepted')
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(today - chrono::Duration::days(5))
    .bind(admin_id)
    .bind(interpreter_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let amendment: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_amendments (order_id, delta_amount, agreed_note, requested_by, vat_treatment, vat_rate)
           VALUES ($1, 80, 'Extra hour', $2, 'standard_vat', 19)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(manager_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // The preview names the appointments the termination cancels, in date
    // order: the past one that never took place and the upcoming one, not
    // the past one with a booked interpreter (QA 2026-10-11 C-15, QA T2-06).
    let (status, preview) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts/{contract_id}/termination-preview"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "preview: {preview:?}");
    let previewed = preview["open_orders"][0]["cancelled_appointments"]
        .as_array()
        .expect("cancelled appointments in the preview");
    assert_eq!(previewed.len(), 2, "preview: {preview:?}");
    assert_eq!(previewed[0]["id"], past.to_string());
    assert_eq!(previewed[1]["id"], upcoming.to_string());
    assert_eq!(
        previewed[1]["date"],
        (today + chrono::Duration::days(7)).to_string()
    );

    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &manager,
        Some(json!({ "reason": "Patient changed agency" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "terminate: {terminated:?}");
    let appointment_status = |id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT status FROM appointments WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(appointment_status(upcoming).await, "cancelled");
    assert_eq!(appointment_status(past).await, "cancelled");
    assert_eq!(appointment_status(past_booked).await, "confirmed");
    let mut cancelled_ids: Vec<String> = terminated["settlements"][0]["cancelled_appointment_ids"]
        .as_array()
        .expect("cancelled appointment ids")
        .iter()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect();
    cancelled_ids.sort();
    let mut expected_ids = vec![past.to_string(), upcoming.to_string()];
    expected_ids.sort();
    assert_eq!(cancelled_ids, expected_ids, "terminate: {terminated:?}");
    let (amendment_status, decided_by): (String, Option<Uuid>) =
        sqlx::query_as("SELECT status, decided_by FROM order_amendments WHERE id = $1")
            .bind(amendment)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(amendment_status, "rejected");
    assert_eq!(decided_by, Some(manager_id));
    let order_status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(order_status, "cancelled");
}

/// A completed order (already in the final follow-up phase, or with a terminal
/// status) is left alone by the termination: it is neither previewed nor
/// stopped nor settled and keeps its status, phase and services. Running
/// orders are stopped and settled as before.
#[tokio::test]
async fn contract_termination_leaves_completed_orders_untouched() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                               address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Completed', 'Order', '1985-05-05', 'diverse', $2, 'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let manager = auth_header(manager_id, "patient_manager");
    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &manager,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "contract: {contract:?}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    sign_framework_contract(&app, &pool, &manager, &contract_id, patient_id).await;

    let seed_order = |number: String, phase: &'static str, status: &'static str| {
        let pool = pool.clone();
        let contract_id = contract_id.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO orders (order_number, patient_id, contract_id, phase, status, currency, created_by)
                   VALUES ($1, $2, $3::uuid, $4, $5, 'EUR', $6)
                   RETURNING id"#,
            )
            .bind(number)
            .bind(patient_id)
            .bind(&contract_id)
            .bind(phase)
            .bind(status)
            .bind(admin_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    // Finished and paid, stage 5/5 "follow-up": still `active`.
    let followup_order = seed_order(format!("ORD-FUP-{tag}"), "followup", "active").await;
    let followup_billed = seed_service(
        &pool,
        followup_order,
        patient_id,
        "Dolmetscher-/Betreuungsleistung",
        2,
        60,
        "invoiced",
        None,
    )
    .await;
    let followup_planned = seed_service(
        &pool,
        followup_order,
        patient_id,
        "Nachsorge-Telefonat",
        1,
        30,
        "planned",
        None,
    )
    .await;
    let completed_order = seed_order(format!("ORD-DONE-{tag}"), "followup", "completed").await;
    let running_order = seed_order(format!("ORD-RUN-{tag}"), "execution", "active").await;
    let running_planned = seed_service(
        &pool,
        running_order,
        patient_id,
        "Transfer",
        1,
        100,
        "planned",
        None,
    )
    .await;

    let (status, preview) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts/{contract_id}/termination-preview"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "preview: {preview:?}");
    let open_orders = preview["open_orders"].as_array().unwrap();
    assert_eq!(open_orders.len(), 1, "preview: {preview:?}");
    assert_eq!(open_orders[0]["id"], running_order.to_string());

    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &manager,
        Some(json!({ "reason": "Patient terminated after the treatment" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "terminate: {terminated:?}");
    let settlements = terminated["settlements"].as_array().unwrap();
    assert_eq!(settlements.len(), 1, "terminate: {terminated:?}");
    assert_eq!(settlements[0]["order_id"], running_order.to_string());

    let order_state = |order_id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (String, String, Option<String>, Option<Uuid>)>(
                "SELECT phase, status, cancellation_reason, contract_id FROM orders WHERE id = $1",
            )
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let contract_uuid = Uuid::parse_str(&contract_id).unwrap();
    assert_eq!(
        order_state(followup_order).await,
        (
            "followup".to_string(),
            "active".to_string(),
            None,
            Some(contract_uuid)
        )
    );
    assert_eq!(
        order_state(completed_order).await,
        (
            "followup".to_string(),
            "completed".to_string(),
            None,
            Some(contract_uuid)
        )
    );
    let (_, running_status, running_reason, _) = order_state(running_order).await;
    assert_eq!(running_status, "cancelled");
    assert_eq!(running_reason.as_deref(), Some("contract_terminated"));

    assert_eq!(service_status(&pool, followup_billed).await, "invoiced");
    assert_eq!(service_status(&pool, followup_planned).await, "planned");
    assert_eq!(service_status(&pool, running_planned).await, "cancelled");
    let settled_orders: Vec<Uuid> = sqlx::query_scalar(
        "SELECT order_id FROM order_termination_settlements WHERE contract_id = $1",
    )
    .bind(contract_uuid)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(settled_orders, vec![running_order]);
}

/// An unconfirmed intake draft (e.g. a repeat intake) linked to the contract is
/// not stopped or settled on termination: it is detached from the contract so
/// the intake continues and later needs a new contract.
#[tokio::test]
async fn contract_termination_detaches_unconfirmed_drafts_without_settling_them() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                               address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Draft', 'Detach', '1985-05-05', 'diverse', $2, 'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let manager = auth_header(manager_id, "patient_manager");
    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &manager,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "contract: {contract:?}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    sign_framework_contract(&app, &pool, &manager, &contract_id, patient_id).await;

    let running_order: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, contract_id, status, currency, created_by)
           VALUES ($1, $2, $3::uuid, 'active', 'EUR', $4)
           RETURNING id"#,
    )
    .bind(format!("ORD-RUN-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let running_planned = seed_service(
        &pool,
        running_order,
        patient_id,
        "Transfer",
        1,
        100,
        "planned",
        None,
    )
    .await;

    let draft_order: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (
               order_number, patient_id, contract_id, phase, status, currency,
               intake_state, created_by
           ) VALUES ($1, $2, $3::uuid, 'discovery', 'active', 'EUR', 'draft', $4)
           RETURNING id"#,
    )
    .bind(format!("ORD-DRAFT-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_intakes (order_id, data, prepared_data, baseline_facts)
           VALUES ($1,
                   jsonb_build_object('step', 3, 'contract_id', $2::uuid),
                   jsonb_build_object('contract_id', $2::uuid),
                   '{}'::jsonb)"#,
    )
    .bind(draft_order)
    .bind(Uuid::parse_str(&contract_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let draft_planned = seed_service(
        &pool,
        draft_order,
        patient_id,
        "Organisation der Behandlung (je 1 Arzt)",
        1,
        100,
        "planned",
        None,
    )
    .await;

    // The preview lists only the running order; the draft is not settled.
    let (status, preview) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts/{contract_id}/termination-preview"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "preview: {preview:?}");
    let open_orders = preview["open_orders"].as_array().unwrap();
    assert_eq!(open_orders.len(), 1, "preview: {preview:?}");
    assert_eq!(open_orders[0]["id"], running_order.to_string());

    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &manager,
        Some(json!({ "reason": "Patient terminated the contract" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "terminate: {terminated:?}");
    let settlements = terminated["settlements"].as_array().unwrap();
    assert_eq!(settlements.len(), 1, "terminate: {terminated:?}");
    assert_eq!(settlements[0]["order_id"], running_order.to_string());
    let detached = terminated["detached_draft_orders"].as_array().unwrap();
    assert_eq!(detached.len(), 1, "terminate: {terminated:?}");
    assert_eq!(detached[0]["order_id"], draft_order.to_string());

    assert_eq!(service_status(&pool, running_planned).await, "cancelled");
    let (draft_status, draft_state, draft_contract, draft_reason): (
        String,
        String,
        Option<Uuid>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT status, intake_state, contract_id, cancellation_reason FROM orders WHERE id = $1",
    )
    .bind(draft_order)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(draft_status, "active");
    assert_eq!(draft_state, "draft");
    assert_eq!(draft_contract, None);
    assert_eq!(draft_reason, None);
    assert_eq!(service_status(&pool, draft_planned).await, "planned");
    let draft_settlements: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM order_termination_settlements WHERE order_id = $1",
    )
    .bind(draft_order)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(draft_settlements, 0);
    let (intake_data, prepared_data, revision): (Value, Value, i64) = sqlx::query_as(
        "SELECT data, prepared_data, revision FROM order_intakes WHERE order_id = $1",
    )
    .bind(draft_order)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(intake_data["contract_id"].is_null(), "{intake_data}");
    assert_eq!(intake_data["step"], 3);
    assert!(prepared_data["contract_id"].is_null(), "{prepared_data}");
    assert_eq!(revision, 1);
}

/// The settlement uses the account-statement basis and bills exactly what is
/// not invoiced yet, also when an earlier invoice came from a legacy quote line
/// without a service link: the flat fee of 1,000 € was already invoiced that
/// way, only 29.30 € of interpreter time is open. Before, "create final
/// invoice" billed the flat fee again (1,000 €) and the settlement and the
/// patient card disagreed by the uninvoiced amount.
#[tokio::test]
async fn termination_settlement_matches_legacy_invoice_lines_and_the_patient_balance() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                               address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Legacy', 'Settlement', '1979-02-03', 'diverse', $2, 'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    for user_id in [manager_id, billing_id] {
        seed_assignment(&pool, patient_id, user_id, admin_id).await;
    }
    let manager = auth_header(manager_id, "patient_manager");
    let billing = auth_header(billing_id, "billing");
    let ceo = auth_header(admin_id, "ceo");

    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &manager,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "contract: {contract:?}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    sign_framework_contract(&app, &pool, &manager, &contract_id, patient_id).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, contract_id, phase, status, currency, created_by)
           VALUES ($1, $2, $3::uuid, 'execution', 'active', 'EUR', $4)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    // Flat fee 840.34 net + 19 % = 1,000.00; interpreter 24.62 net = 29.30.
    for (description, price) in [
        ("Organisation der Behandlung", cents(84034)),
        ("Dolmetscherleistung", cents(2462)),
    ] {
        sqlx::query(
            r#"INSERT INTO order_leistungen (
                   order_id, patient_id, description, quantity, unit_price, currency,
                   vat_rate, status, delivered_at
               ) VALUES ($1, $2, $3, 1, $4, 'EUR', 19, 'delivered', now())"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .bind(description)
        .bind(price)
        .execute(&pool)
        .await
        .unwrap();
    }
    // Released invoice from a hand-written quote: its line names no service.
    let legacy_invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status, due_date,
               total_net, total_vat, total_gross, paid_amount, line_items, created_by
           ) VALUES ($1, $2, $3, 'interim', 'sent', CURRENT_DATE + 14,
                     840.34, 159.66, 1000, 0,
                     '[{"description":"Organisation der Behandlung","quantity":"1","unit_price":"840.34","vat_rate":"19","is_cost_passthrough":false,"line_net":"840.34","line_vat":"159.66","line_gross":"1000","quote_line_index":0}]',
                     $4)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-LEGACY-{tag}"))
    .bind(billing_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let advance_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status, due_date,
               total_net, total_vat, total_gross, paid_amount, line_items, created_by
           ) VALUES ($1, $2, $3, 'advance', 'sent', CURRENT_DATE + 14,
                     588.24, 111.76, 700, 0, '[]', $4)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("ADV-{tag}"))
    .bind(billing_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    record_payment(&app, &billing, &advance_id.to_string(), "700").await;

    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &manager,
        Some(json!({ "reason": "Patient terminated the contract" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "terminate: {terminated:?}");
    let snapshot = &terminated["settlements"][0];
    assert_eq!(money(&snapshot["accrued_gross"]), cents(102930));
    assert_eq!(money(&snapshot["invoiced_gross"]), cents(100000));
    assert_eq!(money(&snapshot["uninvoiced_gross"]), cents(2930));
    assert_eq!(money(&snapshot["paid_gross"]), cents(70000));
    assert_eq!(money(&snapshot["balance_gross"]), cents(32930));

    let (status, settlement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "settlement: {settlement:?}");
    let current = &settlement["current"];
    assert_eq!(money(&current["uninvoiced_gross"]), cents(2930));
    assert_eq!(money(&current["billable_gross"]), cents(2930));
    assert_eq!(money(&current["unmatched_invoiced_gross"]), Decimal::ZERO);
    assert_eq!(money(&current["balance_gross"]), cents(32930));

    // The patient card (staff account statement) owes the same amount.
    let statement_balance = |statement: &Value| money(&statement["summary"]["calculated_balance"]);
    let (status, statement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/account-statement?currency=EUR"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "statement: {statement:?}");
    assert_eq!(statement_balance(&statement), cents(32930), "{statement:?}");
    assert!(
        statement["movements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|movement| movement["kind"] == "termination_uninvoiced"
                && movement["debit"] == "29.3"),
        "{statement:?}"
    );

    // The final invoice bills exactly the open 29.30, not the flat fee again.
    let (status, final_invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/termination-settlement/final-invoice"),
        &billing,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "final invoice: {final_invoice:?}"
    );
    assert_eq!(money(&final_invoice["total_gross"]), cents(2930));
    assert_eq!(final_invoice["line_items"].as_array().unwrap().len(), 1);
    assert_eq!(
        final_invoice["line_items"][0]["description"],
        "Dolmetscherleistung"
    );
    let final_invoice_id = final_invoice["id"].as_str().unwrap().to_string();

    // The draft is still not released: the balance does not move.
    let (status, settlement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(money(&settlement["current"]["draft_gross"]), cents(2930));
    assert_eq!(
        money(&settlement["current"]["billable_gross"]),
        Decimal::ZERO
    );
    assert_eq!(money(&settlement["current"]["balance_gross"]), cents(32930));
    let (_, statement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/account-statement?currency=EUR"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(statement_balance(&statement), cents(32930));

    // Released: the settlement and the patient balance still agree.
    let (status, sent) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{final_invoice_id}/status"),
        &billing,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "release: {sent:?}");
    let (_, settlement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &billing,
        None,
    )
    .await;
    assert_eq!(
        money(&settlement["current"]["invoiced_gross"]),
        cents(102930)
    );
    assert_eq!(
        money(&settlement["current"]["uninvoiced_gross"]),
        Decimal::ZERO
    );
    assert_eq!(money(&settlement["current"]["balance_gross"]), cents(32930));
    let (_, statement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/account-statement?currency=EUR"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(statement_balance(&statement), cents(32930));
    assert!(
        !statement["movements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|movement| movement["kind"] == "termination_uninvoiced")
    );

    // A credit note lowers the claim; it does not reopen the service.
    let (status, credit) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{legacy_invoice_id}/credit-notes"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 0, "amount_gross": "100" }],
            "reason": "Goodwill",
            "issued_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "credit: {credit:?}");
    let (_, settlement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &billing,
        None,
    )
    .await;
    assert_eq!(
        money(&settlement["current"]["uninvoiced_gross"]),
        Decimal::ZERO
    );
    assert_eq!(money(&settlement["current"]["balance_gross"]), cents(22930));
    let (_, statement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/account-statement?currency=EUR"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(statement_balance(&statement), cents(22930));
}

/// A service invoiced in advance but never delivered did not accrue: the
/// settlement owes it back to the patient until a credit note corrects the
/// invoice (status audit Q7).
#[tokio::test]
async fn termination_credits_services_invoiced_in_advance_but_not_delivered() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                               address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Advance', 'Hotel', '1979-02-03', 'diverse', $2, 'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    for user_id in [manager_id, billing_id] {
        seed_assignment(&pool, patient_id, user_id, admin_id).await;
    }
    let manager = auth_header(manager_id, "patient_manager");
    let billing = auth_header(billing_id, "billing");

    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &manager,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "contract: {contract:?}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    sign_framework_contract(&app, &pool, &manager, &contract_id, patient_id).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, contract_id, phase, status, currency, created_by)
           VALUES ($1, $2, $3::uuid, 'execution', 'active', 'EUR', $4)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    // Delivered and invoiced: 840.34 net + 19 % = 1,000.00.
    let delivered: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, status, delivered_at
           ) VALUES ($1, $2, 'Organisation der Behandlung', 1, 840.34, 'EUR', 19, 'invoiced', now())
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    // Invoiced in advance, never delivered: hotel at cost, 481.50.
    let hotel: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, status
           ) VALUES ($1, $2, 'Hotel', 3, 160.50, 'EUR', 0, true, 'invoiced')
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status, due_date,
               issued_at, total_net, total_vat, total_gross, paid_amount, line_items, created_by
           ) VALUES ($1, $2, $3, 'interim', 'sent', CURRENT_DATE + 14, now() - interval '3 days',
                     1321.84, 159.66, 1481.50, 0,
                     jsonb_build_array(
                         jsonb_build_object('description', 'Organisation der Behandlung', 'quantity', '1',
                             'unit_price', '840.34', 'vat_rate', '19', 'is_cost_passthrough', false,
                             'line_net', '840.34', 'line_vat', '159.66', 'line_gross', '1000',
                             'source_order_leistung_id', $5::uuid),
                         jsonb_build_object('description', 'Hotel', 'quantity', '3',
                             'unit_price', '160.5', 'vat_rate', '0', 'is_cost_passthrough', true,
                             'line_net', '481.50', 'line_vat', '0', 'line_gross', '481.50',
                             'source_order_leistung_id', $6::uuid)),
                     $4)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-ADV-{tag}"))
    .bind(billing_id)
    .bind(delivered)
    .bind(hotel)
    .fetch_one(&pool)
    .await
    .unwrap();
    record_payment(&app, &billing, &invoice_id.to_string(), "1481.50").await;

    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &manager,
        Some(json!({ "reason": "Patient terminated the contract" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "terminate: {terminated:?}");
    let snapshot = &terminated["settlements"][0];
    assert_eq!(money(&snapshot["accrued_gross"]), cents(100000));
    assert_eq!(money(&snapshot["invoiced_gross"]), cents(148150));
    assert_eq!(money(&snapshot["balance_gross"]), cents(-48150));

    let (status, settlement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "settlement: {settlement:?}");
    assert_eq!(
        money(&settlement["current"]["to_credit_gross"]),
        cents(48150)
    );
    assert_eq!(
        settlement["current"]["undelivered_lines"][0]["order_leistung_id"],
        hotel.to_string()
    );
    assert_eq!(settlement["can_settle"], false);
    // The stopped order is audited with the termination.
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'terminate_order_for_contract' AND entity_id = $1",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // Crediting the hotel line moves the amount from "to credit" into the
    // invoice correction; the balance still asks for the refund.
    let (status, credit) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 1 }],
            "reason": "Hotel nicht in Anspruch genommen",
            "issued_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "credit: {credit:?}");
    let (_, settlement) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/termination-settlement"),
        &billing,
        None,
    )
    .await;
    assert_eq!(
        money(&settlement["current"]["to_credit_gross"]),
        Decimal::ZERO
    );
    assert_eq!(
        money(&settlement["current"]["invoiced_gross"]),
        cents(100000)
    );
    assert_eq!(
        money(&settlement["current"]["balance_gross"]),
        cents(-48150)
    );
}

/// Approved package overage is part of what a stopped order owes: it was lost
/// on termination and cancellation (QA 2026-11-01, T3-1, T3-2).
#[tokio::test]
async fn termination_settles_and_bills_approved_package_overage() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                               address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Overage', 'Settlement', '1985-05-05', 'diverse', $2, 'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    for user_id in [manager_id, billing_id] {
        seed_assignment(&pool, patient_id, user_id, admin_id).await;
    }
    let manager = auth_header(manager_id, "patient_manager");
    let billing = auth_header(billing_id, "billing");
    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &manager,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "contract: {contract:?}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    sign_framework_contract(&app, &pool, &manager, &contract_id, patient_id).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, contract_id, status, currency, created_by)
           VALUES ($1, $2, $3::uuid, 'active', 'EUR', $4)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let standard_profile_id: Uuid =
        sqlx::query_scalar("SELECT id FROM tax_profiles WHERE profile_key = 'standard_vat'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, package) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing,
        Some(json!({
            "package_key": format!("pkg_{tag}"),
            "name": "Reserve",
            "base_price_net": 0,
            "items": [{
                "description": "Interpreter hour",
                "included_quantity": 1,
                "unit_label": "hour",
                "overage_unit_price_net": "33.33",
                "tax_profile_id": standard_profile_id
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{package}");
    let item_id = package["items"][0]["id"].as_str().unwrap().to_string();
    let (status, assigned) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages"),
        &billing,
        Some(json!({ "package_id": package["id"], "order_id": order_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{assigned}");
    let assigned_id = assigned["id"].as_str().unwrap().to_string();
    let (status, consumption) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages/{assigned_id}/consume"),
        &billing,
        Some(json!({ "package_item_id": item_id, "quantity": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consumption}");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages/{assigned_id}/overage-approval"),
        &billing,
        Some(json!({ "package_item_id": item_id, "approval_status": "approved" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &manager,
        Some(json!({ "reason": "Patient moved abroad" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "terminate: {terminated:?}");
    assert_eq!(terminated["settlements"][0]["settlement_status"], "open");

    let settlement_path = format!("/api/v1/orders/{order_id}/termination-settlement");
    let (status, settlement) = json_request(&app, "GET", &settlement_path, &billing, None).await;
    assert_eq!(status, StatusCode::OK, "{settlement}");
    assert_eq!(
        money(&settlement["current"]["uninvoiced_gross"]),
        cents(3966)
    );
    assert_eq!(money(&settlement["current"]["billable_gross"]), cents(3966));

    let (status, invoice) = json_request(
        &app,
        "POST",
        &format!("{settlement_path}/final-invoice"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice}");
    assert_eq!(money(&invoice["total_gross"]), cents(3966));
    assert_eq!(
        invoice["line_items"][0]["source"],
        "service_package_overage"
    );
    let linked: Option<Uuid> =
        sqlx::query_scalar("SELECT invoice_id FROM service_package_consumptions WHERE id = $1")
            .bind(Uuid::parse_str(consumption["id"].as_str().unwrap()).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        linked.map(|id| id.to_string()).as_deref(),
        invoice["id"].as_str()
    );

    // The draft now carries it: counted once, and nothing is billable twice.
    let (status, settlement) = json_request(&app, "GET", &settlement_path, &billing, None).await;
    assert_eq!(status, StatusCode::OK, "{settlement}");
    assert_eq!(
        money(&settlement["current"]["uninvoiced_gross"]),
        cents(3966)
    );
    assert_eq!(money(&settlement["current"]["billable_gross"]), cents(0));
    assert_eq!(
        money(&settlement["current"]["unmatched_invoiced_gross"]),
        cents(0)
    );
}
