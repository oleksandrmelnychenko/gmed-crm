//! Contract budget of an order (owner decision 2026-11-17): the signed sum of
//! GMED's own services against what is planned and invoiced. Pass-through
//! costs never count, cancelled services drop out, approved amendments and
//! follow-up quotes add to the contract. Synthetic data only.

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

async fn get_budget(app: &axum::Router, order_id: Uuid, bearer: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/orders/{order_id}/budget"))
        .header("Authorization", bearer)
        .body(Body::empty())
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

fn money(value: &Value) -> Decimal {
    value
        .as_str()
        .unwrap_or_else(|| panic!("money string expected, got {value:?}"))
        .parse()
        .unwrap()
}

async fn seed_order(pool: &PgPool, admin_id: Uuid, tag: &str) -> (Uuid, Uuid) {
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Anna', 'Muster', '1990-01-01', 'diverse', $2)
           RETURNING id"#,
    )
    .bind(format!("PT-B-{tag}"))
    .bind(admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-B-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (order_id, patient_id)
}

#[allow(clippy::too_many_arguments)]
async fn seed_line(
    pool: &PgPool,
    order_id: Uuid,
    patient_id: Uuid,
    description: &str,
    quantity: i64,
    unit_price: i64,
    vat_rate: i64,
    passthrough: bool,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, status
           ) VALUES ($1, $2, $3, $4, $5, 'EUR', $6, $7, 'planned')
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(description)
    .bind(Decimal::from(quantity))
    .bind(Decimal::from(unit_price))
    .bind(Decimal::from(vat_rate))
    .bind(passthrough)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The client signs the order as it is now (as the signature effect does).
async fn sign_order(pool: &PgPool, order_id: Uuid, signed_at_sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE orders
           SET signed_patient = true,
               client_signed_terms = order_client_terms(id)
                   || jsonb_build_object('signed_at', {signed_at_sql})
           WHERE id = $1"#
    )))
    .bind(order_id)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn budget_counts_own_services_against_the_signed_contract() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (context.app, context.pool, context.admin_id);
    let ceo = auth_header(admin_id, "ceo");
    let tag = Uuid::new_v4().simple().to_string();
    let (order_id, patient_id) = seed_order(&pool, admin_id, &tag).await;

    // 1.000 + 19 % own service, 500 pass-through clinic cost.
    let own = seed_line(
        &pool,
        order_id,
        patient_id,
        "Organisation",
        1,
        1000,
        19,
        false,
    )
    .await;
    seed_line(&pool, order_id, patient_id, "Klinik", 1, 500, 0, true).await;

    // Not signed yet: no contract sum, the plan counts own services only.
    let (status, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{budget:?}");
    assert_eq!(budget["contract"], Value::Null);
    assert_eq!(budget["contract_own_services_gross"], Value::Null);
    assert_eq!(budget["remaining_gross"], Value::Null);
    assert_eq!(
        money(&budget["planned_own_services_gross"]),
        Decimal::from(1190)
    );
    assert_eq!(
        money(&budget["planned_own_services_net"]),
        Decimal::from(1000)
    );

    sign_order(&pool, order_id, "to_jsonb(now() - interval '2 hours')").await;
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(budget["contract"]["source"], "order_signature");
    assert!(
        budget["contract"]["signed_at"].is_string(),
        "signed_at parsed: {budget:?}"
    );
    assert_eq!(
        money(&budget["contract_own_services_gross"]),
        Decimal::from(1190)
    );

    // A planned medical visit beyond the order's treatment-organisation units
    // counts with the fee its completion adds, as the planning grid projected
    // it before it was created (QA 2026-11-30 D-4).
    let visit: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (patient_id, order_id, appointment_type, title, date,
                                     status, created_by)
           VALUES ($1, $2, 'medical', 'Kontrolle', CURRENT_DATE + 7, 'planned', $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (_, with_visit) = get_budget(&app, order_id, &ceo).await;
    let visit_fee = if with_visit["visit_fee_gross"].is_null() {
        Decimal::ZERO
    } else {
        money(&with_visit["visit_fee_gross"])
    };
    assert!(visit_fee > Decimal::ZERO, "{with_visit:?}");
    assert_eq!(with_visit["planned_parts"]["pending_visits_uncovered"], 1);
    assert_eq!(
        money(&with_visit["planned_parts"]["pending_visits_fee_gross"]),
        visit_fee
    );
    assert_eq!(
        money(&with_visit["planned_own_services_gross"]),
        Decimal::from(1190) + visit_fee
    );
    assert_eq!(
        money(&with_visit["remaining_gross"]),
        Decimal::ZERO - visit_fee
    );
    assert_eq!(with_visit["free_visit_units"], 0);

    // A visit with a line of its own delivers that line and adds no fee:
    // counted once, as its line.
    let own_line = seed_line(
        &pool,
        order_id,
        patient_id,
        "Kardiologie",
        1,
        200,
        19,
        false,
    )
    .await;
    sqlx::query("UPDATE order_leistungen SET source_medical_appointment_id = $2 WHERE id = $1")
        .bind(own_line)
        .bind(visit)
        .execute(&pool)
        .await
        .unwrap();
    let (_, with_own_line) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        with_own_line["planned_parts"]["pending_visits_uncovered"], 0,
        "{with_own_line:?}"
    );
    assert_eq!(
        money(&with_own_line["planned_own_services_gross"]),
        Decimal::from(1190 + 238)
    );
    sqlx::query("UPDATE order_leistungen SET status = 'cancelled' WHERE id = $1")
        .bind(own_line)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE appointments SET status = 'cancelled' WHERE id = $1")
        .bind(visit)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        money(&budget["contract_own_services_net"]),
        Decimal::from(1000)
    );
    assert_eq!(money(&budget["remaining_gross"]), Decimal::ZERO);
    assert_eq!(budget["over_by_gross"], Value::Null);

    // Staff add another own service and more pass-through cost after signing:
    // only the own service runs over the contract.
    let extra = seed_line(
        &pool,
        order_id,
        patient_id,
        "Dolmetscher",
        2,
        100,
        19,
        false,
    )
    .await;
    seed_line(&pool, order_id, patient_id, "Labor", 1, 300, 0, true).await;
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        money(&budget["planned_own_services_gross"]),
        Decimal::from(1428)
    );
    assert_eq!(money(&budget["remaining_gross"]), Decimal::from(-238));
    assert_eq!(money(&budget["over_by_gross"]), Decimal::from(238));
    assert_eq!(money(&budget["over_by_net"]), Decimal::from(200));

    // Cancelling the extra service brings the plan back to the contract.
    sqlx::query("UPDATE order_leistungen SET status = 'cancelled' WHERE id = $1")
        .bind(extra)
        .execute(&pool)
        .await
        .unwrap();
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        money(&budget["planned_own_services_gross"]),
        Decimal::from(1190)
    );
    assert_eq!(budget["over_by_gross"], Value::Null);

    // An approved amendment (agreed with the patient) raises the contract by
    // its own-service line; a pass-through amendment does not.
    let amendment: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_amendments (
               order_id, delta_amount, agreed_note, requested_by, status,
               decided_by, decided_at, vat_treatment, vat_rate
           ) VALUES ($1, 119, 'Extra hour', $2, 'approved', $2, now(), 'standard_vat', 19)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, status, source_order_amendment_id
           ) VALUES ($1, $2, 'Anpassung', 1, 100, 'EUR', 19, false, 'approved', $3)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(amendment)
    .execute(&pool)
    .await
    .unwrap();
    let passthrough_amendment: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_amendments (
               order_id, delta_amount, agreed_note, requested_by, status,
               decided_by, decided_at, vat_treatment, vat_rate, is_cost_passthrough
           ) VALUES ($1, 400, 'Clinic invoice higher', $2, 'approved', $2, now(),
                     'cost_passthrough', 0, true)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, status, source_order_amendment_id
           ) VALUES ($1, $2, 'Anpassung Klinik', 1, 400, 'EUR', 0, true, 'approved', $3)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(passthrough_amendment)
    .execute(&pool)
    .await
    .unwrap();
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        money(&budget["contract_own_services_gross"]),
        Decimal::from(1309)
    );
    assert_eq!(budget["contract"]["amendments"], 1);
    assert_eq!(
        money(&budget["planned_own_services_gross"]),
        Decimal::from(1309)
    );
    assert_eq!(money(&budget["remaining_gross"]), Decimal::ZERO);

    // A follow-up quote accepted later adds its lines to the contract; lines
    // signed before stay.
    let follow_up = seed_line(&pool, order_id, patient_id, "Transfer", 1, 200, 19, false).await;
    sqlx::query(
        r#"INSERT INTO quotes (order_id, quote_number, total_net, total_vat, total_gross,
                               status, line_items, created_by)
           VALUES ($1, $2, 200, 38, 238, 'accepted', $3, $4)"#,
    )
    .bind(order_id)
    .bind(format!("KV-B-{tag}"))
    .bind(json!([{
        "description": "Transfer", "quantity": "1", "unit_price": "200", "vat_rate": "19",
        "is_cost_passthrough": false, "line_net": "200", "line_vat": "38", "line_gross": "238",
        "source_order_leistung_id": follow_up,
    }]))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(budget["contract"]["source"], "quote");
    assert_eq!(budget["contract"]["quote_number"], format!("KV-B-{tag}"));
    assert_eq!(
        money(&budget["contract_own_services_gross"]),
        Decimal::from(1547)
    );
    assert_eq!(
        money(&budget["planned_own_services_gross"]),
        Decimal::from(1547)
    );

    // Concierge sale prices are own services (VAT of the default profile).
    sqlx::query(
        r#"INSERT INTO concierge_services (
               patient_id, order_id, service_kind, title, status, billing_status,
               currency, quantity, unit_price, starts_at, completed_at, created_by
           ) VALUES ($1, $2, 'transfer', 'Airport', 'completed', 'ready',
                     'EUR', 1, 100, now(), now(), $3),
                    ($1, $2, 'transfer', 'Waived', 'completed', 'waived',
                     'EUR', 1, 900, now(), now(), $3)"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    let concierge_rate = money(&budget["concierge_vat_rate"]);
    let concierge_gross =
        Decimal::from(100) + gmed_server::money::vat_amount(Decimal::from(100), concierge_rate);
    assert_eq!(
        money(&budget["planned_parts"]["concierge_gross"]),
        concierge_gross
    );
    assert_eq!(
        money(&budget["planned_own_services_gross"]),
        Decimal::from(1547) + concierge_gross
    );
    assert_eq!(money(&budget["over_by_gross"]), concierge_gross);

    // Issued invoices: own lines count, pass-through and re-billed lines and
    // advances do not; drafts do not.
    for (number, invoice_type, status, totals, lines) in [
        (
            "final",
            "interim",
            "sent",
            (1550, 190, 1740),
            json!([
                {"description": "Organisation", "line_net": "1000", "line_vat": "190",
                 "line_gross": "1190", "is_cost_passthrough": false,
                 "source_order_leistung_id": own},
                {"description": "Klinik", "line_net": "500", "line_vat": "0",
                 "line_gross": "500", "is_cost_passthrough": true},
                {"description": "Beleg", "line_net": "50", "line_vat": "0",
                 "line_gross": "50", "source": "external_invoice"},
            ]),
        ),
        (
            "advance",
            "advance",
            "sent",
            (300, 0, 300),
            json!([{"description": "Anzahlung", "line_net": "300", "line_gross": "300"}]),
        ),
        (
            "draft",
            "final",
            "draft",
            (100, 19, 119),
            json!([{"description": "Entwurf", "line_net": "100", "line_gross": "119"}]),
        ),
    ] {
        sqlx::query(
            r#"INSERT INTO invoices (
                   order_id, patient_id, invoice_number, invoice_type, status,
                   total_net, total_vat, total_gross, line_items, created_by
               ) VALUES ($1, $2, $3, $4, $5, $8, $9, $10, $6, $7)"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .bind(format!("INV-B-{tag}-{number}"))
        .bind(invoice_type)
        .bind(status)
        .bind(lines)
        .bind(admin_id)
        .bind(Decimal::from(totals.0))
        .bind(Decimal::from(totals.1))
        .bind(Decimal::from(totals.2))
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("insert {number} invoice: {error}"));
    }
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        money(&budget["invoiced_own_services_gross"]),
        Decimal::from(1190)
    );
    assert_eq!(
        money(&budget["invoiced_own_services_net"]),
        Decimal::from(1000)
    );
    assert_eq!(
        money(&budget["invoiced_own_services_advance_gross"]),
        Decimal::ZERO
    );

    // The advance is paid and the interim it covers is still open: that money
    // is billed once, with the interim (owner 2026-11-28: the budget read
    // 1.490 and «Превышение»).
    sqlx::query(
        "UPDATE invoices SET paid_amount = 300, status = 'paid'
         WHERE order_id = $1 AND invoice_type = 'advance'",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        money(&budget["invoiced_own_services_gross"]),
        Decimal::from(1190),
        "{budget}"
    );
    assert_eq!(
        money(&budget["invoiced_own_services_net"]),
        Decimal::from(1000)
    );
    assert_eq!(
        money(&budget["invoiced_own_services_advance_gross"]),
        Decimal::ZERO
    );

    // The interim is paid in cash instead: the advance money is still held
    // for the next invoice and counts beside it.
    sqlx::query(
        "UPDATE invoices SET paid_amount = 1740, status = 'paid'
         WHERE order_id = $1 AND invoice_type = 'interim'",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        money(&budget["invoiced_own_services_gross"]),
        Decimal::from(1490),
        "{budget}"
    );
    assert_eq!(
        money(&budget["invoiced_own_services_advance_gross"]),
        Decimal::from(300)
    );
}

/// QA verify2 D-F1/O1: a legacy (seed) quote whose lines name no order line
/// and carry no VAT rate or line amounts. A client-signature snapshot older
/// than the quote must not count the contract twice, and the quote API
/// states the line amounts an invoice bills it with.
#[tokio::test]
async fn a_legacy_quote_after_a_signed_snapshot_counts_the_contract_once() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (context.app, context.pool, context.admin_id);
    let ceo = auth_header(admin_id, "ceo");
    let tag = Uuid::new_v4().simple().to_string();
    let (order_id, patient_id) = seed_order(&pool, admin_id, &tag).await;
    seed_line(
        &pool,
        order_id,
        patient_id,
        "Treatment package",
        1,
        1000,
        0,
        false,
    )
    .await;
    // The snapshot was written at a staff change, dated the older signature.
    sign_order(&pool, order_id, "to_jsonb(now() - interval '1 hour')").await;
    let quote_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO quotes (order_id, quote_number, total_net, total_vat, total_gross,
                               status, line_items, created_by)
           VALUES ($1, $2, 1000, 0, 1000, 'accepted', $3, $4)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(format!("QU-L-{tag}"))
    .bind(json!([{
        "description": "Treatment package", "quantity": 1,
        "unit_price": "1000.00", "total_gross": "1000.00"
    }]))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{budget}");
    assert_eq!(
        money(&budget["contract_own_services_gross"]),
        Decimal::from(1000),
        "{budget}"
    );

    let request = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/quotes/{quote_id}"))
        .header("Authorization", &ceo)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let quote: Value = serde_json::from_slice(&bytes).unwrap();
    let line = &quote["line_items"][0];
    assert_eq!(line["vat_rate"], "0", "{quote}");
    assert_eq!(money(&line["line_net"]), Decimal::from(1000), "{quote}");
    assert_eq!(money(&line["line_vat"]), Decimal::ZERO, "{quote}");
    assert_eq!(money(&line["line_gross"]), Decimal::from(1000), "{quote}");
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $2)
           RETURNING id"#,
    )
    .bind(format!("{tag}-{role}@example.com"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assign(pool: &PgPool, patient_id: Uuid, user_id: Uuid, admin_id: Uuid) {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(admin_id)
    .execute(pool)
    .await
    .unwrap();
}

/// Owner decision 2026-11-17: the concierge reads the order's budget totals
/// on the concierge service form — contract sum, planned, remaining and
/// over-by — and nothing else of the order's money. The interpreter team lead
/// and interpreters stay out.
#[tokio::test]
async fn concierge_reads_budget_totals_only() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (context.app, context.pool, context.admin_id);
    let tag = Uuid::new_v4().simple().to_string();
    let (order_id, patient_id) = seed_order(&pool, admin_id, &tag).await;
    seed_line(
        &pool,
        order_id,
        patient_id,
        "Organisation",
        1,
        1000,
        19,
        false,
    )
    .await;
    sign_order(&pool, order_id, "to_jsonb(now() - interval '2 hours')").await;
    seed_line(&pool, order_id, patient_id, "Transfer", 1, 100, 19, false).await;
    seed_line(&pool, order_id, patient_id, "Klinik", 1, 500, 0, true).await;

    let concierge = seed_user(&pool, &tag, "concierge").await;
    let concierge_bearer = auth_header(concierge, "concierge");
    // Without access to the patient: nothing.
    let (status, _) = get_budget(&app, order_id, &concierge_bearer).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    assign(&pool, patient_id, concierge, admin_id).await;
    let (status, totals) = get_budget(&app, order_id, &concierge_bearer).await;
    assert_eq!(status, StatusCode::OK, "{totals:?}");
    let mut keys = totals
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    keys.sort();
    let mut expected = vec![
        "concierge_vat_rate",
        "contract_own_services_gross",
        "contract_own_services_net",
        "currency",
        "order_id",
        "over_by_gross",
        "over_by_net",
        "planned_own_services_gross",
        "planned_own_services_net",
        "remaining_gross",
        "remaining_net",
    ];
    expected.sort();
    assert_eq!(keys, expected, "{totals:?}");
    // No contract details, invoiced amounts, visit fees or plan parts.
    for absent in [
        "contract",
        "invoiced_own_services_gross",
        "planned_parts",
        "visit_fee_gross",
        "free_visit_units",
    ] {
        assert!(totals.get(absent).is_none(), "{absent}: {totals:?}");
    }
    assert_eq!(
        money(&totals["contract_own_services_gross"]),
        Decimal::from(1190)
    );
    assert_eq!(
        money(&totals["planned_own_services_gross"]),
        Decimal::from(1309)
    );
    assert_eq!(money(&totals["remaining_gross"]), Decimal::from(-119));
    assert_eq!(money(&totals["over_by_gross"]), Decimal::from(119));

    // The figures are the full view's.
    let (_, full) = get_budget(&app, order_id, &auth_header(admin_id, "ceo")).await;
    for key in expected {
        assert_eq!(totals[key], full[key], "{key}");
    }
    assert!(full.get("invoiced_own_services_gross").is_some());

    for role in ["teamlead_interpreter", "interpreter"] {
        let user = seed_user(&pool, &tag, role).await;
        assign(&pool, patient_id, user, admin_id).await;
        let (status, body) = get_budget(&app, order_id, &auth_header(user, role)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}: {body:?}");
    }
}

/// Basket items (`basket_added_at IS NOT NULL`) are delivered billing actuals,
/// not part of the planned estimate (`order_service_total_gross`,
/// `contracts.rs`). Recording actuals in the basket beside planned estimate
/// lines must neither double-count `planned_own_services_*` / trigger a false
/// overrun nor double-count `treatment_organization` `free_visit_units`.
/// Orders holding only basket items (or whose planned lines were cancelled)
/// keep summing billable own-service basket items.
#[tokio::test]
async fn basket_actuals_do_not_double_count_planned_budget_or_visit_units() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (context.app, context.pool, context.admin_id);
    let ceo = auth_header(admin_id, "ceo");
    let tag = Uuid::new_v4().simple().to_string();
    let (order_id, patient_id) = seed_order(&pool, admin_id, &tag).await;

    let treatment_org_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM agency_service_catalog
         WHERE service_key = 'treatment_organization' AND is_active = true
         ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();

    // Planned estimate services totaling 800 net / 952 gross (exact A-20261117-0012 case).
    let planned_interp = seed_line(
        &pool,
        order_id,
        patient_id,
        "Dolmetscher-/ Betreuungsleistungen",
        4,
        60,
        19,
        false,
    )
    .await;
    let planned_consult = seed_line(
        &pool,
        order_id,
        patient_id,
        "Beratungsleistungen",
        1,
        360,
        19,
        false,
    )
    .await;
    let planned_org: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, agency_service_id, description, quantity, unit_price,
               currency, vat_rate, is_cost_passthrough, status
           ) VALUES ($1, $2, $3, 'Organisation der Behandlung', 2, 100, 'EUR', 19, false, 'planned')
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(treatment_org_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Accepted quote matching the 3 planned estimate services (952.00 EUR gross).
    sqlx::query(
        r#"INSERT INTO quotes (order_id, quote_number, total_net, total_vat, total_gross,
                               status, line_items, created_by)
           VALUES ($1, $2, 800, 152, 952, 'accepted', $3, $4)"#,
    )
    .bind(order_id)
    .bind(format!("KV-BA-{tag}"))
    .bind(json!([
        {
            "description": "Dolmetscher-/ Betreuungsleistungen",
            "quantity": "4", "unit_price": "60", "vat_rate": "19",
            "is_cost_passthrough": false, "line_net": "240", "line_vat": "45.60", "line_gross": "285.60",
            "source_order_leistung_id": planned_interp,
        },
        {
            "description": "Beratungsleistungen",
            "quantity": "1", "unit_price": "360", "vat_rate": "19",
            "is_cost_passthrough": false, "line_net": "360", "line_vat": "68.40", "line_gross": "428.40",
            "source_order_leistung_id": planned_consult,
        },
        {
            "description": "Organisation der Behandlung",
            "quantity": "2", "unit_price": "100", "vat_rate": "19",
            "is_cost_passthrough": false, "line_net": "200", "line_vat": "38.00", "line_gross": "238.00",
            "source_order_leistung_id": planned_org,
        },
    ]))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    // Add 2 delivered basket actuals (428.40 + 238.00 = 666.40 EUR gross) beside planned lines.
    sqlx::query(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, agency_service_id, description, quantity, unit_price,
               currency, vat_rate, is_cost_passthrough, status, delivered_at, service_date,
               basket_added_by, basket_added_at
           ) VALUES
               ($1, $2, NULL, 'Beratungsleistungen', 1, 360, 'EUR', 19, false,
                'delivered', now(), CURRENT_DATE, $4, now()),
               ($1, $2, $3, 'Organisation der Behandlung', 2, 100, 'EUR', 19, false,
                'delivered', now(), CURRENT_DATE, $4, now())"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(treatment_org_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{budget:?}");
    assert_eq!(
        money(&budget["contract_own_services_gross"]),
        Decimal::from(952),
        "{budget:?}"
    );
    assert_eq!(
        money(&budget["planned_own_services_net"]),
        Decimal::from(800),
        "{budget:?}"
    );
    assert_eq!(
        money(&budget["planned_own_services_gross"]),
        Decimal::from(952),
        "{budget:?}"
    );
    assert_eq!(
        money(&budget["remaining_gross"]),
        Decimal::ZERO,
        "{budget:?}"
    );
    assert_eq!(budget["over_by_gross"], Value::Null, "{budget:?}");
    if treatment_org_id.is_some() {
        assert_eq!(budget["free_visit_units"], 2, "{budget:?}");
    }

    // Cancelling all planned estimate services leaves only basket items, which
    // now supply the planned budget and free visit units.
    sqlx::query("UPDATE order_leistungen SET status = 'cancelled' WHERE id = ANY($1)")
        .bind(vec![planned_interp, planned_consult, planned_org])
        .execute(&pool)
        .await
        .unwrap();
    let (status, after_cancel) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{after_cancel:?}");
    assert_eq!(
        money(&after_cancel["planned_own_services_net"]),
        Decimal::from(560),
        "{after_cancel:?}"
    );
    assert_eq!(
        money(&after_cancel["planned_own_services_gross"]),
        Decimal::new(66640, 2),
        "{after_cancel:?}"
    );
    if treatment_org_id.is_some() {
        assert_eq!(after_cancel["free_visit_units"], 2, "{after_cancel:?}");
    }

    // A basket-only order (no planned estimate services) counts billable
    // own-service basket items and skips pass-through and non-billable ones.
    let (basket_only_order, basket_only_patient) =
        seed_order(&pool, admin_id, &format!("bo-{tag}")).await;
    sqlx::query(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price,
               currency, vat_rate, is_cost_passthrough, patient_billable,
               status, delivered_at, service_date, basket_added_by, basket_added_at
           ) VALUES
               ($1, $2, 'Beratungsleistungen', 1, 360, 'EUR', 19, false, true,
                'delivered', now(), CURRENT_DATE, $3, now()),
               ($1, $2, 'Intern', 1, 200, 'EUR', 19, false, false,
                'delivered', now(), CURRENT_DATE, $3, now()),
               ($1, $2, 'Kostenübernahme: Klinik', 1, 500, 'EUR', 0, true, true,
                'delivered', now(), CURRENT_DATE, $3, now())"#,
    )
    .bind(basket_only_order)
    .bind(basket_only_patient)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, basket_only) = get_budget(&app, basket_only_order, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{basket_only:?}");
    assert_eq!(
        money(&basket_only["planned_own_services_net"]),
        Decimal::from(360),
        "{basket_only:?}"
    );
    assert_eq!(
        money(&basket_only["planned_own_services_gross"]),
        Decimal::new(42840, 2),
        "{basket_only:?}"
    );
}

async fn send_json(
    app: &axum::Router,
    method: &str,
    uri: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("Authorization", bearer);
    let payload = if let Some(body) = body {
        builder = builder.header("Content-Type", "application/json");
        Body::from(body.to_string())
    } else {
        Body::empty()
    };
    let request = builder.body(payload).unwrap();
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

/// Partial, multi-date, close-remainder, and excess service delivery on
/// `POST /orders/{id}/leistungen/{lid}/deliver`, plus unbilled basket deletion
/// syncing `basket`, `order_service_total_gross`, `budget`, `economics`, and
/// `pipeline`.
#[tokio::test]
async fn partial_excess_multi_date_delivery_and_basket_delete_keep_totals_consistent() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (context.app, context.pool, context.admin_id);
    let ceo = auth_header(admin_id, "ceo");
    let tag = Uuid::new_v4().simple().to_string();
    let (order_id, patient_id) = seed_order(&pool, admin_id, &tag).await;

    let today = chrono::Utc::now().date_naive();
    let d1 = (today - chrono::Duration::days(5)).to_string();
    let d2 = (today - chrono::Duration::days(3)).to_string();
    let d3 = (today - chrono::Duration::days(1)).to_string();

    // Planned line: 9 units × 100 EUR + 19% VAT = 1071 EUR gross.
    let line_id = seed_line(
        &pool,
        order_id,
        patient_id,
        "Beratungsleistungen",
        9,
        100,
        19,
        false,
    )
    .await;
    sign_order(&pool, order_id, "to_jsonb(now() - interval '1 hour')").await;

    // 1. Partial multi-date delivery keeping remainder: 4 + 2 = 6 of 9 -> 3 stays planned.
    let (status, partial) = send_json(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{line_id}/deliver"),
        &ceo,
        Some(json!({
            "deliveries": [
                { "service_date": d1, "quantity": "4" },
                { "service_date": d2, "quantity": "2" },
            ],
            "close_remainder": false,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{partial:?}");
    assert_eq!(partial["ok"], true);
    assert_eq!(partial["planned_quantity"], "9");
    assert_eq!(partial["delivered_quantity"], "6");
    assert_eq!(partial["remaining_quantity"], "3");
    assert_eq!(partial["excess_quantity"], "0");
    assert_eq!(partial["closed_remainder"], false);
    assert_eq!(partial["remaining_id"], line_id.to_string());
    assert_eq!(partial["delivered_ids"].as_array().unwrap().len(), 2);

    // Signature preserved, budget still matches contract (9 units = 1071 EUR).
    let signed: bool = sqlx::query_scalar("SELECT signed_patient FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(signed, "partial delivery must preserve client signature");
    let (_, budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        money(&budget["planned_own_services_gross"]),
        Decimal::from(1071),
        "{budget:?}"
    );
    assert_eq!(budget["over_by_gross"], Value::Null, "{budget:?}");

    // 2. Excess delivery on remaining 3 units: deliver 4 + 2 = 6 across two dates (+3 over plan).
    let (status, excess) = send_json(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{line_id}/deliver"),
        &ceo,
        Some(json!({
            "deliveries": [
                { "service_date": d2, "quantity": 4 },
                { "service_date": d3, "quantity": 2 },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{excess:?}");
    assert_eq!(excess["planned_quantity"], "3");
    assert_eq!(excess["delivered_quantity"], "6");
    assert_eq!(excess["remaining_quantity"], "0");
    assert_eq!(excess["excess_quantity"], "3");
    assert_eq!(excess["remaining_id"], Value::Null);
    assert_eq!(excess["delivered_ids"].as_array().unwrap().len(), 2);

    // Total across all 4 delivered rows is now 12 units (1428 EUR gross) vs 1071 contract -> +357 overrun.
    let (_, over_budget) = get_budget(&app, order_id, &ceo).await;
    assert_eq!(
        money(&over_budget["planned_own_services_gross"]),
        Decimal::from(1428),
        "{over_budget:?}"
    );
    assert_eq!(
        money(&over_budget["over_by_gross"]),
        Decimal::from(357),
        "{over_budget:?}"
    );

    // 3. Partial delivery with close_remainder = true closes the planned remainder cleanly.
    let line_close = seed_line(&pool, order_id, patient_id, "Transfer", 5, 100, 19, false).await;
    let (status, closed) = send_json(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{line_close}/deliver"),
        &ceo,
        Some(json!({
            "deliveries": [
                { "service_date": d1, "quantity": "2" },
                { "service_date": d3, "quantity": "1" },
            ],
            "close_remainder": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{closed:?}");
    assert_eq!(closed["delivered_quantity"], "3");
    assert_eq!(closed["remaining_quantity"], "0");
    assert_eq!(closed["closed_remainder"], true);
    assert_eq!(closed["remaining_id"], Value::Null);

    // 4. Already-invoiced undelivered line refuses splitting (409 leistung_split_not_allowed),
    //    while single full-quantity delivery succeeds.
    let invoiced_line: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, status
           ) VALUES ($1, $2, 'Pre-billed', 4, 50, 'EUR', 19, false, 'invoiced')
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, refused) = send_json(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{invoiced_line}/deliver"),
        &ceo,
        Some(json!({
            "deliveries": [
                { "service_date": d1, "quantity": 2 },
                { "service_date": d2, "quantity": 2 },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
    assert_eq!(refused["error"], "leistung_split_not_allowed");
    let (status, full_invoiced) = send_json(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{invoiced_line}/deliver"),
        &ceo,
        Some(json!({ "service_date": d3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{full_invoiced:?}");

    // 5. Removing an unbilled basket item removes it from basket, total_estimated,
    //    budget, economics, and pipeline.
    let (bo_order, bo_patient) = seed_order(&pool, admin_id, &format!("del-{tag}")).await;
    let basket_item_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency,
               vat_rate, is_cost_passthrough, status, delivered_at, service_date,
               basket_added_by, basket_added_at
           ) VALUES ($1, $2, 'Duplicate basket service', 2, 100, 'EUR', 19, false,
                     'delivered', now(), CURRENT_DATE, $3, now())
           RETURNING id"#,
    )
    .bind(bo_order)
    .bind(bo_patient)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, removed) = send_json(
        &app,
        "DELETE",
        &format!("/api/v1/orders/{bo_order}/basket/{basket_item_id}"),
        &ceo,
        Some(json!({ "reason": "Duplicate entry" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed:?}");
    let (_, basket_after) = send_json(
        &app,
        "GET",
        &format!("/api/v1/orders/{bo_order}/basket"),
        &ceo,
        None,
    )
    .await;
    assert!(
        basket_after["items"].as_array().unwrap().is_empty(),
        "{basket_after:?}"
    );
    let total_after: Decimal = sqlx::query_scalar("SELECT order_service_total_gross($1)")
        .bind(bo_order)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(total_after, Decimal::ZERO);
    let (_, budget_after) = get_budget(&app, bo_order, &ceo).await;
    assert_eq!(
        money(&budget_after["planned_own_services_gross"]),
        Decimal::ZERO
    );
    let (_, econ_after) = send_json(
        &app,
        "GET",
        &format!("/api/v1/orders/{bo_order}/economics"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(econ_after["planned"]["revenue_gross"], "0");
    let (_, pipeline_after) = send_json(
        &app,
        "GET",
        &format!("/api/v1/orders/{bo_order}/pipeline"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(pipeline_after["services"]["total"], 0);
}
