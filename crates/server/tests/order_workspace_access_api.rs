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

fn bearer(user_id: Uuid, role: &str) -> String {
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
    let body = match body {
        Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
        None => Body::empty(),
    };
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(body)
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn seed_user(pool: &PgPool, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!(
        "access-{role}-{}@example.test",
        Uuid::new_v4().simple()
    ))
    .bind(format!("Access {role}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, created_by: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Anna', 'Muster', '1985-05-15', 'female', $2)
           RETURNING id"#,
    )
    .bind(format!("P-ACCESS-{}", Uuid::new_v4().simple()))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order(pool: &PgPool, patient_id: Uuid, created_by: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, needs_description, created_by)
           VALUES ($1, $2, 'execution', 'active', 'Synthetic needs', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-ACCESS-{}", Uuid::new_v4().simple()))
    .bind(patient_id)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assign(pool: &PgPool, patient_id: Uuid, user_id: Uuid, assigned_by: Uuid) {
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

async fn close_order(pool: &PgPool, order_id: Uuid, status: &str) {
    sqlx::query(
        r#"UPDATE orders
           SET status = $2, cancelled_at = CASE WHEN $2 = 'cancelled' THEN now() END
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn service_groups_refuse_closed_orders_and_follow_the_rules_of_a_service_line() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let ceo = bearer(ctx.admin_id, "ceo");
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id).await;
    let order_id = seed_order(&ctx.pool, patient_id, ctx.admin_id).await;
    let groups = format!("/api/v1/orders/{order_id}/service-groups");

    for invalid in [
        json!({ "group_title": "Board", "quantity": 0.0, "unit_price": 100.0 }),
        json!({ "group_title": "Board", "quantity": 1.0, "unit_price": -1.0 }),
        json!({ "group_title": "Board", "quantity": 1.0, "unit_price": 100.0, "vat_rate": 101.0 }),
    ] {
        let (status, body) = json_request(&ctx.app, "POST", &groups, &ceo, Some(invalid)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    let (status, created) = json_request(
        &ctx.app,
        "POST",
        &groups,
        &ceo,
        Some(json!({ "group_title": "Board", "quantity": 1.0, "unit_price": 100.005 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let group_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let unit_price: Decimal =
        sqlx::query_scalar("SELECT unit_price FROM order_service_groups WHERE id = $1")
            .bind(group_id)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(unit_price, Decimal::new(10001, 2));

    for closed in ["cancelled", "completed"] {
        close_order(&ctx.pool, order_id, closed).await;
        let (status, body) = json_request(
            &ctx.app,
            "POST",
            &format!("/api/v1/order-service-groups/{group_id}/generate-lines"),
            &ceo,
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "order_closed_for_new_services");
        let (status, body) = json_request(
            &ctx.app,
            "POST",
            &groups,
            &ceo,
            Some(json!({ "group_title": "Late board" })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "order_closed_for_new_services");
    }
}

#[tokio::test]
async fn generated_group_lines_update_the_stored_order_total() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let ceo = bearer(ctx.admin_id, "ceo");
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id).await;
    let order_id = seed_order(&ctx.pool, patient_id, ctx.admin_id).await;
    let provider_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, 'medical', 'Berlin', 'Cardiology', 'Germany')
           RETURNING id"#,
    )
    .bind(format!("Clinic {}", Uuid::new_v4().simple()))
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let doctor_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name, fachbereich)
           VALUES ($1, 'Dr. Muster', 'Cardiology')
           RETURNING id"#,
    )
    .bind(provider_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let group_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_service_groups (
                order_id, group_title, quantity, unit_price, vat_rate, currency, status, created_by
           ) VALUES ($1, 'Board', 1, 100, 19, 'EUR', 'ready', $2)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(ctx.admin_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_service_group_participants (service_group_id, provider_id, doctor_id)
           VALUES ($1, $2, $3)"#,
    )
    .bind(group_id)
    .bind(provider_id)
    .bind(doctor_id)
    .execute(&ctx.pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/order-service-groups/{group_id}/generate-lines"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["generated_count"], 1);
    let stored: Option<Decimal> =
        sqlx::query_scalar("SELECT total_estimated FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(stored, Some(Decimal::new(119, 0)));
}

#[tokio::test]
async fn every_full_order_reader_reads_service_groups_and_writes_stay_with_the_owner() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let ceo = bearer(ctx.admin_id, "ceo");
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id).await;
    let order_id = seed_order(&ctx.pool, patient_id, ctx.admin_id).await;
    let groups = format!("/api/v1/orders/{order_id}/service-groups");
    let (status, created) = json_request(
        &ctx.app,
        "POST",
        &groups,
        &ceo,
        Some(json!({ "group_title": "Board", "quantity": 1.0, "unit_price": 100.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let group_id = created["id"].as_str().unwrap();

    for role in ["billing", "ceo_assistant"] {
        let reader = bearer(seed_user(&ctx.pool, role).await, role);
        for path in [
            groups.clone(),
            format!("/api/v1/order-service-groups/{group_id}"),
            format!("/api/v1/order-service-groups/{group_id}/line-preview"),
        ] {
            let (status, body) = json_request(&ctx.app, "GET", &path, &reader, None).await;
            assert_eq!(status, StatusCode::OK, "{role} {path}: {body}");
        }
        let (status, body) = json_request(
            &ctx.app,
            "POST",
            &groups,
            &reader,
            Some(json!({ "group_title": "Not theirs" })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}: {body}");
    }

    let concierge_id = seed_user(&ctx.pool, "concierge").await;
    assign(&ctx.pool, patient_id, concierge_id, ctx.admin_id).await;
    let (status, body) = json_request(
        &ctx.app,
        "GET",
        &groups,
        &bearer(concierge_id, "concierge"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let manager = bearer(
        seed_user(&ctx.pool, "patient_manager").await,
        "patient_manager",
    );
    let (status, body) = json_request(&ctx.app, "GET", &groups, &manager, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn the_order_tariff_is_commercial_and_stays_as_it_is_on_a_closed_order() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let ceo = bearer(ctx.admin_id, "ceo");
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id).await;
    let order_id = seed_order(&ctx.pool, patient_id, ctx.admin_id).await;
    let path = format!("/api/v1/orders/{order_id}/subscription");

    let concierge_id = seed_user(&ctx.pool, "concierge").await;
    assign(&ctx.pool, patient_id, concierge_id, ctx.admin_id).await;
    let (status, body) = json_request(
        &ctx.app,
        "GET",
        &path,
        &bearer(concierge_id, "concierge"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, open) = json_request(&ctx.app, "GET", &path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{open}");
    assert_eq!(open["can_edit"], true);

    close_order(&ctx.pool, order_id, "cancelled").await;
    let (status, closed) = json_request(&ctx.app, "GET", &path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(closed["can_edit"], false);
    let (status, body) = json_request(
        &ctx.app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "package_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "order_closed_for_new_services");
}

#[tokio::test]
async fn an_order_wizard_draft_is_discarded_by_who_may_prepare_it() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let ceo = bearer(ctx.admin_id, "ceo");
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id).await;
    let (status, workspace) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/order-intakes"),
        &ceo,
        Some(json!({ "request_id": Uuid::new_v4() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{workspace}");
    let order_id = workspace["order_id"].as_str().unwrap();
    let path = format!("/api/v1/orders/{order_id}/status");
    let discard = json!({ "status": "cancelled", "note": "draft_discarded" });

    let stranger = bearer(
        seed_user(&ctx.pool, "patient_manager").await,
        "patient_manager",
    );
    let (status, body) =
        json_request(&ctx.app, "POST", &path, &stranger, Some(discard.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = json_request(
        &ctx.app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "status": "paused", "note": "Synthetic pause" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, body) = json_request(&ctx.app, "POST", &path, &ceo, Some(discard)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let status_after: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1::uuid")
        .bind(order_id)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(status_after, "cancelled");

    let (status, body) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/orders/{order_id}/intake"),
        &ceo,
        Some(json!({
            "revision": workspace["revision"],
            "data": workspace["data"],
            "action": "save",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

#[tokio::test]
async fn the_orders_list_counts_only_orders_the_reader_reaches() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let manager_id = seed_user(&ctx.pool, "patient_manager").await;
    let own_patient = seed_patient(&ctx.pool, ctx.admin_id).await;
    assign(&ctx.pool, own_patient, manager_id, ctx.admin_id).await;
    let own_order = seed_order(&ctx.pool, own_patient, ctx.admin_id).await;
    sqlx::query("UPDATE orders SET created_at = now() - interval '30 days' WHERE id = $1")
        .bind(own_order)
        .execute(&ctx.pool)
        .await
        .unwrap();
    let other_patient = seed_patient(&ctx.pool, ctx.admin_id).await;
    sqlx::query(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           SELECT 'ORD-LIST-' || gen_random_uuid()::text, $1, 'execution', 'active', $2
           FROM generate_series(1, 200)"#,
    )
    .bind(other_patient)
    .bind(ctx.admin_id)
    .execute(&ctx.pool)
    .await
    .unwrap();

    let (status, orders) = json_request(
        &ctx.app,
        "GET",
        "/api/v1/orders",
        &bearer(manager_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{orders}");
    let ids = orders
        .as_array()
        .unwrap()
        .iter()
        .map(|order| order["id"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![own_order.to_string()]);
}

#[tokio::test]
async fn an_order_wizard_draft_opened_by_url_names_its_wizard_to_order_readers() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let ceo = bearer(ctx.admin_id, "ceo");
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id).await;
    let (status, workspace) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/order-intakes"),
        &ceo,
        Some(json!({ "request_id": Uuid::new_v4() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{workspace}");
    let order_id = workspace["order_id"].as_str().unwrap();
    let path = format!("/api/v1/orders/{order_id}");

    let assigned_manager = seed_user(&ctx.pool, "patient_manager").await;
    assign(&ctx.pool, patient_id, assigned_manager, ctx.admin_id).await;
    let readers = [
        ceo.clone(),
        bearer(seed_user(&ctx.pool, "billing").await, "billing"),
        bearer(seed_user(&ctx.pool, "ceo_assistant").await, "ceo_assistant"),
        bearer(assigned_manager, "patient_manager"),
    ];
    for reader in &readers {
        let (status, body) = json_request(&ctx.app, "GET", &path, reader, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "order_draft", "{body}");
        assert_eq!(body["patient_id"], json!(patient_id), "{body}");
        assert_eq!(body["lead_id"], Value::Null, "{body}");
    }

    let stranger = bearer(
        seed_user(&ctx.pool, "patient_manager").await,
        "patient_manager",
    );
    let (status, body) = json_request(&ctx.app, "GET", &path, &stranger, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_ne!(body["error"], "order_draft", "{body}");
    assert_eq!(body.get("patient_id"), None, "{body}");

    let confirmed = seed_order(&ctx.pool, patient_id, ctx.admin_id).await;
    let (status, body) = json_request(
        &ctx.app,
        "GET",
        &format!("/api/v1/orders/{confirmed}"),
        &stranger,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_ne!(body["error"], "order_draft", "{body}");
}

async fn seed_lead(pool: &PgPool, created_by: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, created_by)
           VALUES ('Lena', 'Beispiel', $1)
           RETURNING id"#,
    )
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_lead_order(pool: &PgPool, lead_id: Uuid, created_by: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, source_lead_id, needs_description, created_by)
           VALUES ($1, $2, 'Synthetic lead needs', $3)
           RETURNING id"#,
    )
    .bind(format!("A-LEAD-ACCESS-{}", Uuid::new_v4().simple()))
    .bind(lead_id)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn listed_ids(app: &axum::Router, path: &str, bearer: &str) -> Vec<String> {
    let (status, orders) = json_request(app, "GET", path, bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{orders}");
    let mut ids = orders
        .as_array()
        .unwrap()
        .iter()
        .map(|order| order["id"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    ids.sort();
    ids
}

fn sorted_ids(ids: &[Uuid]) -> Vec<String> {
    let mut ids = ids.iter().map(Uuid::to_string).collect::<Vec<_>>();
    ids.sort();
    ids
}

async fn listed_among(
    app: &axum::Router,
    path: &str,
    bearer: &str,
    seeded: &[Uuid],
) -> Vec<String> {
    let seeded = sorted_ids(seeded);
    listed_ids(app, path, bearer)
        .await
        .into_iter()
        .filter(|id| seeded.contains(id))
        .collect()
}

#[tokio::test]
async fn a_patient_manager_reaches_only_its_own_lead_stage_and_active_orders() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let ceo_id = ctx.admin_id;
    let ceo = bearer(ceo_id, "ceo");
    let manager_a = seed_user(&ctx.pool, "patient_manager").await;
    let manager_b = seed_user(&ctx.pool, "patient_manager").await;
    let pm_a = bearer(manager_a, "patient_manager");
    let pm_b = bearer(manager_b, "patient_manager");

    let patient_a = seed_patient(&ctx.pool, ceo_id).await;
    assign(&ctx.pool, patient_a, manager_a, ceo_id).await;
    let active_a = seed_order(&ctx.pool, patient_a, ceo_id).await;
    let patient_b = seed_patient(&ctx.pool, ceo_id).await;
    assign(&ctx.pool, patient_b, manager_b, ceo_id).await;
    let active_b = seed_order(&ctx.pool, patient_b, ceo_id).await;

    let lead_a = seed_lead(&ctx.pool, ceo_id).await;
    let lead_order_a = seed_lead_order(&ctx.pool, lead_a, manager_a).await;
    let lead_b = seed_lead(&ctx.pool, ceo_id).await;
    let lead_order_b = seed_lead_order(&ctx.pool, lead_b, manager_b).await;
    let case_lead = seed_lead(&ctx.pool, ceo_id).await;
    sqlx::query(
        r#"INSERT INTO cases (case_id, lead_id, source_lead_id, manager_id)
           VALUES ($1, $2, $2, $3)"#,
    )
    .bind(format!("C-ACCESS-{}", Uuid::new_v4().simple()))
    .bind(case_lead)
    .bind(manager_a)
    .execute(&ctx.pool)
    .await
    .unwrap();
    let case_order = seed_lead_order(&ctx.pool, case_lead, ceo_id).await;
    let prospect_lead = seed_lead(&ctx.pool, ceo_id).await;
    let prospect = seed_patient(&ctx.pool, ceo_id).await;
    sqlx::query("UPDATE leads SET prospect_patient_id = $2 WHERE id = $1")
        .bind(prospect_lead)
        .bind(prospect)
        .execute(&ctx.pool)
        .await
        .unwrap();
    assign(&ctx.pool, prospect, manager_a, ceo_id).await;
    let prospect_order = seed_lead_order(&ctx.pool, prospect_lead, ceo_id).await;
    let unclaimed_lead = seed_lead(&ctx.pool, ceo_id).await;
    let unclaimed_order = seed_lead_order(&ctx.pool, unclaimed_lead, ceo_id).await;
    let seeded = [
        active_a,
        active_b,
        lead_order_a,
        lead_order_b,
        case_order,
        prospect_order,
        unclaimed_order,
    ];

    assert_eq!(
        listed_among(&ctx.app, "/api/v1/orders", &pm_a, &seeded).await,
        sorted_ids(&[
            active_a,
            lead_order_a,
            case_order,
            prospect_order,
            unclaimed_order
        ])
    );
    assert_eq!(
        listed_among(&ctx.app, "/api/v1/orders", &pm_b, &seeded).await,
        sorted_ids(&[active_b, lead_order_b, unclaimed_order])
    );
    let ceo_listed = listed_ids(&ctx.app, "/api/v1/orders", &ceo).await;
    for order_id in sorted_ids(&[
        active_a,
        active_b,
        lead_order_a,
        lead_order_b,
        case_order,
        prospect_order,
    ]) {
        assert!(ceo_listed.contains(&order_id), "{order_id}: {ceo_listed:?}");
    }
    let lead_a_orders = format!("/api/v1/orders?lead_id={lead_a}");
    assert_eq!(
        listed_ids(&ctx.app, &lead_a_orders, &pm_a).await,
        sorted_ids(&[lead_order_a])
    );
    let lead_b_orders = format!("/api/v1/orders?lead_id={lead_b}");
    assert!(listed_ids(&ctx.app, &lead_b_orders, &pm_a).await.is_empty());

    for order_id in [lead_order_b, active_b] {
        for path in [
            format!("/api/v1/orders/{order_id}"),
            format!("/api/v1/orders/{order_id}/leistungen"),
            format!("/api/v1/orders/{order_id}/budget"),
            format!("/api/v1/orders/{order_id}/economics"),
        ] {
            let (status, body) = json_request(&ctx.app, "GET", &path, &pm_a, None).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
            assert_ne!(body["error"], "order_draft", "{path}: {body}");
        }
    }
    let (status, body) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/orders/{lead_order_b}/leistungen"),
        &pm_a,
        Some(json!({ "description": "Synthetic service", "quantity": 1, "unit_price": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = json_request(
        &ctx.app,
        "POST",
        "/api/v1/orders",
        &pm_a,
        Some(json!({ "source_lead_id": lead_b })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"], "lead_order_of_another_manager", "{body}");
    let lead_b_order_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM orders WHERE source_lead_id = $1")
            .bind(lead_b)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(lead_b_order_count, 1);

    for order_id in [lead_order_a, case_order, prospect_order, active_a] {
        for path in [
            format!("/api/v1/orders/{order_id}"),
            format!("/api/v1/orders/{order_id}/leistungen"),
            format!("/api/v1/orders/{order_id}/budget"),
        ] {
            let (status, body) = json_request(&ctx.app, "GET", &path, &pm_a, None).await;
            assert_eq!(status, StatusCode::OK, "{path}: {body}");
        }
    }
    let unclaimed_orders = format!("/api/v1/orders?lead_id={unclaimed_lead}");
    for reader in [&pm_a, &pm_b] {
        assert_eq!(
            listed_ids(&ctx.app, &unclaimed_orders, reader).await,
            sorted_ids(&[unclaimed_order])
        );
        let path = format!("/api/v1/orders/{unclaimed_order}/leistungen");
        let (status, body) = json_request(&ctx.app, "GET", &path, reader, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    sqlx::query(
        r#"INSERT INTO cases (case_id, lead_id, source_lead_id, manager_id)
           VALUES ($1, $2, $2, $3)"#,
    )
    .bind(format!("C-ACCESS-{}", Uuid::new_v4().simple()))
    .bind(unclaimed_lead)
    .bind(manager_b)
    .execute(&ctx.pool)
    .await
    .unwrap();
    assert!(
        listed_ids(&ctx.app, &unclaimed_orders, &pm_a)
            .await
            .is_empty()
    );
    let (status, body) = json_request(
        &ctx.app,
        "POST",
        "/api/v1/orders",
        &pm_a,
        Some(json!({ "source_lead_id": unclaimed_lead })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"], "lead_order_of_another_manager", "{body}");
    assert_eq!(
        listed_ids(&ctx.app, &unclaimed_orders, &pm_b).await,
        sorted_ids(&[unclaimed_order])
    );

    let path = format!("/api/v1/orders/{lead_order_b}");
    let billing = bearer(seed_user(&ctx.pool, "billing").await, "billing");
    for reader in [&pm_b, &ceo, &billing] {
        let (status, body) = json_request(&ctx.app, "GET", &path, reader, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    let converted = seed_patient(&ctx.pool, ceo_id).await;
    assign(&ctx.pool, converted, manager_a, ceo_id).await;
    sqlx::query("UPDATE orders SET patient_id = $2 WHERE id = $1")
        .bind(lead_order_a)
        .bind(converted)
        .execute(&ctx.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE leads SET converted_patient_id = $2, qualification_status = 'converted' WHERE id = $1",
    )
    .bind(lead_a)
    .bind(converted)
    .execute(&ctx.pool)
    .await
    .unwrap();
    let path = format!("/api/v1/orders/{lead_order_a}");
    let (status, body) = json_request(&ctx.app, "GET", &path, &pm_a, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(&ctx.app, "GET", &path, &pm_b, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(
        listed_ids(&ctx.app, "/api/v1/orders", &pm_a)
            .await
            .contains(&lead_order_a.to_string())
    );
}

#[tokio::test]
async fn concierge_does_not_read_the_cancelled_order_of_a_lead() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let lead_id: Uuid = sqlx::query_scalar(
        "INSERT INTO leads (first_name, last_name, created_by) VALUES ('Lea', 'Muster', $1) RETURNING id",
    )
    .bind(ctx.admin_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, source_lead_id, phase, status, created_by)
           VALUES ($1, $2, 'discovery', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-ACCESS-{}", Uuid::new_v4().simple()))
    .bind(lead_id)
    .bind(ctx.admin_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id).await;
    let patient_order = seed_order(&ctx.pool, patient_id, ctx.admin_id).await;
    close_order(&ctx.pool, patient_order, "cancelled").await;

    let concierge_id = seed_user(&ctx.pool, "concierge").await;
    assign(&ctx.pool, patient_id, concierge_id, ctx.admin_id).await;
    let concierge = bearer(concierge_id, "concierge");
    let assistant = bearer(seed_user(&ctx.pool, "ceo_assistant").await, "ceo_assistant");
    let path = format!("/api/v1/orders/{order_id}");
    let lists = |body: &Value, id: Uuid| {
        body.as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == json!(id))
    };

    let (status, body) = json_request(&ctx.app, "GET", &path, &concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = json_request(&ctx.app, "GET", "/api/v1/orders", &concierge, None).await;
    assert!(lists(&body, order_id), "{body}");

    close_order(&ctx.pool, order_id, "cancelled").await;
    let (status, body) = json_request(&ctx.app, "GET", &path, &concierge, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    for list in ["/api/v1/orders", "/api/v1/orders?status=cancelled"] {
        let (status, body) = json_request(&ctx.app, "GET", list, &concierge, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(!lists(&body, order_id), "{list}: {body}");
        // The cancelled order of his own patient stays readable.
        assert!(lists(&body, patient_order), "{list}: {body}");
    }
    let (status, body) = json_request(&ctx.app, "GET", &path, &assistant, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
