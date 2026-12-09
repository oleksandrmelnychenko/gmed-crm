use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

async fn get_json(
    app: &axum::Router,
    path: &str,
    user_id: Uuid,
    role: &str,
) -> (StatusCode, Value) {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    let request = Request::builder()
        .method("GET")
        .uri(path)
        .header("Authorization", format!("Bearer {token}"))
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

/// Release QA 2026-11-30: the order page showed the catalogue text of a line
/// with «[Fachrichtung 1] …» because the order carried no specialties to fill
/// it with. The order detail names its lead's specialties in German (medical
/// readers only), in the lead's order.
#[tokio::test]
async fn order_detail_names_the_requested_specialties_for_medical_readers() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = Uuid::new_v4().simple().to_string();
    let code = format!("spec-{tag}");
    sqlx::query(
        "INSERT INTO medical_specializations (code, name_en, name_de, name_ru)
         VALUES ($1, 'Urology', 'Urologie', 'Урология')",
    )
    .bind(&code)
    .execute(&pool)
    .await
    .unwrap();
    let unknown = format!("unknown-{tag}");
    let lead_id: Uuid = sqlx::query_scalar(
        "INSERT INTO leads (first_name, last_name, requested_specialties, created_by)
         VALUES ('Spec', 'Names', $1, $2) RETURNING id",
    )
    .bind(json!([unknown, code]))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let order_id: Uuid = sqlx::query_scalar(
        "INSERT INTO orders (order_number, source_lead_id, phase, status, currency, created_by,
                             date_from, date_to)
         VALUES ($1, $2, 'execution', 'active', 'EUR', $3, '2027-01-05', '2027-01-09')
         RETURNING id",
    )
    .bind(format!("ORD-{tag}"))
    .bind(lead_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, order) =
        get_json(&app, &format!("/api/v1/orders/{order_id}"), admin_id, "ceo").await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert_eq!(order["specialty_names"], json!([unknown, "Urologie"]));
    assert_eq!(order["date_from"], "2027-01-05");

    let billing_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (email, password_hash, name, role)
         VALUES ($1, 'test-password-hash', 'Billing', 'billing') RETURNING id",
    )
    .bind(format!("{tag}-billing@example.com"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, order) = get_json(
        &app,
        &format!("/api/v1/orders/{order_id}"),
        billing_id,
        "billing",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert!(order["specialty_names"].is_null(), "{order}");
}
