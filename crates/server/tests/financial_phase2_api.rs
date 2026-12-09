use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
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

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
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

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
                patient_id, first_name, last_name, birth_date, gender, created_by,
                address_street, address_zip, address_city, address_country
           ) VALUES ($1, 'Phase', 'Two', '1990-01-01', 'diverse', $2,
                'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_assignment(pool: &PgPool, patient_id: Uuid, user_id: Uuid, actor_id: Uuid) {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)
           ON CONFLICT (patient_id, user_id)
           DO UPDATE SET revoked_at = NULL, assigned_by = $3, assigned_at = now()"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(actor_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_order(pool: &PgPool, patient_id: Uuid, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (
                order_number, patient_id, phase, status, created_by,
                package_coverage_status, package_coverage_decided_by,
                package_coverage_decided_at
           ) VALUES (
                $1, $2, 'execution', 'active', $3,
                'not_covered', $3, now()
           ) RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order_line(
    pool: &PgPool,
    order_id: Uuid,
    description: &str,
    quantity: i32,
    unit_price: i32,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, status,
                delivered_at, approved_at
           ) VALUES ($1, $2, $3, $4, 19, 'approved', now(), now())
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(description)
    .bind(quantity)
    .bind(unit_price)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn create_quote(app: &axum::Router, bearer: &str, order_id: Uuid) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        bearer,
        Some(json!({ "notes": "Phase 2 quote" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "quote response: {body:?}");
    body
}

#[tokio::test]
async fn partial_interims_allocate_quantities_and_final_consumes_only_remaining() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("phase2-partial");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let first_line = seed_order_line(&pool, order_id, "Interpreter", 3, 100).await;
    let second_line = seed_order_line(&pool, order_id, "Driver", 2, 50).await;
    let manager = auth_header_for(manager_id, "patient_manager");
    let billing = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &manager, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    for payload in [
        json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": 1 }]
        }),
        json!({
            "invoice_type": "interim",
            "line_items": [
                { "line_index": 0, "quantity": 1 },
                { "line_index": 1, "quantity": 1 }
            ]
        }),
    ] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/quotes/{quote_id}/invoices"),
            &billing,
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "interim response: {body:?}");
    }
    // Drafts only reserve the services; they are billed once released.
    let drafts: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM invoices WHERE quote_id = $1 AND status = 'draft' ORDER BY created_at, id",
    )
    .bind(Uuid::parse_str(quote_id).unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    for invoice_id in drafts {
        let (status, released) = json_request(
            &app,
            "POST",
            &format!("/api/v1/invoices/{invoice_id}/status"),
            &billing,
            Some(json!({ "status": "sent" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "release response: {released:?}");
    }

    let (status, partial_order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &manager,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "partial order response: {partial_order:?}"
    );
    let partial_services = partial_order["leistungen"].as_array().unwrap();
    for service_id in [first_line, second_line] {
        let service_id = service_id.to_string();
        let service = partial_services
            .iter()
            .find(|item| item["id"].as_str() == Some(service_id.as_str()))
            .unwrap();
        assert_eq!(service["billing_status"], "partially_invoiced");
        assert!(!service["invoice_references"].as_array().unwrap().is_empty());
    }

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": 2 }]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "over-allocation response: {body:?}"
    );

    let (status, final_invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing,
        Some(json!({
            "invoice_type": "final",
            "line_items": [
                { "line_index": 0, "quantity": 1 },
                { "line_index": 1, "quantity": 1 }
            ]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "final response: {final_invoice:?}"
    );

    let allocated: Vec<(i32, rust_decimal::Decimal)> = sqlx::query(
        r#"SELECT quote_line_index, SUM(quantity) AS quantity
           FROM invoice_order_line_allocations
           WHERE quote_id = $1
           GROUP BY quote_line_index
           ORDER BY quote_line_index"#,
    )
    .bind(Uuid::parse_str(quote_id).unwrap())
    .fetch_all(&pool)
    .await
    .unwrap()
    .into_iter()
    .map(|row| (row.get("quote_line_index"), row.get("quantity")))
    .collect();
    assert_eq!(allocated[0].1, rust_decimal::Decimal::new(3, 0));
    assert_eq!(allocated[1].1, rust_decimal::Decimal::new(2, 0));
    // Drafts only reserve the services; they are billed once released.
    let drafts: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM invoices WHERE quote_id = $1 AND status = 'draft' ORDER BY created_at, id",
    )
    .bind(Uuid::parse_str(quote_id).unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    for invoice_id in drafts {
        let (status, released) = json_request(
            &app,
            "POST",
            &format!("/api/v1/invoices/{invoice_id}/status"),
            &billing,
            Some(json!({ "status": "sent" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "release response: {released:?}");
    }
    let service_ids = vec![first_line, second_line];
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = ANY($1) ORDER BY id")
            .bind(&service_ids)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(statuses.iter().all(|status| status == "invoiced"));

    let (status, awaiting_order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        awaiting_order["leistungen"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["billing_status"] == "awaiting_payment")
    );

    // All three invoices were released (and numbered) before payment.
    let released_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM invoices WHERE quote_id = $1 AND released_at IS NOT NULL",
    )
    .bind(Uuid::parse_str(quote_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(released_count, 3);

    sqlx::query(
        r#"UPDATE invoices
           SET paid_amount = total_gross, status = 'paid', paid_at = now()
           WHERE quote_id = $1 AND status <> 'cancelled'"#,
    )
    .bind(Uuid::parse_str(quote_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let (status, paid_order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        paid_order["leistungen"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["billing_status"] == "paid")
    );
}

#[tokio::test]
async fn paid_advance_can_be_applied_in_parts_and_cancellation_requires_releasing_it() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("phase2-advance");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let order_line = seed_order_line(&pool, order_id, "Deposit-backed service", 1, 50).await;
    let manager = auth_header_for(manager_id, "patient_manager");
    let billing = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &manager, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, advance) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing,
        Some(json!({
            "invoice_type": "advance",
            "line_items": [{ "line_index": 0, "quantity": 1 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let advance_id = advance["id"].as_str().unwrap();
    let advance_gross = advance["total_gross"].as_str().unwrap();
    let (status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{advance_id}/status"),
        &billing,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "release advance: {released:?}");
    let (status, paid_advance) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{advance_id}/status"),
        &billing,
        Some(json!({ "status": "paid", "paid_amount": advance_gross })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "advance payment: {paid_advance:?}");

    let (status, settlement) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": 1 }]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "settlement response: {settlement:?}"
    );
    let settlement_id = settlement["id"].as_str().unwrap();
    let (status, sent) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{settlement_id}/status"),
        &billing,
        Some(json!({ "status": "sent", "paid_amount": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "send settlement: {sent:?}");

    let first_prepayment_request_id = Uuid::new_v4();
    for (amount, request_id) in [
        ("20.00", first_prepayment_request_id),
        ("39.50", Uuid::new_v4()),
    ] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/invoices/{settlement_id}/prepayment-allocations"),
            &billing,
            Some(json!({
                "request_id": request_id,
                "advance_invoice_id": advance_id,
                "amount_gross": amount
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "prepayment apply response: {body:?}"
        );
    }

    let (status, replayed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{settlement_id}/prepayment-allocations"),
        &billing,
        Some(json!({
            "request_id": first_prepayment_request_id,
            "advance_invoice_id": advance_id,
            "amount_gross": "20.00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "prepayment replay: {replayed:?}");
    assert_eq!(
        replayed["prepayment_applied_amount"]
            .as_str()
            .unwrap()
            .parse::<rust_decimal::Decimal>()
            .unwrap(),
        rust_decimal::Decimal::new(5950, 2)
    );
    let (status, drift) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{settlement_id}/prepayment-allocations"),
        &billing,
        Some(json!({
            "request_id": first_prepayment_request_id,
            "advance_invoice_id": advance_id,
            "amount_gross": "20.01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "prepayment drift: {drift:?}");

    let applied: rust_decimal::Decimal =
        sqlx::query_scalar("SELECT prepayment_applied_amount FROM invoices WHERE id = $1")
            .bind(Uuid::parse_str(settlement_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(applied, rust_decimal::Decimal::new(5950, 2));

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{settlement_id}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["status"], "paid");
    assert!(detail["paid_at"].as_str().is_some());
    let allocation_ids = detail["prepayment_allocations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|allocation| allocation["id"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(allocation_ids.len(), 2);
    let mut released = Value::Null;
    for allocation_id in allocation_ids {
        let (status, body) = json_request(
            &app,
            "DELETE",
            &format!("/api/v1/invoices/{settlement_id}/prepayment-allocations/{allocation_id}"),
            &billing,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "release response: {body:?}");
        released = body;
    }
    assert_eq!(released["status"], "sent");
    assert!(released["paid_at"].is_null());
    assert_eq!(released["prepayment_applied_amount"], "0");

    let (status, reapplied) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{settlement_id}/prepayment-allocations"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "advance_invoice_id": advance_id,
            "amount_gross": "59.50"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "reapply response: {reapplied:?}");
    assert_eq!(reapplied["status"], "paid");
    let service_status: String =
        sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(order_line)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(service_status, "invoiced");

    let (status, cancelled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{settlement_id}/status"),
        &billing,
        Some(json!({ "status": "cancelled", "reason": "Neu ausstellen" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "cancel must preserve active prepayments: {cancelled:?}"
    );
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{settlement_id}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail:?}");
    assert_eq!(detail["status"], "paid");
    let allocations = detail["prepayment_allocations"].as_array().unwrap();
    assert_eq!(allocations.len(), 1);
    for allocation in allocations {
        let allocation_id = allocation["id"].as_str().unwrap();
        let (status, released) = json_request(
            &app,
            "DELETE",
            &format!("/api/v1/invoices/{settlement_id}/prepayment-allocations/{allocation_id}"),
            &billing,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{released:?}");
    }
    let (status, cancelled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{settlement_id}/status"),
        &billing,
        Some(json!({ "status": "cancelled", "reason": "Neu ausstellen" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "cancel response: {cancelled:?}");
    let allocation_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1",
    )
    .bind(Uuid::parse_str(advance_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(allocation_count, 0);
    let released_service_status: String =
        sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(order_line)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(released_service_status, "approved");
}

#[tokio::test]
async fn clinic_expense_payer_controls_receivable_liability_and_cash_ledger() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("phase2-expense");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let manager = auth_header_for(manager_id, "patient_manager");

    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");
    let account_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM company_financial_accounts WHERE currency = 'EUR' AND is_default",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let cases = [
        ("PATIENT-PAID", "paid", "patient", true, 100),
        ("AGENCY-PAID", "paid", "agency", true, 200),
        ("DELIVERED-UNPAID", "received", "unpaid", true, 300),
    ];
    let mut ids = Vec::new();
    for (number, status_value, paid_by, delivered, amount) in cases {
        // Approving a supplier invoice or recording it as paid is a finance
        // decision (billing, CEO).
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/orders/{order_id}/external-invoices"),
            &billing,
            Some(json!({
                "external_invoice_number": format!("{tag}-{number}"),
                "amount_net": amount,
                "amount_vat": 0,
                "amount_gross": amount,
                "status": if paid_by == "agency" { "received" } else { status_value },
                "paid_by": if paid_by == "agency" { "unpaid" } else { paid_by },
                "service_delivered": delivered
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "expense response: {body:?}");
        let external_invoice_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
        // A new supplier invoice is in review until approved (QA T5-40).
        if paid_by != "patient" {
            let (status, approved) = json_request(
                &app,
                "POST",
                &format!("/api/v1/external-invoices/{external_invoice_id}/approve"),
                &billing,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "approve: {approved:?}");
        }
        if paid_by == "agency" {
            let (status, payment) = json_request(
                &app,
                "POST",
                &format!("/api/v1/company-provider-liabilities/{external_invoice_id}/settlements"),
                &billing,
                Some(json!({
                    "request_id": Uuid::new_v4(),
                    "financial_account_id": account_id,
                    "amount_gross": amount.to_string(),
                    "paid_on": gmed_server::app_time::today(),
                    "payment_method": "bank_transfer"
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "provider payment: {payment:?}");
        }
        ids.push(external_invoice_id);
    }

    let rows = sqlx::query(
        r#"SELECT paid_by, patient_receivable_gross, provider_liability_gross
           FROM external_invoices
           WHERE id = ANY($1)
           ORDER BY amount_gross"#,
    )
    .bind(&ids)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows[0].get::<rust_decimal::Decimal, _>("patient_receivable_gross"),
        rust_decimal::Decimal::ZERO
    );
    assert_eq!(
        rows[0].get::<rust_decimal::Decimal, _>("provider_liability_gross"),
        rust_decimal::Decimal::ZERO
    );
    assert_eq!(
        rows[1].get::<rust_decimal::Decimal, _>("patient_receivable_gross"),
        rust_decimal::Decimal::new(200, 0)
    );
    assert_eq!(
        rows[1].get::<rust_decimal::Decimal, _>("provider_liability_gross"),
        rust_decimal::Decimal::ZERO
    );
    assert_eq!(
        rows[2].get::<rust_decimal::Decimal, _>("patient_receivable_gross"),
        rust_decimal::Decimal::new(300, 0)
    );
    assert_eq!(
        rows[2].get::<rust_decimal::Decimal, _>("provider_liability_gross"),
        rust_decimal::Decimal::new(300, 0)
    );

    let ledger_total: rust_decimal::Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(amount_gross), 0)
           FROM accounting_entries
           WHERE source_external_invoice_id = ANY($1)
             AND entry_kind = 'external_invoice_payment'"#,
    )
    .bind(&ids)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ledger_total, rust_decimal::Decimal::new(200, 0));
    let ledger_count: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*)
           FROM accounting_entries
           WHERE source_external_invoice_id = ANY($1)
             AND entry_kind = 'external_invoice_payment'"#,
    )
    .bind(&ids)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        ledger_count, 1,
        "only the agency-paid expense enters GMED cash ledger"
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/external-invoices"),
        &manager,
        Some(json!({
            "external_invoice_number": format!("{tag}-INVALID"),
            "amount_gross": 10,
            "status": "received",
            "paid_by": "patient"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let direct_invalid = sqlx::query(
        "UPDATE external_invoices SET status = 'received', paid_by = 'agency' WHERE id = $1",
    )
    .bind(ids[1])
    .execute(&pool)
    .await;
    assert!(direct_invalid.is_err());
}

/// QA D3-07: an order service whose invoice is credited reads "credited", not
/// "paid": the payment state comes from the invoices that still bill the
/// service after credit notes, never from a credited invoice's stored status.
#[tokio::test]
async fn credited_service_lines_are_not_shown_as_billed_or_paid() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("phase2-credited");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let transfer_line = seed_order_line(&pool, order_id, "Flughafentransfer", 1, 180).await;
    let interpreter_line = seed_order_line(&pool, order_id, "Dolmetscherbetreuung", 2, 95).await;
    let manager = auth_header_for(manager_id, "patient_manager");
    let billing = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &manager, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, final_invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing,
        Some(json!({
            "invoice_type": "final",
            "line_items": [
                { "line_index": 0, "quantity": 1 },
                { "line_index": 1, "quantity": 2 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{final_invoice:?}");
    let invoice_id = final_invoice["id"].as_str().unwrap().to_string();
    let (status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released:?}");

    let line_state = |order: &Value, line_id: Uuid| {
        let line_id = line_id.to_string();
        order["leistungen"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"].as_str() == Some(line_id.as_str()))
            .cloned()
            .unwrap()
    };
    let today = gmed_server::app_time::today().to_string();

    // Credit only the transfer line: the transfer is credited, the
    // interpreter hours stay billed and unpaid.
    let (status, credited) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 0 }],
            "reason": "Transfer nicht in Anspruch genommen",
            "issued_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{credited:?}");
    let (status, order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order:?}");
    let transfer = line_state(&order, transfer_line);
    assert_eq!(transfer["billing_status"], "credited", "{transfer:?}");
    assert_eq!(transfer["invoice_references"][0]["line_credited"], true);
    let interpreter = line_state(&order, interpreter_line);
    assert_eq!(
        interpreter["billing_status"], "awaiting_payment",
        "{interpreter:?}"
    );
    assert_eq!(interpreter["invoice_references"][0]["line_credited"], false);

    // Crediting the rest closes the invoice: neither line is billed or paid,
    // although the invoice's balance is 0.
    let (status, credited) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 1 }],
            "reason": "Dolmetscher nicht benötigt",
            "issued_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{credited:?}");
    let (status, order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order:?}");
    for line_id in [transfer_line, interpreter_line] {
        let line = line_state(&order, line_id);
        assert_eq!(line["billing_status"], "credited", "{line:?}");
        assert_eq!(
            line["invoice_references"][0]["invoice_display_status"],
            "credited"
        );
    }
}

fn dec(value: &Value) -> rust_decimal::Decimal {
    match value {
        Value::String(text) => text.parse().unwrap(),
        Value::Number(number) => number.to_string().parse().unwrap(),
        other => panic!("not a decimal: {other}"),
    }
}

async fn pay(app: &axum::Router, bearer: &str, invoice_id: &str, amount: &str) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments"),
        bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": amount,
            "payment_method": "bank_transfer",
            "received_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "payment: {body:?}");
    body
}

async fn release(app: &axum::Router, bearer: &str, invoice_id: &str) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "release: {body:?}");
    body
}

async fn create_prepayment_advance(
    app: &axum::Router,
    bearer: &str,
    quote_id: &str,
    expect: StatusCode,
) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        bearer,
        Some(json!({ "invoice_type": "advance", "advance_basis": "prepayment" })),
    )
    .await;
    assert_eq!(status, expect, "advance: {body:?}");
    body
}

async fn set_prepayment(pool: &PgPool, order_id: Uuid, amount: i64) {
    sqlx::query(
        "UPDATE orders SET prepayment_required = true, prepayment_amount = $2 WHERE id = $1",
    )
    .bind(order_id)
    .bind(rust_decimal::Decimal::from(amount))
    .execute(pool)
    .await
    .unwrap();
}

/// Money QA 2026-11-15 (money-B S1-1, S1-2, S2-2): a raised prepayment is
/// billed as the difference on the same quote, own services are never billed
/// twice, the final invoice deducts per VAT category no more than it bills,
/// and an advance deducted on the issued final is released only by its
/// Storno.
#[tokio::test]
async fn supplementary_advance_bills_the_difference_and_the_final_deducts_per_vat_category() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("phase2-supplement");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_assignment(&pool, patient_id, manager_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_line(&pool, order_id, "Concierge", 1, 100).await;
    let manager = auth_header_for(manager_id, "patient_manager");
    let billing = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &manager, order_id).await;
    let quote_id = quote["id"].as_str().unwrap().to_string();
    // A mixed estimate: own services at 19 % and 0 %, pass-through costs.
    sqlx::query(
        r#"UPDATE quotes
           SET line_items = $2, total_net = 350, total_vat = 19, total_gross = 369
           WHERE id = $1"#,
    )
    .bind(Uuid::parse_str(&quote_id).unwrap())
    .bind(json!([
        {"description": "Concierge", "quantity": "1", "unit_price": "100", "vat_rate": "19",
         "is_cost_passthrough": false, "line_net": "100", "line_vat": "19", "line_gross": "119"},
        {"description": "Organisation", "quantity": "1", "unit_price": "50", "vat_rate": "0",
         "is_cost_passthrough": false, "line_net": "50", "line_vat": "0", "line_gross": "50"},
        {"description": "Klinik", "quantity": "1", "unit_price": "200", "vat_rate": "0",
         "is_cost_passthrough": true, "line_net": "200", "line_vat": "0", "line_gross": "200"}
    ]))
    .execute(&pool)
    .await
    .unwrap();

    set_prepayment(&pool, order_id, 100).await;
    let first = create_prepayment_advance(&app, &billing, &quote_id, StatusCode::CREATED).await;
    assert_eq!(dec(&first["total_gross"]), dec(&json!("100")));
    let first_id = first["id"].as_str().unwrap().to_string();
    // A second advance while the first is a draft is refused.
    create_prepayment_advance(&app, &billing, &quote_id, StatusCode::CONFLICT).await;
    release(&app, &billing, &first_id).await;
    pay(&app, &billing, &first_id, "100").await;

    // Raised to 300: the preview and the advance ask for the 200 missing.
    set_prepayment(&pool, order_id, 300).await;
    let (status, preview) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}/advance-preview"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview:?}");
    assert_eq!(dec(&preview["total_gross"]), dec(&json!("200")));
    let second = create_prepayment_advance(&app, &billing, &quote_id, StatusCode::CREATED).await;
    assert_eq!(dec(&second["total_gross"]), dec(&json!("200")));
    assert_eq!(dec(&preview["total_vat"]), dec(&second["total_vat"]));
    // Own services first, counting what the first advance holds: both
    // advances together bill the 19 % group at most once (119).
    let own_19: rust_decimal::Decimal = [&first, &second]
        .iter()
        .flat_map(|invoice| invoice["line_items"].as_array().unwrap().clone())
        .filter(|line| {
            line["is_cost_passthrough"] == json!(false)
                && dec(&line["vat_rate"]) > rust_decimal::Decimal::ZERO
        })
        .map(|line| dec(&line["line_gross"]))
        .sum();
    assert_eq!(own_19, dec(&json!("119")), "{first:?} {second:?}");
    let second_id = second["id"].as_str().unwrap().to_string();
    release(&app, &billing, &second_id).await;
    pay(&app, &billing, &second_id, "200").await;
    // Billed in full now: no third advance.
    let refused = create_prepayment_advance(&app, &billing, &quote_id, StatusCode::CONFLICT).await;
    assert_eq!(refused["error"], "advance_prepayment_already_billed");

    // The final invoice bills the whole quote and deducts the 300 per VAT
    // category: never more VAT than it bills.
    let (status, final_draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "final: {final_draft:?}");
    let final_id = final_draft["id"].as_str().unwrap().to_string();
    assert_eq!(
        dec(&final_draft["expected_prepayment_gross"]),
        dec(&json!("300"))
    );
    let released = release(&app, &billing, &final_id).await;
    assert_eq!(
        dec(&released["prepayment_applied_amount"]),
        dec(&json!("300"))
    );
    assert_eq!(dec(&released["balance_due"]), dec(&json!("69")));
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT vat_rows FROM invoice_prepayment_allocations WHERE target_invoice_id = $1",
    )
    .bind(Uuid::parse_str(&final_id).unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut deducted_vat = rust_decimal::Decimal::ZERO;
    let mut deducted_19 = rust_decimal::Decimal::ZERO;
    for row in rows
        .iter()
        .flat_map(|rows| rows.as_array().unwrap().clone())
    {
        deducted_vat += dec(&row["vat"]);
        if row["kind"] == "taxed" {
            deducted_19 += dec(&row["gross"]);
        }
    }
    assert_eq!(deducted_vat, dec(&json!("19")));
    assert_eq!(deducted_19, dec(&json!("119")));

    // The deduction is part of the issued final: no release by one click,
    // no Storno of the advance, not even directly in the database.
    let allocation_id = released["prepayment_allocations"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, locked) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/invoices/{final_id}/prepayment-allocations/{allocation_id}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{locked:?}");
    assert_eq!(locked["error"], "prepayment_locked_by_issued_final");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{first_id}/status"),
        &billing,
        Some(json!({ "status": "cancelled", "reason": "Neu ausstellen" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let deleted = sqlx::query("DELETE FROM invoice_prepayment_allocations WHERE id = $1")
        .bind(Uuid::parse_str(&allocation_id).unwrap())
        .execute(&pool)
        .await;
    assert!(deleted.is_err(), "the database refuses it as well");

    // The Storno of the final releases its deductions.
    let (status, cancelled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{final_id}/status"),
        &billing,
        Some(json!({ "status": "cancelled", "reason": "Neu ausstellen" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "storno: {cancelled:?}");
    let left: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM invoice_prepayment_allocations WHERE target_invoice_id = $1",
    )
    .bind(Uuid::parse_str(&final_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left, 0);
}
