use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn request_json(app: &axum::Router, path: &str, bearer: &str) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .header("Authorization", bearer)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!(
        "company-position-{tag}-{role}-{}@example.test",
        Uuid::new_v4().simple()
    ))
    .bind(format!("Company position {role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str, suffix: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
               patient_id, first_name, last_name, birth_date, gender, created_by
           ) VALUES ($1, 'Company', $2, '1990-01-01', 'diverse', $3)
           RETURNING id"#,
    )
    .bind(format!("CP-{tag}-{suffix}"))
    .bind(format!("Patient {suffix}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order(
    pool: &PgPool,
    patient_id: Uuid,
    created_by: Uuid,
    tag: &str,
    currency: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (
               order_number, patient_id, phase, status, currency, created_by
           ) VALUES ($1, $2, 'execution', 'active', $3, $4)
           RETURNING id"#,
    )
    .bind(format!("CP-{currency}-{tag}"))
    .bind(patient_id)
    .bind(currency)
    .bind(created_by)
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
    number: &str,
    invoice_type: &str,
    total: i64,
    paid: i64,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status,
               issued_at, due_date, total_net, total_vat, total_gross,
               paid_amount, line_items, portal_visible, created_by
           ) VALUES (
               $1, $2, $3, $4, $5, now(), CURRENT_DATE + 14,
               $6, 0, $6, $7, '[]', true, $8
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(number)
    .bind(invoice_type)
    .bind(if paid >= total {
        "paid"
    } else if paid > 0 {
        "partially_paid"
    } else {
        "sent"
    })
    .bind(total)
    .bind(paid)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn company_position_separates_receivables_payables_expected_costs_and_cash() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let billing_id = seed_user(&ctx.pool, &tag, "billing").await;
    let sales_id = seed_user(&ctx.pool, &tag, "sales").await;
    let patient_a = seed_patient(&ctx.pool, ctx.admin_id, &tag, "A").await;
    let patient_b = seed_patient(&ctx.pool, ctx.admin_id, &tag, "B").await;
    // Keep aggregate assertions independent of the migrated EUR demo ledger.
    let order_id = seed_order(&ctx.pool, patient_a, ctx.admin_id, &tag, "GBP").await;

    let invoice_id = seed_invoice(
        &ctx.pool,
        order_id,
        patient_a,
        ctx.admin_id,
        &format!("FIN-{tag}"),
        "final",
        100,
        20,
    )
    .await;
    let advance_id = seed_invoice(
        &ctx.pool,
        order_id,
        patient_a,
        ctx.admin_id,
        &format!("ADV-{tag}"),
        "advance",
        50,
        50,
    )
    .await;
    sqlx::query(
        r#"INSERT INTO invoice_prepayment_allocations (
               advance_invoice_id, target_invoice_id, amount_gross,
               created_by, request_id
           ) VALUES ($1, $2, 10, $3, $4)"#,
    )
    .bind(advance_id)
    .bind(invoice_id)
    .bind(ctx.admin_id)
    .bind(Uuid::new_v4())
    .execute(&ctx.pool)
    .await
    .unwrap();

    let external_receivable_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, external_invoice_number, invoice_date,
               amount_net, amount_vat, amount_gross, currency, status,
               paid_by, service_delivered, created_by
           ) VALUES (
               $1, $2, $3, CURRENT_DATE, 30, 0, 30, 'GBP', 'paid',
               'agency', true, $4
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_a)
    .bind(format!("EXT-AR-{tag}"))
    .bind(ctx.admin_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO external_invoice_patient_invoice_allocations (
               external_invoice_id, patient_invoice_id, amount_gross,
               created_by, request_id
           ) VALUES ($1, $2, 20, $3, $4)"#,
    )
    .bind(external_receivable_id)
    .bind(invoice_id)
    .bind(ctx.admin_id)
    .bind(Uuid::new_v4())
    .execute(&ctx.pool)
    .await
    .unwrap();

    for (patient_id, direction, amount, suffix) in [
        (patient_a, "debit", 5_i64, "DEBIT"),
        (patient_b, "credit", 12_i64, "CREDIT"),
    ] {
        sqlx::query(
            r#"INSERT INTO patient_balance_adjustments (
                   patient_id, transaction_type, request_id, direction,
                   category, amount, currency, effective_on, reason,
                   created_by
               ) VALUES (
                   $1, 'adjustment', $2, $3, 'correction', $4,
                   'GBP', CURRENT_DATE, $5, $6
               )"#,
        )
        .bind(patient_id)
        .bind(Uuid::new_v4())
        .bind(direction)
        .bind(amount)
        .bind(format!("Company position {suffix} {tag}"))
        .bind(ctx.admin_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    }

    let source_document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, version_root_document_id, patient_id, order_id, auto_name,
               original_filename, mime_type, art, category, uploaded_by
           ) VALUES ($1, $1, $2, $3, 'Supplier original', 'original.pdf',
                     'application/pdf', 'invoice_document', 'finance', $4)"#,
    )
    .bind(source_document_id)
    .bind(patient_a)
    .bind(order_id)
    .bind(ctx.admin_id)
    .execute(&ctx.pool)
    .await
    .unwrap();

    // Only an approved invoice is a debt to the supplier; one still in review
    // is listed apart (owner 2026-12-09, QA T5-39).
    for (number, status, gross) in [
        ("PAYABLE", "approved", 25_i64),
        ("IN-REVIEW", "received", 40_i64),
        ("EXPECTED", "expected", 15_i64),
    ] {
        sqlx::query(
            r#"INSERT INTO external_invoices (
                   order_id, patient_id, external_invoice_number, invoice_date,
                   due_date, amount_net, amount_vat, amount_gross, currency,
                   status, paid_by, service_delivered, created_by, source_document_id
               ) VALUES (
                   $1, $2, $3, CURRENT_DATE, CURRENT_DATE + 7,
                   $4, 0, $4, 'GBP', $5, 'unpaid', false, $6, $7
               )"#,
        )
        .bind(order_id)
        .bind(patient_a)
        .bind(format!("EXT-{number}-{tag}"))
        .bind(gross)
        .bind(status)
        .bind(ctx.admin_id)
        .bind(if number == "PAYABLE" {
            Some(source_document_id)
        } else {
            None
        })
        .execute(&ctx.pool)
        .await
        .unwrap();
    }

    for (entry_kind, direction, category, gross, currency, description) in [
        (
            "invoice_payment",
            "income",
            "service_revenue",
            100_i64,
            "GBP",
            "Company position receipt",
        ),
        (
            "external_invoice_payment",
            "expense",
            "provider_expense",
            40_i64,
            "GBP",
            "Company position provider payment",
        ),
        (
            "invoice_refund",
            "income",
            "service_revenue",
            -10_i64,
            "GBP",
            "Company position refund",
        ),
        (
            "invoice_payment",
            "income",
            "service_revenue",
            999_i64,
            "USD",
            "Currency isolation",
        ),
    ] {
        sqlx::query(
            r#"INSERT INTO accounting_entries (
                   entry_kind, direction, category, order_id, patient_id,
                   entry_date, description, amount_net, amount_vat,
                   amount_gross, currency, created_by
               ) VALUES (
                   $1, $2, $3, $4, $5, CURRENT_DATE, $6,
                   $7, 0, $7, $8, $9
               )"#,
        )
        .bind(entry_kind)
        .bind(direction)
        .bind(category)
        .bind(order_id)
        .bind(patient_a)
        .bind(description)
        .bind(gross)
        .bind(currency)
        .bind(ctx.admin_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    }

    // A credit transfer of 30 from one invoice to another moves no money:
    // its refund and payment legs are neither receipts nor payouts.
    for (entry_kind, gross) in [("invoice_refund", -30_i64), ("invoice_payment", 30_i64)] {
        sqlx::query(
            r#"INSERT INTO accounting_entries (
                   entry_kind, direction, category, order_id, patient_id,
                   entry_date, description, amount_net, amount_vat,
                   amount_gross, currency, metadata, created_by
               ) VALUES (
                   $1, 'income', 'service_revenue', $2, $3, CURRENT_DATE,
                   'Company position credit transfer', $4, 0, $4, 'GBP',
                   '{"payment_method": "credit_transfer"}'::jsonb, $5
               )"#,
        )
        .bind(entry_kind)
        .bind(order_id)
        .bind(patient_a)
        .bind(gross)
        .bind(ctx.admin_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    }

    let billing = auth_header_for(billing_id, "billing");
    let (status, result) = request_json(
        &ctx.app,
        "/api/v1/company-financial-position?currency=GBP&from=2020-01-01&to=2099-12-31",
        &billing,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "position: {result:?}");
    assert_eq!(result["summary"]["patient_receivables_calculated"], "45");
    assert_eq!(result["summary"]["patient_credits"], "12");
    // The 40 in review is neither «Долг поставщикам» nor part of the position.
    assert_eq!(result["summary"]["provider_payables"], "25");
    assert_eq!(result["summary"]["provider_in_review"], "40");
    assert_eq!(result["summary"]["expected_provider_costs"], "15");
    assert_eq!(result["summary"]["calculated_net_position"], "8");
    assert!(result["summary"]["confirmed_net_position"].is_null());
    assert_eq!(result["summary"]["reconciliation_required"], true);
    assert_eq!(result["summary"]["unreconciled_external_receivables"], "10");
    assert_eq!(result["summary"]["cash_inflow"], "100");
    assert_eq!(result["summary"]["cash_outflow"], "50");
    assert_eq!(result["summary"]["net_cash_flow"], "50");
    assert_eq!(result["summary"]["non_cash_offsets"], "30");
    // The paid advance is no open request.
    assert_eq!(result["summary"]["open_advance_requests"], "0");
    assert!(
        result["cash_movements"]
            .as_array()
            .unwrap()
            .iter()
            .all(|movement| movement["description"] != "Company position credit transfer"),
        "credit transfers are not cash movements: {result:?}"
    );
    assert_eq!(result["patient_positions"].as_array().unwrap().len(), 2);
    assert_eq!(result["provider_liabilities"].as_array().unwrap().len(), 4);
    let liabilities = result["provider_liabilities"].as_array().unwrap();
    let settled = liabilities
        .iter()
        .find(|row| row["id"] == external_receivable_id.to_string())
        .unwrap();
    assert_eq!(settled["liability_kind"], "settled");
    assert_eq!(settled["company_paid_gross"], "30");
    assert_eq!(settled["remaining_gross"], "0");
    let payable = liabilities
        .iter()
        .find(|row| row["liability_kind"] == "payable")
        .unwrap();
    assert_eq!(payable["source_document_id"], json!(source_document_id));
    assert_eq!(payable["source_document_name"], "original.pdf");
    assert_eq!(payable["status"], "approved");
    let in_review = liabilities
        .iter()
        .find(|row| row["external_invoice_number"] == format!("EXT-IN-REVIEW-{tag}"))
        .unwrap();
    assert_eq!(in_review["liability_kind"], "in_review");
    assert_eq!(in_review["status"], "received");
    assert_eq!(in_review["remaining_gross"], "40");
    let expected = liabilities
        .iter()
        .find(|row| row["liability_kind"] == "expected")
        .unwrap();
    assert!(expected["source_document_id"].is_null());
    assert!(expected["source_document_name"].is_null());
    assert_eq!(result["provider_positions"].as_array().unwrap().len(), 1);
    let provider_position = &result["provider_positions"][0];
    assert!(provider_position["provider_id"].is_null());
    assert_eq!(provider_position["invoice_total_gross"], "110");
    assert_eq!(provider_position["company_paid_gross"], "30");
    assert_eq!(provider_position["payable_remaining_gross"], "25");
    assert_eq!(provider_position["expected_remaining_gross"], "15");
    assert_eq!(provider_position["in_review_remaining_gross"], "40");
    assert_eq!(provider_position["invoice_count"], 4);
    assert_eq!(provider_position["open_invoice_count"], 1);
    assert_eq!(provider_position["in_review_invoice_count"], 1);
    assert_eq!(provider_position["settled_invoice_count"], 1);
    assert!(
        result["available_currencies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value == "USD")
    );

    sqlx::query("UPDATE documents SET file_deleted_at = now() WHERE id = $1")
        .bind(source_document_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    let (deleted_source_status, deleted_source) = request_json(
        &ctx.app,
        "/api/v1/company-financial-position?currency=GBP",
        &billing,
    )
    .await;
    assert_eq!(deleted_source_status, StatusCode::OK);
    assert!(deleted_source["provider_liabilities"].as_array().unwrap().iter()
        .all(|row| row["source_document_id"].is_null() && row["source_document_name"].is_null()));

    let (outflow_status, outflows) = request_json(
        &ctx.app,
        "/api/v1/company-financial-position?currency=GBP&from=2020-01-01&to=2099-12-31&movement=outflow",
        &billing,
    )
    .await;
    assert_eq!(outflow_status, StatusCode::OK, "outflows: {outflows:?}");
    assert_eq!(outflows["cash_movements"].as_array().unwrap().len(), 2);
    assert!(
        outflows["cash_movements"]
            .as_array()
            .unwrap()
            .iter()
            .all(|movement| movement["movement"] == "outflow")
    );

    let (search_status, search) = request_json(
        &ctx.app,
        "/api/v1/company-financial-position?currency=GBP&from=2020-01-01&to=2099-12-31&search=refund",
        &billing,
    )
    .await;
    assert_eq!(search_status, StatusCode::OK, "search: {search:?}");
    assert_eq!(search["cash_movements"].as_array().unwrap().len(), 1);

    let sales = auth_header_for(sales_id, "sales");
    let (forbidden, _) = request_json(
        &ctx.app,
        "/api/v1/company-financial-position?currency=GBP",
        &sales,
    )
    .await;
    assert_eq!(forbidden, StatusCode::FORBIDDEN);

    for path in [
        "/api/v1/company-financial-position?from=2026-02-02&to=2026-01-01",
        "/api/v1/company-financial-position?currency=EURO",
        "/api/v1/company-financial-position?movement=debit",
    ] {
        let (invalid, _) = request_json(&ctx.app, path, &billing).await;
        assert_eq!(invalid, StatusCode::UNPROCESSABLE_ENTITY, "path: {path}");
    }
}
