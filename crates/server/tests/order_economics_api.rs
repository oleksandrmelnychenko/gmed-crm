use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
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
               patient_id, first_name, last_name, birth_date, gender, created_by
           ) VALUES ($1, 'Order', 'Economics', '1990-01-01', 'diverse', $2)
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_provider(pool: &PgPool, tag: &str, suffix: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, address_country)
           VALUES ($1, 'medical', 'Berlin', 'Germany')
           RETURNING id"#,
    )
    .bind(format!("Clinic {tag} {suffix}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
async fn seed_invoice(
    pool: &PgPool,
    order_id: Uuid,
    patient_id: Uuid,
    created_by: Uuid,
    tag: &str,
    suffix: &str,
    invoice_type: &str,
    status: &str,
    net: Decimal,
    vat: Decimal,
    gross: Decimal,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status,
               total_net, total_vat, total_gross, line_items, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, '[]', $9)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}-{suffix}"))
    .bind(invoice_type)
    .bind(status)
    .bind(net)
    .bind(vat)
    .bind(gross)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn economics_uses_recognized_revenue_cash_journals_and_incurred_partner_cost() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(manager_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let provider_id = seed_provider(&pool, &tag, "A").await;
    let service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, provider_id, status,
               planned_partner_cost_net, planned_partner_cost_vat,
               planned_partner_cost_gross
           ) VALUES ($1, $2, 'Treatment coordination', 1, 100, 'EUR', 19, $3,
                     'approved', 50, 9.50, 59.50)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let _draft = seed_invoice(
        &pool,
        order_id,
        patient_id,
        admin_id,
        &tag,
        "draft",
        "final",
        "draft",
        Decimal::new(500, 0),
        Decimal::new(95, 0),
        Decimal::new(595, 0),
    )
    .await;
    let advance_id = seed_invoice(
        &pool,
        order_id,
        patient_id,
        admin_id,
        &tag,
        "advance",
        "advance",
        "sent",
        Decimal::new(50, 0),
        Decimal::ZERO,
        Decimal::new(50, 0),
    )
    .await;
    let final_id = seed_invoice(
        &pool,
        order_id,
        patient_id,
        admin_id,
        &tag,
        "final",
        "final",
        "sent",
        Decimal::new(100, 0),
        Decimal::new(19, 0),
        Decimal::new(119, 0),
    )
    .await;

    for (invoice_id, amount, suffix) in [
        (advance_id, Decimal::new(50, 0), "advance"),
        (final_id, Decimal::new(20, 0), "final"),
    ] {
        sqlx::query(
            r#"INSERT INTO invoice_payment_transactions (
                   invoice_id, transaction_type, request_id, amount_gross,
                   payment_method, received_on, created_by
               ) VALUES ($1, 'payment', $2, $3, 'bank_transfer', CURRENT_DATE, $4)"#,
        )
        .bind(invoice_id)
        .bind(Uuid::new_v4())
        .bind(amount)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("insert {suffix} payment: {error}"));
    }

    sqlx::query(
        r#"INSERT INTO invoice_credit_note_transactions (
               invoice_id, transaction_type, request_id, document_number, reason,
               amount_net, amount_vat, amount_gross, currency, issued_on, created_by
           ) VALUES ($1, 'credit_note', $2, $3, 'Scope correction',
                     20, 3.80, 23.80, 'EUR', CURRENT_DATE, $4)"#,
    )
    .bind(final_id)
    .bind(Uuid::new_v4())
    .bind(format!("CN-{tag}"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO invoice_credit_note_transactions (
               invoice_id, transaction_type, request_id, document_number, reason,
               amount_net, amount_vat, amount_gross, currency, issued_on, created_by
           ) VALUES ($1, 'credit_note', $2, $3, 'Advance correction',
                     10, 0, 10, 'EUR', CURRENT_DATE, $4)"#,
    )
    .bind(advance_id)
    .bind(Uuid::new_v4())
    .bind(format!("CN-{tag}-advance"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO invoice_refund_transactions (
               invoice_id, transaction_type, request_id, amount_gross,
               payment_method, refunded_on, reason, created_by
           ) VALUES ($1, 'refund', $2, 5, 'bank_transfer', CURRENT_DATE,
                     'Return excess advance', $3)"#,
    )
    .bind(advance_id)
    .bind(Uuid::new_v4())
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, order_leistung_id,
               external_invoice_number, amount_net, amount_vat, amount_gross,
               currency, status, paid_by, service_delivered, created_by
           ) VALUES ($1, $2, $3, $4, $5, 40, 7.60, 47.60,
                     'EUR', 'approved', 'unpaid', true, $6)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(service_id)
    .bind(format!("EXT-{tag}-agency"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, external_invoice_number,
               amount_net, amount_vat, amount_gross, currency, status,
               paid_by, service_delivered, created_by
           ) VALUES ($1, $2, $3, $4, 10, 1.90, 11.90, 'EUR', 'paid',
                     'patient', true, $5)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(format!("EXT-{tag}-patient"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let ceo = auth_header(admin_id, "ceo");
    let (status, economics) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "economics response: {economics:?}");
    assert_eq!(economics["planned"]["revenue_net"], "100");
    assert_eq!(economics["planned"]["partner_cost_net"], "50");
    assert_eq!(economics["actual"]["recognized_revenue_net"], "80");
    assert_eq!(economics["actual"]["recognized_revenue_gross"], "95.2");
    assert_eq!(economics["actual"]["patient_cash_refunded_gross"], "5");
    assert_eq!(economics["actual"]["patient_cash_collected_gross"], "65");
    assert_eq!(economics["actual"]["partner_cost_net"], "40");
    assert_eq!(economics["actual"]["paid_to_partner_gross"], "0");
    assert_eq!(economics["actual"]["unpaid_to_partner_gross"], "47.6");
    assert_eq!(
        economics["actual"]["paid_directly_by_patient_gross"],
        "11.9"
    );
    assert_eq!(economics["actual"]["margin_net"], "40");

    let manager = auth_header(manager_id, "patient_manager");
    let (manager_status, manager_economics) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &manager,
        None,
    )
    .await;
    assert_eq!(manager_status, StatusCode::OK);
    assert_eq!(manager_economics["margin_visible"], false);
    assert!(manager_economics["actual"]["partner_cost_net"].is_null());
    assert!(manager_economics["actual"]["margin_net"].is_null());

    let (summary_status, summary) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/financial-summary?order_id={order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(summary_status, StatusCode::OK, "summary: {summary:?}");
    assert_eq!(summary["revenue_net"], "80");
    assert_eq!(summary["expenses_net"], "40");
    assert_eq!(summary["margin_net"], "40");

    let external_id: Uuid =
        sqlx::query_scalar("SELECT id FROM external_invoices WHERE external_invoice_number = $1")
            .bind(format!("EXT-{tag}-agency"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let account_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM company_financial_accounts WHERE currency = 'EUR' AND is_default LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO external_invoice_provider_payment_transactions (
               external_invoice_id, financial_account_id, transaction_type,
               request_id, amount_gross, currency, paid_on, payment_method, created_by
           ) VALUES ($1, $2, 'payment', $3, 47.60, 'EUR', CURRENT_DATE,
                     'bank_transfer', $4)"#,
    )
    .bind(external_id)
    .bind(account_id)
    .bind(Uuid::new_v4())
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (paid_summary_status, paid_summary) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/financial-summary?order_id={order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(paid_summary_status, StatusCode::OK);
    assert_eq!(paid_summary["expenses_net"], "40");
    assert_eq!(paid_summary["margin_net"], "40");

    sqlx::query(
        "ALTER TABLE external_invoices DROP CONSTRAINT external_invoices_amount_arithmetic",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, external_invoice_number,
               amount_net, amount_vat, amount_gross, currency, status,
               paid_by, service_delivered, created_by
           ) VALUES ($1, $2, $3, $4, 1, 1, 3, 'EUR', 'approved',
                     'unpaid', true, $5)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(format!("EXT-{tag}-legacy-invalid"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (invalid_summary_status, invalid_summary) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/financial-summary?order_id={order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(invalid_summary_status, StatusCode::OK);
    assert_eq!(invalid_summary["economics_valid"], false);
    assert!(invalid_summary["expenses_net"].is_null());
    assert!(invalid_summary["margin_net"].is_null());

    sqlx::query(
        "ALTER TABLE external_invoices DISABLE TRIGGER validate_external_invoice_service_economics_trigger",
    )
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, external_invoice_number,
               amount_net, amount_vat, amount_gross, currency, status,
               paid_by, service_delivered, created_by
           ) VALUES ($1, $2, $3, $4, 10, 2, 12, 'USD', 'approved',
                     'unpaid', true, $5)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(format!("EXT-{tag}-legacy-usd"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, external_invoice_number,
               amount_net, amount_vat, amount_gross, currency, status,
               paid_by, service_delivered, created_by
           ) VALUES ($1, $2, $3, $4, 5, 1, 6, 'USD', 'expected',
                     'unpaid', false, $5)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .bind(format!("EXT-{tag}-legacy-usd-expected"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "ALTER TABLE external_invoices ENABLE TRIGGER validate_external_invoice_service_economics_trigger",
    )
        .execute(&pool)
        .await
        .unwrap();
    let (invalid_economics_status, invalid_economics) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(invalid_economics_status, StatusCode::OK);
    assert_eq!(invalid_economics["economics_valid"], false);
    assert!(invalid_economics["actual"]["partner_cost_net"].is_null());
    assert!(invalid_economics["actual"]["margin_net"].is_null());
    for summary_currency in ["EUR", "USD"] {
        let (status, summary) = json_request(
            &app,
            "GET",
            &format!(
                "/api/v1/patients/{patient_id}/financial-summary?order_id={order_id}&currency={summary_currency}"
            ),
            &ceo,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "currency summary: {summary:?}");
        assert_eq!(summary["economics_valid"], false);
        assert!(summary["expenses_net"].is_null());
        assert!(summary["margin_net"].is_null());
        assert!(summary["issues"]
            .as_array()
            .is_some_and(|issues| issues.contains(&json!("external_invoice_currency_mismatch"))));
    }

    let (pass_through_status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/financial-summary?include_pass_through=false"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(pass_through_status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn planned_cost_is_idempotent_and_service_links_enforce_financial_context() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, currency, created_by)
           VALUES ($1, $2, 'EUR', $3) RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let provider_a = seed_provider(&pool, &tag, "A").await;
    let provider_b = seed_provider(&pool, &tag, "B").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price,
               currency, vat_rate, provider_id
           ) VALUES ($1, $2, 'Clinic service', 1, 100, 'EUR', 19, $3)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_a)
    .fetch_one(&pool)
    .await
    .unwrap();
    let ceo = auth_header(admin_id, "ceo");
    let billing = auth_header(billing_id, "billing");
    let request_id = Uuid::new_v4();
    let cost_payload = json!({
        "request_id": request_id,
        "amount_net": "60.00",
        "amount_vat": "11.40",
        "amount_gross": "71.40",
        "reason": "Updated provider estimate"
    });
    for expected_status in [StatusCode::OK, StatusCode::OK] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/orders/{order_id}/leistungen/{service_id}/planned-cost"),
            &billing,
            Some(cost_payload.clone()),
        )
        .await;
        assert_eq!(status, expected_status, "planned cost response: {body:?}");
    }
    let (drift_status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{service_id}/planned-cost"),
        &ceo,
        Some(json!({
            "request_id": request_id,
            "amount_net": "61.00",
            "amount_vat": "11.59",
            "amount_gross": "72.59",
            "reason": "Updated provider estimate"
        })),
    )
    .await;
    assert_eq!(drift_status, StatusCode::CONFLICT);
    let (oversized_cost_status, oversized_cost_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{service_id}/planned-cost"),
        &billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_net": "10000000000.00",
            "amount_vat": "0.00",
            "amount_gross": "10000000000.00",
            "reason": "Unsupported value"
        })),
    )
    .await;
    assert_eq!(
        oversized_cost_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "oversized cost response: {oversized_cost_body:?}"
    );
    let history_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_leistung_planned_cost_changes WHERE order_leistung_id = $1",
    )
    .bind(service_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(history_count, 1);
    let unjournaled_cost_change = sqlx::query(
        r#"UPDATE order_leistungen
           SET planned_partner_cost_net = 99,
               planned_partner_cost_vat = 18.81,
               planned_partner_cost_gross = 117.81
           WHERE id = $1"#,
    )
    .bind(service_id)
    .execute(&pool)
    .await;
    assert!(unjournaled_cost_change.is_err());

    for (payload, expected) in [
        (
            json!({
                "provider_id": provider_a,
                "order_leistung_id": service_id,
                "external_invoice_number": format!("EXT-{tag}-currency"),
                "amount_net": 10,
                "amount_vat": 1.9,
                "amount_gross": 11.9,
                "currency": "USD",
                "status": "received",
                "paid_by": "unpaid",
                "service_delivered": true
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({
                "provider_id": provider_a,
                "order_leistung_id": service_id,
                "external_invoice_number": format!("EXT-{tag}-amount"),
                "amount_net": 10,
                "amount_vat": 1,
                "amount_gross": 12,
                "currency": "EUR",
                "status": "received",
                "paid_by": "unpaid",
                "service_delivered": true
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({
                "provider_id": provider_b,
                "order_leistung_id": service_id,
                "external_invoice_number": format!("EXT-{tag}-provider"),
                "amount_net": 10,
                "amount_vat": 1.9,
                "amount_gross": 11.9,
                "currency": "EUR",
                "status": "received",
                "paid_by": "unpaid",
                "service_delivered": true
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({
                "provider_id": provider_a,
                "order_leistung_id": service_id,
                "external_invoice_number": format!("EXT-{tag}-oversized"),
                "amount_net": 1e100,
                "amount_vat": 0,
                "amount_gross": 1e100,
                "currency": "EUR",
                "status": "received",
                "paid_by": "unpaid",
                "service_delivered": true
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/orders/{order_id}/external-invoices"),
            &billing,
            Some(payload),
        )
        .await;
        assert_eq!(status, expected, "external invoice guard: {body:?}");
    }

    let mut service_change = pool.begin().await.unwrap();
    sqlx::query("UPDATE order_leistungen SET provider_id = $2 WHERE id = $1")
        .bind(service_id)
        .bind(provider_b)
        .execute(&mut *service_change)
        .await
        .unwrap();
    let racing_create = tokio::spawn({
        let app = app.clone();
        let billing = billing.clone();
        let racing_tag = tag.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/orders/{order_id}/external-invoices"),
                &billing,
                Some(json!({
                    "provider_id": provider_a,
                    "order_leistung_id": service_id,
                    "external_invoice_number": format!("EXT-{racing_tag}-racing-link"),
                    "amount_net": 10,
                    "amount_vat": 1.9,
                    "amount_gross": 11.9,
                    "currency": "EUR",
                    "status": "received",
                    "paid_by": "unpaid",
                    "service_delivered": true
                })),
            )
            .await
        }
    });
    tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
    service_change.commit().await.unwrap();
    let (racing_status, racing_body) = racing_create.await.unwrap();
    assert_eq!(
        racing_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "racing link response: {racing_body:?}"
    );
    sqlx::query("UPDATE order_leistungen SET provider_id = $2 WHERE id = $1")
        .bind(service_id)
        .bind(provider_a)
        .execute(&pool)
        .await
        .unwrap();

    let external_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, order_leistung_id,
               external_invoice_number, amount_net, amount_vat, amount_gross,
               currency, status, paid_by, service_delivered, created_by
           ) VALUES ($1, $2, $3, $4, $5, 10, 1.90, 11.90, 'EUR',
                     'approved', 'unpaid', true, $6)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_a)
    .bind(service_id)
    .bind(format!("EXT-{tag}-valid"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut blocker = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM external_invoices WHERE id = $1 FOR UPDATE")
        .bind(external_id)
        .fetch_one(&mut *blocker)
        .await
        .unwrap();
    let update_path = format!("/api/v1/orders/{order_id}/external-invoices/{external_id}/update");
    let first_update = tokio::spawn({
        let app = app.clone();
        let billing = billing.clone();
        let path = update_path.clone();
        async move {
            json_request(
                &app,
                "POST",
                &path,
                &billing,
                Some(json!({
                    "amount_net": 20,
                    "amount_vat": 3.8,
                    "amount_gross": 23.8
                })),
            )
            .await
        }
    });
    let second_update = tokio::spawn({
        let app = app.clone();
        let billing = billing.clone();
        let path = update_path.clone();
        async move {
            json_request(
                &app,
                "POST",
                &path,
                &billing,
                Some(json!({
                    "amount_net": 30,
                    "amount_vat": 5.7,
                    "amount_gross": 35.7
                })),
            )
            .await
        }
    });
    // Both updates must have read the row and be queued behind the blocker
    // before it lets go; a request that reads only after the first one
    // committed sees the new version and rightly succeeds (CI under load).
    support::wait_until(
        "both external invoice updates wait for the row lock",
        || {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, i64>(
                    "SELECT count(*) FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
                )
                .fetch_one(&pool)
                .await
                .unwrap()
                    >= 2
            }
        },
    )
    .await;
    blocker.commit().await.unwrap();
    let first_status = first_update.await.unwrap().0;
    let second_status = second_update.await.unwrap().0;
    assert!(
        (first_status == StatusCode::OK && second_status == StatusCode::CONFLICT)
            || (first_status == StatusCode::CONFLICT && second_status == StatusCode::OK),
        "concurrent statuses: {first_status}, {second_status}"
    );

    let provider_change = sqlx::query("UPDATE order_leistungen SET provider_id = $2 WHERE id = $1")
        .bind(service_id)
        .bind(provider_b)
        .execute(&pool)
        .await;
    assert!(provider_change.is_err());
    let linked_service: Uuid =
        sqlx::query("SELECT order_leistung_id FROM external_invoices WHERE id = $1")
            .bind(external_id)
            .fetch_one(&pool)
            .await
            .unwrap()
            .try_get("order_leistung_id")
            .unwrap();
    assert_eq!(linked_service, service_id);

    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (
               first_name, last_name, qualification_status,
               converted_patient_id, created_by
           ) VALUES ('Lead', 'Economics', 'converted', $1, $2)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE orders SET source_lead_id = $2 WHERE id = $1")
        .bind(order_id)
        .bind(lead_id)
        .execute(&pool)
        .await
        .unwrap();
    let client_reference = format!("lead-wizard:{lead_id}:service");
    sqlx::query("UPDATE order_leistungen SET client_reference = $2 WHERE id = $1")
        .bind(service_id)
        .bind(&client_reference)
        .execute(&pool)
        .await
        .unwrap();
    let manager_id = seed_user(&pool, &format!("{tag}-sync"), "patient_manager").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(manager_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let manager = auth_header(manager_id, "patient_manager");
    let usd_catalog_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO agency_service_catalog (
               service_key, service_name, unit_label, unit_price, currency,
               vat_rate, is_active, valid_from, created_by
           ) VALUES ($1, 'USD catalog service', 'case', 100, 'USD', 0,
                     true, CURRENT_DATE, $2)
           RETURNING id"#,
    )
    .bind(format!("economics-usd-{tag}"))
    .bind(manager_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (catalog_currency_status, catalog_currency_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &manager,
        Some(json!({
            "agency_service_id": usd_catalog_id,
            "description": "Wrong currency service",
            "quantity": 1,
            "unit_price": 100,
            "vat_rate": 0
        })),
    )
    .await;
    assert_eq!(
        catalog_currency_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "catalog currency response: {catalog_currency_body:?}"
    );
    let usd_order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, currency, created_by)
           VALUES ($1, $2, 'USD', $3) RETURNING id"#,
    )
    .bind(format!("ORD-USD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (usd_service_status, usd_service_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{usd_order_id}/leistungen"),
        &manager,
        Some(json!({
            "description": "Uncatalogued USD service",
            "quantity": 1,
            "unit_price": 100,
            "vat_rate": 0
        })),
    )
    .await;
    assert_eq!(
        usd_service_status,
        StatusCode::CREATED,
        "USD service: {usd_service_body:?}"
    );
    let usd_service_currency: String =
        sqlx::query_scalar("SELECT currency FROM order_leistungen WHERE id = $1")
            .bind(
                usd_service_body["id"]
                    .as_str()
                    .unwrap()
                    .parse::<Uuid>()
                    .unwrap(),
            )
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(usd_service_currency, "USD");
    let (oversized_service_status, oversized_service_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{usd_order_id}/leistungen"),
        &manager,
        Some(json!({
            "description": "Unsupported service amount",
            "quantity": 1e20,
            "unit_price": 1,
            "vat_rate": 0
        })),
    )
    .await;
    assert_eq!(
        oversized_service_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "oversized service response: {oversized_service_body:?}"
    );
    let (sync_status, sync_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/sync-lead-wizard"),
        &manager,
        Some(json!({
            "lead_id": lead_id,
            "client_references": []
        })),
    )
    .await;
    assert_eq!(
        sync_status,
        StatusCode::CONFLICT,
        "sync response: {sync_body:?}"
    );
    let service_still_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM order_leistungen WHERE id = $1)")
            .bind(service_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(service_still_exists);

    sqlx::query(
        "ALTER TABLE order_leistungen DISABLE TRIGGER validate_order_service_currency_trigger",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price,
               currency, vat_rate
           ) VALUES ($1, $2, 'Legacy foreign service', 1, 1000, 'USD', 0)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "ALTER TABLE order_leistungen ENABLE TRIGGER validate_order_service_currency_trigger",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (legacy_service_status, legacy_service_economics) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(legacy_service_status, StatusCode::OK);
    assert_eq!(legacy_service_economics["economics_valid"], false);
    assert_eq!(legacy_service_economics["planned"]["revenue_net"], "100");
    assert!(legacy_service_economics["planned"]["margin_net"].is_null());
    assert!(
        legacy_service_economics["warnings"]
            .as_array()
            .is_some_and(|warnings| warnings.contains(&json!("order_service_currency_mismatch")))
    );
}

#[tokio::test]
async fn billed_service_keeps_its_terms_and_closed_orders_take_no_new_services() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(manager_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let manager = auth_header(manager_id, "patient_manager");
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let path = format!("/api/v1/orders/{order_id}/leistungen");
    let service = |unit_price: f64| {
        json!({
            "description": "Organisation der Behandlung",
            "quantity": 1.0,
            "unit_price": unit_price,
            "client_reference": format!("wizard:{tag}:service:1"),
        })
    };
    let (status, created) = json_request(&app, "POST", &path, &manager, Some(service(250.0))).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let service_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    // A planned line still takes new terms under its client reference.
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(service(260.0))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let price = |pool: PgPool| async move {
        sqlx::query_scalar::<_, Decimal>("SELECT unit_price FROM order_leistungen WHERE id = $1")
            .bind(service_id)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(price(pool.clone()).await, Decimal::from(260));

    // Once billed, the line keeps the terms it was invoiced on.
    sqlx::query("UPDATE order_leistungen SET status = 'invoiced' WHERE id = $1")
        .bind(service_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(service(300.0))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(price(pool.clone()).await, Decimal::from(260));
    // Replaying the same terms stays a harmless replay.
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(service(260.0))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["idempotent_replay"], true, "{body}");

    // A cancelled order takes no new planned work.
    sqlx::query(
        r#"UPDATE orders
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = 'Patient withdrew'
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "description": "Late extra", "quantity": 1.0, "unit_price": 50.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

#[tokio::test]
async fn economics_plan_skips_cancelled_services() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(manager_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let manager = auth_header(manager_id, "patient_manager");
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut service_ids = Vec::new();
    for (description, quantity, unit_price) in [
        ("Kept coordination", Decimal::ONE, Decimal::new(100, 0)),
        (
            "Duplicate coordination",
            Decimal::new(2, 0),
            Decimal::new(50, 0),
        ),
    ] {
        let id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO order_leistungen (
                   order_id, patient_id, description, quantity, unit_price, currency,
                   vat_rate, status
               ) VALUES ($1, $2, $3, $4, $5, 'EUR', 19, 'planned')
               RETURNING id"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .bind(description)
        .bind(quantity)
        .bind(unit_price)
        .fetch_one(&pool)
        .await
        .unwrap();
        service_ids.push(id);
    }
    let cancelled_id = service_ids[1];

    let (cancel_status, cancel_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{cancelled_id}/cancel"),
        &manager,
        Some(json!({ "reason": "Duplicate of the appointment line" })),
    )
    .await;
    assert_eq!(cancel_status, StatusCode::OK, "cancel: {cancel_body:?}");

    let (status, economics) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "economics: {economics:?}");
    assert_eq!(economics["planned"]["revenue_net"], "100");
    assert_eq!(economics["planned"]["revenue_gross"], "119");
    let services = economics["services"].as_array().expect("services");
    let cancelled = services
        .iter()
        .find(|service| service["order_leistung_id"] == json!(cancelled_id))
        .expect("cancelled service row stays listed");
    assert_eq!(cancelled["cancelled"], true);
    assert!(cancelled["planned_revenue_net"].is_null());
    assert!(cancelled["planned_revenue_gross"].is_null());
    let kept = services
        .iter()
        .find(|service| service["order_leistung_id"] == json!(service_ids[0]))
        .expect("kept service row");
    assert_eq!(kept["cancelled"], false);
    assert_eq!(kept["planned_revenue_net"], "100");
}

/// A pass-through line (hotel bought at 7 %) is re-billed at 0 %: the plan
/// counts no VAT for it, so "revenue with VAT" matches the quote and invoice.
#[tokio::test]
async fn economics_plan_bills_pass_through_lines_at_zero_vat() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let ceo_id = seed_user(&pool, &tag, "ceo").await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    for (description, quantity, unit_price, vat_rate, passthrough) in [
        (
            "Interpreter support",
            Decimal::new(25, 1),
            Decimal::new(95, 0),
            19,
            false,
        ),
        (
            "Hotel Musterhof 3 Nächte",
            Decimal::new(3, 0),
            Decimal::new(120, 0),
            7,
            true,
        ),
    ] {
        sqlx::query(
            r#"INSERT INTO order_leistungen (
                   order_id, patient_id, description, quantity, unit_price, currency,
                   vat_rate, is_cost_passthrough, status
               ) VALUES ($1, $2, $3, $4, $5, 'EUR', $6, $7, 'planned')"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .bind(description)
        .bind(quantity)
        .bind(unit_price)
        .bind(Decimal::from(vat_rate))
        .bind(passthrough)
        .execute(&pool)
        .await
        .unwrap();
    }

    let (status, economics) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &auth_header(ceo_id, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "economics: {economics:?}");
    // 237.50 + 45.13 VAT (19 %) and 360 at 0 %.
    assert_eq!(economics["planned"]["revenue_net"], "597.5");
    assert_eq!(economics["planned"]["revenue_vat"], "45.13");
    assert_eq!(economics["planned"]["revenue_gross"], "642.63");
    let hotel = economics["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|service| service["is_cost_passthrough"] == true)
        .expect("pass-through row");
    assert_eq!(hotel["planned_revenue_vat"], "0");
    assert_eq!(hotel["planned_revenue_gross"], "360");
}

/// "Billed to the patient" includes issued advance invoices; once an advance
/// is credited into a settlement invoice it is not counted twice. The unpaid
/// part of an advance is still to be received.
#[tokio::test]
async fn economics_bills_issued_advances_once() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing = auth_header(seed_user(&pool, &tag, "billing").await, "billing");
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // An issued, unpaid 500 EUR advance and a draft advance (not billed yet).
    seed_invoice(
        &pool,
        order_id,
        patient_id,
        admin_id,
        &tag,
        "advance",
        "advance",
        "sent",
        Decimal::new(500, 0),
        Decimal::ZERO,
        Decimal::new(500, 0),
    )
    .await;
    seed_invoice(
        &pool,
        order_id,
        patient_id,
        admin_id,
        &tag,
        "draft-advance",
        "advance",
        "draft",
        Decimal::new(100, 0),
        Decimal::ZERO,
        Decimal::new(100, 0),
    )
    .await;

    let economics = |app: axum::Router, billing: String| async move {
        let (status, economics) = json_request(
            &app,
            "GET",
            &format!("/api/v1/orders/{order_id}/economics"),
            &billing,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "economics: {economics:?}");
        economics
    };
    let first = economics(app.clone(), billing.clone()).await;
    assert_eq!(first["actual"]["recognized_revenue_gross"], "0");
    assert_eq!(first["actual"]["advance_invoiced_gross"], "500");
    assert_eq!(first["actual"]["billed_to_patient_gross"], "500");
    assert_eq!(first["actual"]["patient_outstanding_gross"], "500");

    // A final invoice of 669 that credits 500 of the advance: billed 669 in total.
    let final_id = seed_invoice(
        &pool,
        order_id,
        patient_id,
        admin_id,
        &tag,
        "final",
        "final",
        "sent",
        Decimal::new(55000, 2) + Decimal::new(10000, 2),
        Decimal::new(1900, 2),
        Decimal::new(669, 0),
    )
    .await;
    sqlx::query("UPDATE invoices SET prepayment_applied_amount = 500 WHERE id = $1")
        .bind(final_id)
        .execute(&pool)
        .await
        .unwrap();
    let second = economics(app.clone(), billing.clone()).await;
    assert_eq!(second["actual"]["recognized_revenue_gross"], "669");
    assert_eq!(second["actual"]["prepayment_applied_gross"], "500");
    assert_eq!(second["actual"]["billed_to_patient_gross"], "669");
}

fn economics_service(economics: &Value, service_id: Uuid) -> &Value {
    economics["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|service| service["order_leistung_id"] == json!(service_id))
        .unwrap_or_else(|| panic!("service {service_id} in {economics:?}"))
}

/// QA D-20 (order A-20260928-0005): six services, one of them pass-through
/// ("Voraussichtliche Auslagen"), a paid 1000 EUR advance, an interim invoice
/// (700) and a final invoice (3608.90) the advance is applied to, and a line
/// credit note of 226.10 for the interpreter hours only.
///
/// Every service shows what its own invoice lines billed: the credit note
/// reduces only the interpreter line, the advance changes no line. The
/// pass-through service stays out of the agency margin on both sides.
#[tokio::test]
async fn economics_assigns_line_credits_and_keeps_pass_through_out_of_the_margin() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'followup', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let clinic_id = seed_provider(&pool, &tag, "Charite").await;

    // (description, quantity, unit price, VAT %, pass-through, planned cost, clinic)
    let lines: [(&str, i64, Decimal, i64, bool, Decimal, bool); 6] = [
        (
            "Organisation der Behandlung",
            1,
            Decimal::new(550, 0),
            0,
            false,
            Decimal::ZERO,
            false,
        ),
        (
            "Anpassung",
            1,
            Decimal::new(12605, 2),
            19,
            false,
            Decimal::ZERO,
            false,
        ),
        (
            "Interpreter support",
            10,
            Decimal::new(95, 0),
            19,
            false,
            Decimal::ZERO,
            false,
        ),
        (
            "Airport transfer",
            2,
            Decimal::new(180, 0),
            19,
            false,
            Decimal::ZERO,
            false,
        ),
        (
            "Voraussichtliche Auslagen",
            1,
            Decimal::new(1200, 0),
            0,
            true,
            Decimal::new(1200, 0),
            false,
        ),
        (
            "QA Kardiologischer Check-up",
            1,
            Decimal::new(850, 0),
            0,
            false,
            Decimal::new(600, 0),
            true,
        ),
    ];
    let mut service_ids = Vec::new();
    let mut quote_lines = Vec::new();
    for (description, quantity, unit_price, vat_rate, passthrough, planned_cost, at_clinic) in lines
    {
        let service_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO order_leistungen (
                   order_id, patient_id, description, quantity, unit_price, currency,
                   vat_rate, is_cost_passthrough, provider_id, status,
                   planned_partner_cost_net, planned_partner_cost_vat,
                   planned_partner_cost_gross
               ) VALUES ($1, $2, $3, $4, $5, 'EUR', $6, $7, $8, 'invoiced', $9, 0, $9)
               RETURNING id"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .bind(description)
        .bind(Decimal::new(quantity, 0))
        .bind(unit_price)
        .bind(Decimal::new(vat_rate, 0))
        .bind(passthrough)
        .bind(at_clinic.then_some(clinic_id))
        .bind(planned_cost)
        .fetch_one(&pool)
        .await
        .unwrap();
        service_ids.push(service_id);
        quote_lines.push(json!({
            "description": description,
            "quantity": quantity.to_string(),
            "unit_price": unit_price.to_string(),
            "vat_rate": vat_rate.to_string(),
            "is_cost_passthrough": passthrough,
            "source_order_leistung_id": service_id,
        }));
    }
    let [
        organisation,
        amendment,
        interpreter,
        transfer,
        auslagen,
        kardio,
    ] = <[Uuid; 6]>::try_from(service_ids).unwrap();
    let quote_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO quotes (
               order_id, quote_number, total_net, total_vat, total_gross, status,
               line_items, created_by
           ) VALUES ($1, $2, 4036.05, 272.85, 4308.90, 'accepted', $3, $4)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(format!("KV-{tag}"))
    .bind(Value::Array(quote_lines))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // One settlement invoice per slice of the quote. A line is
    // (quote line, service, quantity, net, VAT, gross, VAT %, pass-through).
    type InvoiceLine<'a> = (
        i32,
        Uuid,
        &'a str,
        i64,
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        bool,
    );
    let issue = |kind: &'static str, suffix: &'static str, lines: Vec<InvoiceLine<'static>>| {
        let pool = pool.clone();
        let tag = tag.clone();
        async move {
            let net: Decimal = lines
                .iter()
                .map(|line| line.4.parse::<Decimal>().unwrap())
                .sum();
            let vat: Decimal = lines
                .iter()
                .map(|line| line.5.parse::<Decimal>().unwrap())
                .sum();
            let items = lines
                .iter()
                .map(|line| {
                    json!({
                        "description": line.2,
                        "quantity": line.3.to_string(),
                        "vat_rate": line.7,
                        "is_cost_passthrough": line.8,
                        "line_net": line.4,
                        "line_vat": line.5,
                        "line_gross": line.6,
                        "quote_line_index": line.0,
                        "source_order_leistung_id": line.1,
                    })
                })
                .collect::<Vec<_>>();
            let invoice_id: Uuid = sqlx::query_scalar(
                r#"INSERT INTO invoices (
                       order_id, patient_id, quote_id, invoice_number, invoice_type, status,
                       total_net, total_vat, total_gross, line_items, created_by
                   ) VALUES ($1, $2, $3, $4, $5, 'sent', $6, $7, $8, $9, $10)
                   RETURNING id"#,
            )
            .bind(order_id)
            .bind(patient_id)
            .bind(quote_id)
            .bind(format!("INV-{tag}-{suffix}"))
            .bind(kind)
            .bind(net)
            .bind(vat)
            .bind(net + vat)
            .bind(Value::Array(items))
            .bind(admin_id)
            .fetch_one(&pool)
            .await
            .unwrap();
            for line in &lines {
                sqlx::query(
                    r#"INSERT INTO invoice_order_line_allocations (
                           invoice_id, quote_id, quote_line_index, order_leistung_id, quantity,
                           description_snapshot, unit_price_net_snapshot, vat_rate_snapshot,
                           amount_net_snapshot, amount_vat_snapshot, amount_gross_snapshot
                       ) VALUES ($1, $2, $3, $4, $5, $6, $7 / $5, $8, $7, $9, $10)"#,
                )
                .bind(invoice_id)
                .bind(quote_id)
                .bind(line.0)
                .bind(line.1)
                .bind(Decimal::new(line.3, 0))
                .bind(line.2)
                .bind(line.4.parse::<Decimal>().unwrap())
                .bind(line.7.parse::<Decimal>().unwrap())
                .bind(line.5.parse::<Decimal>().unwrap())
                .bind(line.6.parse::<Decimal>().unwrap())
                .execute(&pool)
                .await
                .unwrap();
            }
            invoice_id
        }
    };
    let _advance = seed_invoice(
        &pool,
        order_id,
        patient_id,
        admin_id,
        &tag,
        "advance",
        "advance",
        "sent",
        Decimal::new(1000, 0),
        Decimal::ZERO,
        Decimal::new(1000, 0),
    )
    .await;
    let _interim = issue(
        "interim",
        "interim",
        vec![
            (
                0,
                organisation,
                "Organisation der Behandlung",
                1,
                "550",
                "0",
                "550",
                "0",
                false,
            ),
            (
                1,
                amendment,
                "Anpassung",
                1,
                "126.05",
                "23.95",
                "150",
                "19",
                false,
            ),
        ],
    )
    .await;
    let final_id = issue(
        "final",
        "final",
        vec![
            (
                2,
                interpreter,
                "Interpreter support",
                10,
                "950",
                "180.50",
                "1130.50",
                "19",
                false,
            ),
            (
                3,
                transfer,
                "Airport transfer",
                2,
                "360",
                "68.40",
                "428.40",
                "19",
                false,
            ),
            (
                4,
                auslagen,
                "Voraussichtliche Auslagen",
                1,
                "1200",
                "0",
                "1200",
                "0",
                true,
            ),
            (
                5,
                kardio,
                "QA Kardiologischer Check-up",
                1,
                "850",
                "0",
                "850",
                "0",
                false,
            ),
        ],
    )
    .await;
    // The advance is credited into the final invoice (a payment, no revenue).
    sqlx::query("UPDATE invoices SET prepayment_applied_amount = 1000 WHERE id = $1")
        .bind(final_id)
        .execute(&pool)
        .await
        .unwrap();
    // Credit note for the interpreter line (line 0 of the final invoice).
    let credited_lines = json!([{
        "invoice_line_index": 0,
        "description": "Interpreter support",
        "vat_rate": "19",
        "is_cost_passthrough": false,
        "line_net": "190",
        "line_vat": "36.10",
        "line_gross": "226.10",
    }]);
    let credit_note_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoice_credit_note_transactions (
               invoice_id, transaction_type, request_id, document_number, reason,
               amount_net, amount_vat, amount_gross, currency, issued_on, created_by,
               credit_mode, line_items
           ) VALUES ($1, 'credit_note', $2, $3, 'Two interpreter hours not used',
                     190, 36.10, 226.10, 'EUR', CURRENT_DATE, $4, 'lines', $5)
           RETURNING id"#,
    )
    .bind(final_id)
    .bind(Uuid::new_v4())
    .bind(format!("CN-{tag}"))
    .bind(admin_id)
    .bind(&credited_lines)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Supplier costs: the clinic for the check-up and the receipts behind the
    // pass-through line.
    for (service_id, number, net) in [
        (kardio, "CHA", Decimal::new(620, 0)),
        (auslagen, "HOTEL", Decimal::new(1150, 0)),
    ] {
        sqlx::query(
            r#"INSERT INTO external_invoices (
                   order_id, patient_id, provider_id, order_leistung_id,
                   external_invoice_number, amount_net, amount_vat, amount_gross,
                   currency, status, paid_by, service_delivered, created_by
               ) VALUES ($1, $2, $3, $4, $5, $6, 0, $6, 'EUR', 'approved', 'unpaid', true, $7)"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .bind(clinic_id)
        .bind(service_id)
        .bind(format!("{number}-{tag}"))
        .bind(net)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
    }

    let ceo = auth_header(admin_id, "ceo");
    let load = || async {
        let (status, economics) = json_request(
            &app,
            "GET",
            &format!("/api/v1/orders/{order_id}/economics"),
            &ceo,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "economics: {economics:?}");
        economics
    };
    let economics = load().await;

    for (service_id, revenue, margin) in [
        (organisation, "550", json!("550")),
        (amendment, "126.05", json!("126.05")),
        (interpreter, "760", json!("760")),
        (transfer, "360", json!("360")),
        (auslagen, "1200", Value::Null),
        (kardio, "850", json!("230")),
    ] {
        let service = economics_service(&economics, service_id);
        assert_eq!(service["actual_revenue_net"], revenue, "{service:?}");
        assert_eq!(service["margin_net"], margin, "{service:?}");
        assert_eq!(
            service["is_cost_passthrough"],
            service_id == auslagen,
            "{service:?}"
        );
    }
    assert_eq!(
        economics_service(&economics, interpreter)["actual_revenue_gross"],
        "904.4"
    );
    assert_eq!(
        economics_service(&economics, auslagen)["actual_partner_cost_net"],
        "1150"
    );

    let actual = &economics["actual"];
    assert_eq!(actual["recognized_revenue_net"], "3846.05");
    assert_eq!(actual["passthrough_revenue_net"], "1200");
    assert_eq!(actual["agency_revenue_net"], "2646.05");
    assert_eq!(actual["partner_cost_net"], "1770");
    assert_eq!(actual["passthrough_cost_net"], "1150");
    assert_eq!(actual["margin_net"], "2026.05");
    assert_eq!(actual["margin_percent"], "76.57");
    let planned = &economics["planned"];
    assert_eq!(planned["revenue_net"], "4036.05");
    assert_eq!(planned["passthrough_revenue_net"], "1200");
    assert_eq!(planned["partner_cost_net"], "1800");
    assert_eq!(planned["passthrough_cost_net"], "1200");
    assert_eq!(planned["margin_net"], "2236.05");
    assert!(
        !economics["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("unassigned_invoice_revenue")),
        "{economics:?}"
    );

    // Reversing the credit note gives the interpreter line its revenue back.
    sqlx::query(
        r#"INSERT INTO invoice_credit_note_transactions (
               invoice_id, transaction_type, reverses_transaction_id, document_number, reason,
               amount_net, amount_vat, amount_gross, currency, issued_on, created_by,
               credit_mode, line_items
           ) VALUES ($1, 'reversal', $2, $3, 'Credit note issued in error',
                     190, 36.10, 226.10, 'EUR', CURRENT_DATE, $4, 'lines', $5)"#,
    )
    .bind(final_id)
    .bind(credit_note_id)
    .bind(format!("CN-{tag}-R"))
    .bind(admin_id)
    .bind(&credited_lines)
    .execute(&pool)
    .await
    .unwrap();
    let economics = load().await;
    assert_eq!(
        economics_service(&economics, interpreter)["actual_revenue_net"],
        "950"
    );
    assert_eq!(
        economics_service(&economics, transfer)["actual_revenue_net"],
        "360"
    );
    assert_eq!(economics["actual"]["recognized_revenue_net"], "4036.05");
    assert_eq!(economics["actual"]["margin_net"], "2216.05");

    // The patient-side readers see the transit revenue but no margin.
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(manager_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, manager_view) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &auth_header(manager_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{manager_view:?}");
    assert_eq!(manager_view["actual"]["passthrough_revenue_net"], "1200");
    assert!(manager_view["actual"]["passthrough_cost_net"].is_null());
    assert!(manager_view["actual"]["margin_net"].is_null());
}

/// QA D2-07 (owner decision 2026-10-12): the CEO Assistant reads every
/// order's money, debt management, supplier payouts and concierge expenses,
/// also of patients nobody assigned to it, and changes none of them.
#[tokio::test]
async fn the_ceo_assistant_reads_order_money_and_changes_nothing() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let assistant = auth_header(
        seed_user(&pool, &tag, "ceo_assistant").await,
        "ceo_assistant",
    );
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    for path in [
        format!("/api/v1/orders/{order_id}"),
        format!("/api/v1/orders/{order_id}/economics"),
        format!("/api/v1/orders/{order_id}/external-invoices"),
        format!("/api/v1/orders/{order_id}/leistungen"),
        "/api/v1/orders/debt-management".to_string(),
        "/api/v1/concierge-expenses".to_string(),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &assistant, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body:?}");
    }
    let (status, orders) = json_request(&app, "GET", "/api/v1/orders", &assistant, None).await;
    assert_eq!(status, StatusCode::OK, "{orders:?}");
    assert!(
        orders
            .as_array()
            .unwrap()
            .iter()
            .any(|order| order["id"] == order_id.to_string()),
        "the order of an unassigned patient is listed"
    );
    // The payout history is open to the assistant (unknown document: 404,
    // not 403).
    let unknown = Uuid::new_v4();
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/company-provider-liabilities/{unknown}/settlements"),
        &assistant,
        None,
    )
    .await;
    assert_ne!(status, StatusCode::FORBIDDEN, "{body:?}");

    // Writes stay closed.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/debt-management"),
        &assistant,
        Some(json!({ "status": "review_required" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body:?}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/company-provider-liabilities/{unknown}/settlements"),
        &assistant,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "financial_account_id": Uuid::new_v4(),
            "amount_gross": "10",
            "paid_on": "2026-10-12",
            "payment_method": "bank_transfer",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body:?}");
}

/// Basket items (`basket_added_at IS NOT NULL`) are delivered billing actuals,
/// not part of the planned estimate (`order_service_total_gross`, `budget.rs`).
/// `GET /orders/{id}/economics` excludes them from `planned.revenue_*` whenever
/// non-cancelled billable planned services exist, and skips non-billable lines;
/// basket-only orders keep summing their billable basket items.
#[tokio::test]
async fn economics_planned_excludes_basket_actuals_when_planned_services_exist() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (context.app, context.pool, context.admin_id);
    let ceo = auth_header(admin_id, "ceo");
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-EB-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 3 planned services (240 + 360 + 200 = 800 net / 952 gross) + 2 basket
    // actuals (360 + 200 = 560 net / 666.40 gross) + 1 non-billable line.
    sqlx::query(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, patient_billable, status,
               delivered_at, service_date, basket_added_by, basket_added_at
           ) VALUES
               ($1, $2, 'Dolmetscher', 4, 60, 'EUR', 19, false, true, 'planned', NULL, NULL, NULL, NULL),
               ($1, $2, 'Beratung', 1, 360, 'EUR', 19, false, true, 'planned', NULL, NULL, NULL, NULL),
               ($1, $2, 'Organisation', 2, 100, 'EUR', 19, false, true, 'planned', NULL, NULL, NULL, NULL),
               ($1, $2, 'Beratung (Korb)', 1, 360, 'EUR', 19, false, true, 'delivered', now(), CURRENT_DATE, $3, now()),
               ($1, $2, 'Organisation (Korb)', 2, 100, 'EUR', 19, false, true, 'delivered', now(), CURRENT_DATE, $3, now()),
               ($1, $2, 'Intern', 1, 100, 'EUR', 19, false, false, 'delivered', now(), CURRENT_DATE, $3, now())"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, economics) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "economics: {economics:?}");
    assert_eq!(economics["planned"]["revenue_net"], "800");
    assert_eq!(economics["planned"]["revenue_gross"], "952");

    // Basket-only order sums billable basket items and excludes non-billable ones.
    let basket_only_order: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-EBO-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, patient_billable, status,
               delivered_at, service_date, basket_added_by, basket_added_at
           ) VALUES
               ($1, $2, 'Beratung (Korb)', 1, 360, 'EUR', 19, false, true, 'delivered', now(), CURRENT_DATE, $3, now()),
               ($1, $2, 'Intern', 1, 200, 'EUR', 19, false, false, 'delivered', now(), CURRENT_DATE, $3, now())"#,
    )
    .bind(basket_only_order)
    .bind(patient_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, basket_only) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{basket_only_order}/economics"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "basket_only: {basket_only:?}");
    assert_eq!(basket_only["planned"]["revenue_net"], "360");
    assert_eq!(basket_only["planned"]["revenue_gross"], "428.4");
}

/// Owner 2026-12-09 (QA T5-39): a supplier invoice still in review is a cost
/// of the delivered service but nothing GMED owes yet; «Осталось выплатить
/// партнёрам» counts it only once it is approved.
#[tokio::test]
async fn economics_counts_only_approved_supplier_invoices_as_still_to_pay() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (context.app, context.pool, context.admin_id);
    let ceo = auth_header(admin_id, "ceo");
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-REV-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, patient_billable, status
           ) VALUES ($1, $2, 'Diagnostik', 1, 200, 'EUR', 19, false, true, 'planned')
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let external_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, order_leistung_id, external_invoice_number,
               amount_net, amount_vat, amount_gross, currency, status, paid_by,
               service_delivered, created_by
           ) VALUES ($1, $2, $3, $4, 100, 19, 119, 'EUR', 'received', 'unpaid', true, $5)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(service_id)
    .bind(format!("EXT-REV-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let economics_path = format!("/api/v1/orders/{order_id}/economics");
    // «К выплате партнёру» of the invoice on the order page and in the
    // order's supplier invoice list.
    let order_path = format!("/api/v1/orders/{order_id}");
    let list_path = format!("/api/v1/orders/{order_id}/external-invoices");
    let to_partner = |app: axum::Router, ceo: String| {
        let (order_path, list_path) = (order_path.clone(), list_path.clone());
        async move {
            let amount = |value: &Value| match value {
                Value::String(text) => text.parse::<f64>().unwrap(),
                other => other.as_f64().unwrap(),
            };
            let (status, order) = json_request(&app, "GET", &order_path, &ceo, None).await;
            assert_eq!(status, StatusCode::OK, "{order:?}");
            let (status, list) = json_request(&app, "GET", &list_path, &ceo, None).await;
            assert_eq!(status, StatusCode::OK, "{list:?}");
            (
                amount(&order["external_invoices"][0]["provider_liability_gross"]),
                amount(&list[0]["provider_liability_gross"]),
            )
        }
    };

    let (status, in_review) = json_request(&app, "GET", &economics_path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{in_review:?}");
    assert_eq!(in_review["actual"]["partner_cost_net"], "100");
    assert_eq!(in_review["actual"]["unpaid_to_partner_gross"], "0");
    assert_eq!(
        economics_service(&in_review, service_id)["partner_unpaid_gross"],
        "0"
    );
    assert_eq!(to_partner(app.clone(), ceo.clone()).await, (0.0, 0.0));

    let (status, approved) = json_request(
        &app,
        "POST",
        &format!("/api/v1/external-invoices/{external_id}/approve"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved:?}");
    let (status, payable) = json_request(&app, "GET", &economics_path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{payable:?}");
    assert_eq!(payable["actual"]["partner_cost_net"], "100");
    assert_eq!(payable["actual"]["unpaid_to_partner_gross"], "119");
    assert_eq!(
        economics_service(&payable, service_id)["partner_unpaid_gross"],
        "119"
    );
    assert_eq!(to_partner(app.clone(), ceo.clone()).await, (119.0, 119.0));
}
