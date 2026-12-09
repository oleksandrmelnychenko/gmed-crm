//! Integration tests for «Passwort vergessen?» on the sign-in page (owner
//! 2026-12-09): a client asks for new access, the CEO and the patient
//! managers are notified, a new password closes the request. Synthetic data.

use crate::support;

use std::net::SocketAddr;

use axum::Extension;
use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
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

async fn request(
    app: &Router,
    method: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("Content-Type", "application/json");
    if let Some(bearer) = bearer {
        builder = builder.header("Authorization", bearer);
    }
    let body = match body {
        Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn access_notices(pool: &PgPool, user_id: Uuid, lead_id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications
         WHERE user_id = $1 AND kind = 'portal_access_requested'
           AND entity_type = 'lead' AND entity_id = $2",
    )
    .bind(user_id)
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_forgotten_password_request_reaches_ceo_and_managers_until_a_new_password_is_issued() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &suite.pool;
    let manager_id = seed_user(pool, "access-request", "patient_manager").await;
    let ceo_id = seed_user(pool, "access-request", "ceo").await;
    let sales_id = seed_user(pool, "access-request", "sales").await;
    let manager = bearer(manager_id, "patient_manager");
    let app = gmed_server::build_app_for_role_contract_tests(suite.state.clone()).layer(Extension(
        ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 41210))),
    ));

    let (status, created) = request(
        &app,
        "POST",
        "/api/v1/leads",
        Some(&manager),
        Some(json!({
            "first_name": "Iryna",
            "last_name": "Vergessen",
            "email": "iryna.vergessen@example.com",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let portal_user: Uuid = created["portal_account"]["user_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let path = "/api/v1/auth/access-request";
    // A malformed address is refused; an unknown one gets the same answer as
    // a known one and stores nothing.
    let (status, _) = request(&app, "POST", path, None, Some(json!({ "email": "nope" }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, body) = request(
        &app,
        "POST",
        path,
        None,
        Some(json!({ "email": "nobody.here@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body["status"], "received");

    // A staff login is never matched.
    let (status, _) = request(
        &app,
        "POST",
        path,
        None,
        Some(json!({ "email": "access-request-patient_manager@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let staff_requests: i64 =
        sqlx::query_scalar("SELECT count(*) FROM portal_access_requests WHERE user_id = $1")
            .bind(manager_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(staff_requests, 0);

    // The lead asks (address case does not matter): CEO and manager are told.
    let (status, _) = request(
        &app,
        "POST",
        path,
        None,
        Some(json!({ "email": " Iryna.Vergessen@Example.com " })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(access_notices(pool, manager_id, lead_id).await, 1);
    assert_eq!(access_notices(pool, ceo_id, lead_id).await, 1);
    assert_eq!(access_notices(pool, sales_id, lead_id).await, 0);

    // A repeat within the window notifies nobody again.
    let (status, _) = request(
        &app,
        "POST",
        path,
        None,
        Some(json!({ "email": "iryna.vergessen@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(access_notices(pool, manager_id, lead_id).await, 1);
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM portal_access_requests WHERE user_id = $1 AND resolved_at IS NULL",
    )
    .bind(portal_user)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(open, 1);

    // The lead row shows the open request.
    let (status, lead) = request(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}"),
        Some(&manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lead}");
    assert!(
        lead["portal_account"]["access_requested_at"].is_string(),
        "{}",
        lead["portal_account"]
    );

    // A new one-time password closes it.
    let (status, issued) = request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/portal-account"),
        Some(&manager),
        None,
    )
    .await;
    assert!(status.is_success(), "{status} {issued}");
    let (_, lead) = request(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}"),
        Some(&manager),
        None,
    )
    .await;
    assert!(
        lead["portal_account"]["access_requested_at"].is_null(),
        "{}",
        lead["portal_account"]
    );

    // A parent's login: the request goes to the child's request and its
    // guardian row shows it; a direct password change closes it.
    let parent_id = seed_user(pool, "access-request-parent", "patient").await;
    sqlx::query(
        "INSERT INTO lead_portal_access (lead_id, user_id, kind, created_by)
         VALUES ($1, $2, 'guardian', $3)",
    )
    .bind(lead_id)
    .bind(parent_id)
    .bind(manager_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, _) = request(
        &app,
        "POST",
        path,
        None,
        Some(json!({ "email": "access-request-parent-patient@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(access_notices(pool, manager_id, lead_id).await, 2);
    assert_eq!(access_notices(pool, ceo_id, lead_id).await, 2);
    let (status, intake) = request(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        Some(&manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    let summary = &intake["guardians"];
    let link = summary["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|link| link["user_id"] == json!(parent_id))
        .unwrap()
        .clone();
    assert!(link["access_requested_at"].is_string(), "{link}");
    sqlx::query("UPDATE users SET password_hash = 'another-hash' WHERE id = $1")
        .bind(parent_id)
        .execute(pool)
        .await
        .unwrap();
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM portal_access_requests WHERE user_id = $1 AND resolved_at IS NULL",
    )
    .bind(parent_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(open, 0);
}

#[tokio::test]
async fn access_requests_respect_minor_login_converted_scope_and_deleted_child() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &suite.pool;
    let tag = format!("access-scope-{}", Uuid::new_v4().simple());
    let assigned_pm = seed_user(pool, &format!("{tag}-assigned"), "patient_manager").await;
    let unassigned_pm = seed_user(pool, &format!("{tag}-unassigned"), "patient_manager").await;
    let ceo_id = seed_user(pool, &tag, "ceo").await;
    let assigned_bearer = bearer(assigned_pm, "patient_manager");
    let app = gmed_server::build_app_for_role_contract_tests(suite.state.clone()).layer(Extension(
        ConnectInfo(SocketAddr::from(([127, 0, 0, 2], 41211))),
    ));
    let path = "/api/v1/auth/access-request";

    // 1. A minor lead's closed own login must not open an unclosable request or notify staff.
    let minor_email = format!("{tag}-minor@example.com");
    let minor_birth = gmed_server::app_time::today() - chrono::Duration::days(365 * 10);
    let (status, minor_lead) = request(
        &app,
        "POST",
        "/api/v1/leads",
        Some(&assigned_bearer),
        Some(json!({
            "first_name": "Tim",
            "last_name": "Kind",
            "email": minor_email,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{minor_lead}");
    let minor_lead_id: Uuid = minor_lead["id"].as_str().unwrap().parse().unwrap();
    let minor_user_id: Uuid = minor_lead["portal_account"]["user_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    sqlx::query("UPDATE leads SET date_of_birth = $2 WHERE id = $1")
        .bind(minor_lead_id)
        .bind(minor_birth)
        .execute(pool)
        .await
        .unwrap();
    let (status, _) = request(
        &app,
        "POST",
        path,
        None,
        Some(json!({ "email": minor_email })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let minor_open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM portal_access_requests WHERE user_id = $1 AND resolved_at IS NULL",
    )
    .bind(minor_user_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(minor_open, 0);
    assert_eq!(access_notices(pool, assigned_pm, minor_lead_id).await, 0);
    assert_eq!(access_notices(pool, unassigned_pm, minor_lead_id).await, 0);
    assert_eq!(access_notices(pool, ceo_id, minor_lead_id).await, 0);

    // 2. A guardian on a converted child patient notifies only CEO and that
    //    patient's assigned manager (not unassigned managers), and legacy
    //    untrimmed user emails still match via lower(btrim(email)).
    let child_patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (
               patient_id, first_name, last_name, birth_date, gender, lifecycle_status, created_by
           ) VALUES ($1, 'Tim', 'Kind', $2, 'male', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("PT-SCOPE-{}", &tag[..12]))
    .bind(minor_birth)
    .bind(assigned_pm)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $2)"#,
    )
    .bind(child_patient_id)
    .bind(assigned_pm)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE leads SET converted_patient_id = $2, qualification_status = 'converted' WHERE id = $1",
    )
    .bind(minor_lead_id)
    .bind(child_patient_id)
    .execute(pool)
    .await
    .unwrap();
    let guardian_email = format!("{tag}-guardian@example.com");
    let guardian_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', 'Guardian Scope', 'patient')
           RETURNING id"#,
    )
    .bind(format!("  {}  ", guardian_email.to_uppercase()))
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO lead_portal_access (lead_id, user_id, kind, created_by)
         VALUES ($1, $2, 'guardian', $3)",
    )
    .bind(minor_lead_id)
    .bind(guardian_id)
    .bind(assigned_pm)
    .execute(pool)
    .await
    .unwrap();
    let (status, _) = request(
        &app,
        "POST",
        path,
        None,
        Some(json!({ "email": guardian_email })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(access_notices(pool, assigned_pm, minor_lead_id).await, 1);
    assert_eq!(access_notices(pool, ceo_id, minor_lead_id).await, 1);
    assert_eq!(access_notices(pool, unassigned_pm, minor_lead_id).await, 0);

    // 3. Once the converted child patient is deleted, a new request after
    //    closing the previous one opens nothing and notifies nobody.
    sqlx::query("UPDATE users SET password_hash = 'rotated-hash' WHERE id = $1")
        .bind(guardian_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE patients SET lifecycle_status = 'deleted' WHERE id = $1")
        .bind(child_patient_id)
        .execute(pool)
        .await
        .unwrap();
    let (status, _) = request(
        &app,
        "POST",
        path,
        None,
        Some(json!({ "email": guardian_email })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let guardian_open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM portal_access_requests WHERE user_id = $1 AND resolved_at IS NULL",
    )
    .bind(guardian_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(guardian_open, 0);
    assert_eq!(access_notices(pool, assigned_pm, minor_lead_id).await, 1);
    assert_eq!(access_notices(pool, ceo_id, minor_lead_id).await, 1);
}
