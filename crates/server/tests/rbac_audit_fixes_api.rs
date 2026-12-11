use crate::support;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use gmed_server::auth::jwt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

async fn test_context() -> Option<(axum::Router, PgPool, Uuid)> {
    let ctx = support::suite_context(TEST_SECRET).await?;
    Some((ctx.app, ctx.pool, ctx.admin_id))
}

fn auth_header_for(user_id: Uuid, role: &str) -> String {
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
        .body(match body {
            Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let payload = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, payload)
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!(
        "{tag}-{role}-{}@example.com",
        Uuid::new_v4().simple()
    ))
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
           ) VALUES ($1, 'Audit', $2, '1990-01-01', 'diverse', $3)
           RETURNING id"#,
    )
    .bind(format!("RBAC-{tag}"))
    .bind(format!("Patient {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient_deny(
    pool: &PgPool,
    user_id: Uuid,
    role: &str,
    granted_by: Uuid,
    patient_id: Uuid,
) {
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type,
                resource_id, capability, effect, granted_by
           ) VALUES ($1, $2, 'patient', 'record', $3, 'view', 'deny', $4)"#,
    )
    .bind(user_id)
    .bind(role)
    .bind(patient_id)
    .bind(granted_by)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn explicit_patient_deny_blocks_invoices_and_service_packages_for_billing_assistant_and_pm() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = format!("deny-fin-{}", Uuid::new_v4().simple());
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let billing_id = seed_user(&pool, &tag, "billing").await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)"#,
    )
    .bind(patient_id)
    .bind(pm_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    // Baseline: all three can read patient invoices & service packages before DENY.
    for (uid, role) in [
        (billing_id, "billing"),
        (assistant_id, "ceo_assistant"),
        (pm_id, "patient_manager"),
    ] {
        let bearer = auth_header_for(uid, role);
        let (inv_status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}/invoices"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(inv_status, StatusCode::OK, "{role} baseline invoices");
        let (pkg_status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}/service-packages"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(
            pkg_status,
            StatusCode::OK,
            "{role} baseline service-packages"
        );
    }

    // Apply explicit per-user DENY on the patient record.
    for (uid, role) in [
        (billing_id, "billing"),
        (assistant_id, "ceo_assistant"),
        (pm_id, "patient_manager"),
    ] {
        seed_patient_deny(&pool, uid, role, admin_id, patient_id).await;
    }

    // Explicit DENY must now refuse both invoices and service-packages.
    for (uid, role) in [
        (billing_id, "billing"),
        (assistant_id, "ceo_assistant"),
        (pm_id, "patient_manager"),
    ] {
        let bearer = auth_header_for(uid, role);
        let (inv_status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}/invoices"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(
            inv_status,
            StatusCode::FORBIDDEN,
            "{role} explicit DENY must block patient invoices"
        );
        let (pkg_status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}/service-packages"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(
            pkg_status,
            StatusCode::FORBIDDEN,
            "{role} explicit DENY must block patient service-packages"
        );
    }
}

#[tokio::test]
async fn capability_alignment_blocks_sales_create_order_and_fixes_work_types_tasks_and_cases() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = format!("cap-align-{}", Uuid::new_v4().simple());
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let sales_id = seed_user(&pool, &tag, "sales").await;
    let it_admin_id = seed_user(&pool, &tag, "it_admin").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;

    let sales_bearer = auth_header_for(sales_id, "sales");
    let it_admin_bearer = auth_header_for(it_admin_id, "it_admin");
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    // Sales does not hold `orders.edit` and must not create orders.
    let (status, _) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &sales_bearer,
        Some(json!({ "patient_id": patient_id })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Sales holds `tasks.use` and can list tasks (scoped to own assignments).
    let (status, _) = json_request(&app, "GET", "/api/v1/tasks", &sales_bearer, None).await;
    assert_eq!(status, StatusCode::OK);

    // Specialization work types follow `providers.view`: ItAdmin denied, Interpreter allowed.
    // An existing specialization: an unknown one is 404 for everyone.
    let spec_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM medical_specializations WHERE deleted_at IS NULL ORDER BY id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/specializations/{spec_id}/work-types"),
        &it_admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/specializations/{spec_id}/work-types"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // CEO Assistant has read-only access to case snippets and case doctors.
    let (status, _) = json_request(
        &app,
        "GET",
        "/api/v1/cases/text-snippets",
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "GET",
        "/api/v1/cases/meta/doctors",
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn web_cookie_transport_rotates_and_clears_httponly_refresh_cookie() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };
    let email = format!("cookie-auth-{}@example.com", Uuid::new_v4().simple());
    let password = "CookieAuth-Password-123!";
    let password_hash = gmed_server::auth::password::hash_password(password).unwrap();
    sqlx::query(
        r#"INSERT INTO users (email, password_hash, name, role, password_changed_at)
           VALUES ($1, $2, 'Cookie Auth User', 'billing', now())"#,
    )
    .bind(&email)
    .bind(&password_hash)
    .execute(&pool)
    .await
    .unwrap();

    // 1. Login with X-Auth-Transport: cookie -> HttpOnly cookie set, JSON omits refresh_token.
    let login_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header("Content-Type", "application/json")
        .header("X-Auth-Transport", "cookie")
        .header("X-Forwarded-Proto", "https")
        .body(Body::from(
            serde_json::to_vec(&json!({ "email": email, "password": password })).unwrap(),
        ))
        .unwrap();
    let login_resp = app.clone().oneshot(login_req).await.unwrap();
    assert_eq!(login_resp.status(), StatusCode::OK);
    let set_cookie = login_resp
        .headers()
        .get(axum::http::header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("login must emit Set-Cookie")
        .to_string();
    assert!(set_cookie.starts_with("gmed_refresh_token="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Strict"));
    assert!(set_cookie.contains("Path=/api/v1/auth"));
    assert!(set_cookie.contains("Secure"));
    let cookie_pair = set_cookie.split(';').next().unwrap().to_string();

    let login_bytes = axum::body::to_bytes(login_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let login_json: Value = serde_json::from_slice(&login_bytes).unwrap();
    let access_token = login_json["access_token"].as_str().unwrap().to_string();
    assert!(
        login_json.get("refresh_token").is_none(),
        "cookie transport login must omit refresh_token from JSON body"
    );

    // 2. Cross-origin cookie refresh is rejected by CSRF origin check.
    let csrf_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/refresh")
        .header("Content-Type", "application/json")
        .header("Origin", "https://evil.example.invalid")
        .header("Cookie", &cookie_pair)
        .body(Body::from("{}"))
        .unwrap();
    let csrf_resp = app.clone().oneshot(csrf_req).await.unwrap();
    assert_eq!(csrf_resp.status(), StatusCode::FORBIDDEN);

    // 3. Same-origin cookie refresh with empty JSON body rotates the cookie and returns a new access token.
    let refresh_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/refresh")
        .header("Content-Type", "application/json")
        .header("X-Auth-Transport", "cookie")
        .header("Cookie", &cookie_pair)
        .body(Body::from("{}"))
        .unwrap();
    let refresh_resp = app.clone().oneshot(refresh_req).await.unwrap();
    assert_eq!(refresh_resp.status(), StatusCode::OK);
    let rotated_cookie = refresh_resp
        .headers()
        .get(axum::http::header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("refresh must rotate Set-Cookie")
        .to_string();
    let rotated_pair = rotated_cookie.split(';').next().unwrap().to_string();
    assert_ne!(rotated_pair, cookie_pair);
    let refresh_bytes = axum::body::to_bytes(refresh_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let refresh_json: Value = serde_json::from_slice(&refresh_bytes).unwrap();
    assert!(refresh_json["access_token"].as_str().is_some());
    assert!(refresh_json.get("refresh_token").is_none());

    // 4. Logout clears the HttpOnly cookie via Max-Age=0.
    let logout_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/logout")
        .header("Authorization", format!("Bearer {access_token}"))
        .body(Body::empty())
        .unwrap();
    let logout_resp = app.clone().oneshot(logout_req).await.unwrap();
    assert_eq!(logout_resp.status(), StatusCode::NO_CONTENT);
    let cleared_cookie = logout_resp
        .headers()
        .get(axum::http::header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("logout must clear Set-Cookie");
    assert!(cleared_cookie.contains("gmed_refresh_token=;"));
    assert!(cleared_cookie.contains("Max-Age=0"));
}

/// Security review F-013: with the access token gone, the refresh cookie
/// alone ends the server session; the cookie no longer refreshes afterwards.
#[tokio::test]
async fn refresh_cookie_alone_ends_the_session() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };
    let email = format!("cookie-logout-{}@example.com", Uuid::new_v4().simple());
    let password = "CookieLogout-Password-123!";
    let password_hash = gmed_server::auth::password::hash_password(password).unwrap();
    sqlx::query(
        r#"INSERT INTO users (email, password_hash, name, role, password_changed_at)
           VALUES ($1, $2, 'Cookie Logout User', 'billing', now())"#,
    )
    .bind(&email)
    .bind(&password_hash)
    .execute(&pool)
    .await
    .unwrap();
    let login_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header("Content-Type", "application/json")
        .header("X-Auth-Transport", "cookie")
        .header("X-Forwarded-Proto", "https")
        .body(Body::from(
            serde_json::to_vec(&json!({ "email": email, "password": password })).unwrap(),
        ))
        .unwrap();
    let login_resp = app.clone().oneshot(login_req).await.unwrap();
    assert_eq!(login_resp.status(), StatusCode::OK);
    let cookie_pair = login_resp
        .headers()
        .get(axum::http::header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("login must emit Set-Cookie")
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let cross_origin = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/logout-session")
        .header("Origin", "https://evil.example.invalid")
        .header("Cookie", &cookie_pair)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(cross_origin).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let logout = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/logout-session")
        .header("Cookie", &cookie_pair)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(logout).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let cleared = response
        .headers()
        .get(axum::http::header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("cookie logout must clear Set-Cookie");
    assert!(cleared.contains("Max-Age=0"), "{cleared}");

    let refresh = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/refresh")
        .header("Content-Type", "application/json")
        .header("X-Auth-Transport", "cookie")
        .header("Cookie", &cookie_pair)
        .body(Body::from("{}"))
        .unwrap();
    let response = app.clone().oneshot(refresh).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
