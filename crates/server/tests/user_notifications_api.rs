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

async fn request_json(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn seed_user(pool: &PgPool, role: &str) -> Uuid {
    let tag = Uuid::new_v4().simple();
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!("notifications-{tag}@example.com"))
    .bind(format!("Notifications {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A document notice as the release writes it: stamped with the patient it is
/// about (`patient_id`). The document itself is not seeded, so without the
/// stamp the notice belongs to no patient and a portal login does not see it.
async fn seed_notification(
    pool: &PgPool,
    user_id: Uuid,
    title: &str,
    patient_id: Option<Uuid>,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO user_notifications (
                user_id, kind, title, body, entity_type, entity_id, patient_id
           ) VALUES ($1, 'document_release', $2, 'Portal-safe update', 'document', $3, $4)
           RETURNING id"#,
    )
    .bind(user_id)
    .bind(title)
    .bind(Uuid::new_v4())
    .bind(patient_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn patient_notifications_are_self_scoped_and_presence_is_staff_only() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let patient_id = seed_user(&ctx.pool, "patient").await;
    support::seed_subscribed_patient_for_user(&ctx.pool, patient_id, ctx.admin_id).await;
    let own_record_id: Uuid =
        sqlx::query_scalar("SELECT patient_id FROM patient_assignments WHERE user_id = $1")
            .bind(patient_id)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    let other_patient_id = seed_user(&ctx.pool, "patient").await;
    let own_notification =
        seed_notification(&ctx.pool, patient_id, "Own update", Some(own_record_id)).await;
    let other_notification =
        seed_notification(&ctx.pool, other_patient_id, "Other update", None).await;
    let patient_auth = auth_header_for(patient_id, "patient");

    let (status, payload) =
        request_json(&ctx.app, "GET", "/api/v1/notifications", &patient_auth).await;
    assert_eq!(status, StatusCode::OK);
    let rows = payload.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], own_notification.to_string());
    assert_eq!(rows[0]["title"], "Own update");

    let (status, payload) = request_json(
        &ctx.app,
        "GET",
        "/api/v1/notifications/unread-count",
        &patient_auth,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(payload["count"], 1);

    let (status, _) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/notifications/{other_notification}/read"),
        &patient_auth,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/notifications/{own_notification}/read"),
        &patient_auth,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, payload) = request_json(
        &ctx.app,
        "GET",
        "/api/v1/notifications/unread-count",
        &patient_auth,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(payload["count"], 0);

    let (status, _) = request_json(&ctx.app, "GET", "/api/v1/users/online", &patient_auth).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Presence lists staff only: a patient's portal session (and e-mail) is
    // not shown to every member of staff.
    let staff_id = seed_user(&ctx.pool, "billing").await;
    for user_id in [patient_id, staff_id] {
        sqlx::query("INSERT INTO token_families (user_id, last_activity_at) VALUES ($1, now())")
            .bind(user_id)
            .execute(&ctx.pool)
            .await
            .unwrap();
    }
    let admin_auth = auth_header_for(ctx.admin_id, "ceo");
    let (status, payload) =
        request_json(&ctx.app, "GET", "/api/v1/users/online", &admin_auth).await;
    assert_eq!(status, StatusCode::OK);
    let online: Vec<String> = payload
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["user_id"].as_str().map(str::to_string))
        .collect();
    assert!(online.contains(&staff_id.to_string()));
    assert!(!online.contains(&patient_id.to_string()));
}

/// QA 2026-11-01 (R5-2): "all read" under one child leaves the other child's
/// notices unread; a notice about no patient belongs to every selection.
#[tokio::test]
async fn read_all_stays_with_the_selected_child() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let parent = seed_user(&ctx.pool, "patient").await;
    support::seed_subscribed_patient_for_user(&ctx.pool, parent, ctx.admin_id).await;
    support::seed_subscribed_patient_for_user(&ctx.pool, parent, ctx.admin_id).await;
    let children: Vec<Uuid> = sqlx::query_scalar(
        "SELECT patient_id FROM patient_assignments WHERE user_id = $1 ORDER BY assigned_at, id",
    )
    .bind(parent)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(children.len(), 2);
    let notice = |entity_type: Option<&'static str>, entity_id: Option<Uuid>| {
        let pool = ctx.pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                r#"INSERT INTO user_notifications (user_id, kind, title, entity_type, entity_id)
                   VALUES ($1, 'document_release', 'Synthetic', $2, $3) RETURNING id"#,
            )
            .bind(parent)
            .bind(entity_type)
            .bind(entity_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let selected = notice(Some("patient"), Some(children[0])).await;
    let other = notice(Some("patient"), Some(children[1])).await;
    let general = notice(None, None).await;

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/notifications/read-all")
        .header("Authorization", auth_header_for(parent, "patient"))
        .header("X-Patient-Id", children[0].to_string())
        .body(Body::empty())
        .unwrap();
    let response = ctx.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    for (id, read) in [(selected, true), (general, true), (other, false)] {
        let is_read: bool =
            sqlx::query_scalar("SELECT is_read FROM user_notifications WHERE id = $1")
                .bind(id)
                .fetch_one(&ctx.pool)
                .await
                .unwrap();
        assert_eq!(is_read, read);
    }
}

/// QA 2026-10-11 (A-23/E-16/E-33): a notification carries its stable code
/// (`kind`) and its facts (`params`), so the UI words it in the viewer's
/// language; `title`/`body` remain the English fallback.
#[tokio::test]
async fn notifications_carry_their_code_and_facts_for_the_ui_language() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let manager_id = seed_user(&ctx.pool, "patient_manager").await;
    let tag = Uuid::new_v4().simple();
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, source, created_by)
           VALUES ('Anna', $1, $2, 'manual', $3)
           RETURNING id"#,
    )
    .bind(format!("Muster{tag}"))
    .bind(format!("notification-lead-{tag}@example.com"))
    .bind(ctx.admin_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let (status, payload) = request_json(
        &ctx.app,
        "GET",
        "/api/v1/notifications",
        &auth_header_for(manager_id, "patient_manager"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = payload
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "new_lead" && row["entity_id"] == lead_id.to_string())
        .expect("new-lead notification for the patient manager");
    assert_eq!(row["params"]["lead_name"], format!("Anna Muster{tag}"));
    assert_eq!(row["params"]["source"], "manual");
    // The English fallback is unchanged for rows read by older clients.
    assert_eq!(row["title"], format!("New lead: Anna Muster{tag}"));
    assert_eq!(row["body"], "manual");

    // Rows written before `params` existed come back with `params: null`.
    let own = seed_notification(&ctx.pool, manager_id, "Legacy update", None).await;
    let (_, payload) = request_json(
        &ctx.app,
        "GET",
        "/api/v1/notifications",
        &auth_header_for(manager_id, "patient_manager"),
    )
    .await;
    let legacy = payload
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == own.to_string())
        .unwrap();
    assert!(legacy["params"].is_null());
    assert_eq!(legacy["kind"], "document_release");
}
