//! Integration tests for the Chat / Direct Messages API.
//!
//! Covers: conversations, send/receive, mark-read, unread count,
//!         file upload, file download, RBAC, edge cases.
//!
//! Provisions a temporary PostgreSQL database per suite and drops it on teardown.

use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

struct TestApp {
    suite: support::TestSuiteContext,
    ceo_id: Uuid,
    ceo_assistant_id: Uuid,
    patient_manager_id: Uuid,
    interpreter_id: Uuid,
    billing_id: Uuid,
    concierge_id: Uuid,
    it_admin_id: Uuid,
    sales_id: Uuid,
}

impl std::ops::Deref for TestApp {
    type Target = axum::Router;

    fn deref(&self) -> &Self::Target {
        &self.suite.app
    }
}

impl TestApp {
    fn router(&self) -> axum::Router {
        self.suite.app.clone()
    }

    fn pool(&self) -> &PgPool {
        &self.suite.pool
    }

    fn auth_header(&self, role: &str) -> String {
        let user_id = match role {
            "ceo" => self.ceo_id,
            "ceo_assistant" => self.ceo_assistant_id,
            "patient_manager" => self.patient_manager_id,
            "interpreter" => self.interpreter_id,
            "billing" => self.billing_id,
            "concierge" => self.concierge_id,
            "it_admin" => self.it_admin_id,
            "sales" => self.sales_id,
            other => panic!("unexpected test role: {other}"),
        };
        auth_header_with_id(role, user_id)
    }
}

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, $2, $3, $4)
           RETURNING id"#,
    )
    .bind(format!("{tag}-{role}@example.com"))
    .bind("test-password-hash")
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn test_app() -> Option<TestApp> {
    let suite = support::suite_context(TEST_SECRET).await?;
    let ceo_id = seed_user(&suite.pool, "messages-api", "ceo").await;
    let ceo_assistant_id = seed_user(&suite.pool, "messages-api", "ceo_assistant").await;
    let patient_manager_id = seed_user(&suite.pool, "messages-api", "patient_manager").await;
    let interpreter_id = seed_user(&suite.pool, "messages-api", "interpreter").await;
    let billing_id = seed_user(&suite.pool, "messages-api", "billing").await;
    let concierge_id = seed_user(&suite.pool, "messages-api", "concierge").await;
    let it_admin_id = seed_user(&suite.pool, "messages-api", "it_admin").await;
    let sales_id = seed_user(&suite.pool, "messages-api", "sales").await;
    Some(TestApp {
        suite,
        ceo_id,
        ceo_assistant_id,
        patient_manager_id,
        interpreter_id,
        billing_id,
        concierge_id,
        it_admin_id,
        sales_id,
    })
}

fn auth_header_with_id(role: &str, user_id: uuid::Uuid) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, uuid::Uuid::new_v4()).unwrap();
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
        Some(v) => Body::from(serde_json::to_vec(&v).unwrap()),
        None => Body::empty(),
    };
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(body)
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, value)
}

/// Build a multipart body for file upload tests.
fn multipart_body(
    file_content: &[u8],
    filename: &str,
    mime: &str,
    message: Option<&str>,
) -> (String, Vec<u8>) {
    let boundary = "----TestBoundary7890";
    let mut body = Vec::new();

    // File field
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(file_content);
    body.extend_from_slice(b"\r\n");

    // Optional message field
    if let Some(msg) = message {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"message\"\r\n\r\n");
        body.extend_from_slice(msg.as_bytes());
        body.extend_from_slice(b"\r\n");
    }

    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let content_type = format!("multipart/form-data; boundary={boundary}");
    (content_type, body)
}

async fn multipart_request(
    app: &axum::Router,
    path: &str,
    bearer: &str,
    file_content: &[u8],
    filename: &str,
    mime: &str,
    message: Option<&str>,
) -> (StatusCode, Value) {
    let (content_type, body) = multipart_body(file_content, filename, mime, message);
    let req = Request::builder()
        .method("POST")
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", &content_type)
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, value)
}

// ════════════════════════════════════════════════════════════════
// AUTH TESTS
// ════════════════════════════════════════════════════════════════

#[tokio::test]
async fn conversations_requires_auth() {
    let Some(app) = test_app().await else { return };
    let req = Request::builder()
        .uri("/api/v1/messages/conversations")
        .body(Body::empty())
        .unwrap();
    let resp = app.router().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn send_message_requires_auth() {
    let Some(app) = test_app().await else { return };
    let peer = uuid::Uuid::new_v4();
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/messages/{peer}"))
        .header("Content-Type", "application/json")
        .body(Body::from(r#"{"message":"hello"}"#))
        .unwrap();
    let resp = app.router().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn unread_total_requires_auth() {
    let Some(app) = test_app().await else { return };
    let req = Request::builder()
        .uri("/api/v1/messages/unread-total")
        .body(Body::empty())
        .unwrap();
    let resp = app.router().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn upload_requires_auth() {
    let Some(app) = test_app().await else { return };
    let peer = uuid::Uuid::new_v4();
    let (content_type, body) = multipart_body(b"test", "test.txt", "text/plain", None);
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/messages/{peer}/upload"))
        .header("Content-Type", &content_type)
        .body(Body::from(body))
        .unwrap();
    let resp = app.router().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

// ════════════════════════════════════════════════════════════════
// RBAC — any authenticated role can chat
// ════════════════════════════════════════════════════════════════

#[tokio::test]
async fn any_role_can_list_conversations() {
    let Some(app) = test_app().await else { return };
    for role in &[
        "ceo",
        "ceo_assistant",
        "patient_manager",
        "interpreter",
        "billing",
        "concierge",
        "sales",
    ] {
        let (status, body) = json_request(
            &app,
            "GET",
            "/api/v1/messages/conversations",
            &app.auth_header(role),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "role {role} should access conversations"
        );
        assert!(body.is_array(), "role {role} should get array");
    }

    // The technical admin chats with PM, Billing and the CEO only (RBAC
    // matrix «Комунікація», QA E-03 2026-10-11).
    let (status, _) = json_request(
        &app,
        "GET",
        "/api/v1/messages/conversations",
        &app.auth_header("it_admin"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn it_admin_chats_only_with_patient_manager_billing_and_ceo() {
    let Some(app) = test_app().await else { return };
    let tag = unique_tag("messages-it-admin");
    let it_admin = seed_user(app.pool(), &tag, "it_admin").await;
    let pm = seed_user(app.pool(), &tag, "patient_manager").await;
    let billing = seed_user(app.pool(), &tag, "billing").await;
    let sales = seed_user(app.pool(), &tag, "sales").await;
    let interpreter = seed_user(app.pool(), &tag, "interpreter").await;
    let it_admin_auth = auth_header_with_id("it_admin", it_admin);

    let (status, peers) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/allowed-peers?search={tag}"),
        &it_admin_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{peers}");
    let ids: Vec<String> = peers
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|peer| peer["id"].as_str().map(str::to_string))
        .collect();
    assert!(ids.contains(&pm.to_string()), "{peers}");
    assert!(ids.contains(&billing.to_string()), "{peers}");
    assert!(!ids.contains(&sales.to_string()), "{peers}");
    assert!(!ids.contains(&interpreter.to_string()), "{peers}");

    // The one-person lookup of a chat deep link (`/chat?peer=`) answers only
    // for a person the caller may chat with (QA 2026-11-12 system-A S2-1).
    for (peer, allowed) in [(pm, true), (sales, false), (interpreter, false)] {
        let (status, found) = json_request(
            &app,
            "GET",
            &format!("/api/v1/messages/allowed-peers?id={peer}"),
            &it_admin_auth,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{found}");
        let found = found.as_array().unwrap();
        if allowed {
            assert_eq!(found.len(), 1, "{found:?}");
            assert_eq!(found[0]["id"].as_str(), Some(peer.to_string().as_str()));
        } else {
            assert!(found.is_empty(), "{found:?}");
        }
    }
    let (status, found) = json_request(
        &app,
        "GET",
        "/api/v1/messages/allowed-peers?id=not-a-uuid",
        &it_admin_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found, json!([]));

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{pm}"),
        &it_admin_auth,
        Some(json!({ "message": "Wartungsfenster heute 22 Uhr" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    for (role, peer) in [("sales", sales), ("interpreter", interpreter)] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/messages/{it_admin}"),
            &auth_header_with_id(role, peer),
            Some(json!({ "message": "Hallo" })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}: {body}");
    }
}

#[tokio::test]
async fn any_role_can_check_unread() {
    let Some(app) = test_app().await else { return };
    for role in &["ceo", "interpreter", "billing", "concierge"] {
        let (status, body) = json_request(
            &app,
            "GET",
            "/api/v1/messages/unread-total",
            &app.auth_header(role),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "role {role} should access unread");
        assert!(body["count"].is_number());
    }
}

// ════════════════════════════════════════════════════════════════
// SEND & RECEIVE MESSAGES
// ════════════════════════════════════════════════════════════════

#[tokio::test]
async fn send_and_receive_text_message() {
    let Some(app) = test_app().await else { return };

    let user_a = seed_user(app.pool(), &unique_tag("messages-send-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-send-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);
    let auth_b = auth_header_with_id("billing", user_b);

    // A sends message to B
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        Some(json!({"message": "Hello from A"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
    assert!(body["id"].is_string());
    assert!(body["created_at"].is_string());

    // B reads conversation with A
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{user_a}"),
        &auth_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let msgs = body.as_array().unwrap();
    assert!(!msgs.is_empty());
    assert_eq!(msgs[0]["message"], "Hello from A");
    assert_eq!(msgs[0]["from_user"], user_a.to_string());
    assert_eq!(msgs[0]["to_user"], user_b.to_string());
    assert_eq!(msgs[0]["is_read"], false);
}

#[tokio::test]
async fn send_empty_message_rejected() {
    let Some(app) = test_app().await else { return };
    let peer = seed_user(app.pool(), &unique_tag("messages-empty-peer"), "billing").await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{peer}"),
        &app.auth_header("ceo"),
        Some(json!({"message": ""})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn send_whitespace_only_message_rejected() {
    let Some(app) = test_app().await else { return };
    let peer = seed_user(app.pool(), &unique_tag("messages-empty-peer"), "billing").await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{peer}"),
        &app.auth_header("ceo"),
        Some(json!({"message": "   \n\t  "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn bidirectional_conversation() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-bi-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-bi-b"), "interpreter").await;
    let auth_a = auth_header_with_id("ceo", user_a);
    let auth_b = auth_header_with_id("interpreter", user_b);

    // A -> B
    json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        Some(json!({"message": "ping"})),
    )
    .await;

    // B -> A
    json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_a}"),
        &auth_b,
        Some(json!({"message": "pong"})),
    )
    .await;

    // A sees both messages
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let msgs = body.as_array().unwrap();
    assert!(msgs.len() >= 2);
    let texts: Vec<&str> = msgs.iter().filter_map(|m| m["message"].as_str()).collect();
    assert!(texts.contains(&"ping"));
    assert!(texts.contains(&"pong"));
}

#[tokio::test]
async fn conversation_limit_works() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-limit-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-limit-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    // Send 5 messages
    for i in 0..5 {
        json_request(
            &app,
            "POST",
            &format!("/api/v1/messages/{user_b}"),
            &auth_a,
            Some(json!({"message": format!("msg-{i}")})),
        )
        .await;
    }

    // Fetch with limit=2
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{user_b}?limit=2"),
        &auth_a,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 2);
}

// ════════════════════════════════════════════════════════════════
// MARK READ & UNREAD COUNT
// ════════════════════════════════════════════════════════════════

#[tokio::test]
async fn mark_read_and_unread_count() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-read-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-read-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);
    let auth_b = auth_header_with_id("billing", user_b);

    // A sends 3 messages to B
    for i in 0..3 {
        json_request(
            &app,
            "POST",
            &format!("/api/v1/messages/{user_b}"),
            &auth_a,
            Some(json!({"message": format!("unread-{i}")})),
        )
        .await;
    }

    // B has unread > 0
    let (_, body) = json_request(&app, "GET", "/api/v1/messages/unread-total", &auth_b, None).await;
    assert!(body["count"].as_i64().unwrap() >= 3);

    // B marks conversation with A as read
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_a}/read"),
        &auth_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    // Messages from A should now be read
    let (_, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{user_a}"),
        &auth_b,
        None,
    )
    .await;
    let all_read = body
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["from_user"] == user_a.to_string())
        .all(|m| m["is_read"] == true);
    assert!(all_read, "all messages from A should be marked read");
}

#[tokio::test]
async fn mark_all_read_clears_chat_messages_and_lamp_notifications() {
    let Some(app) = test_app().await else { return };
    let sender_a = seed_user(app.pool(), &unique_tag("messages-read-all-a"), "ceo").await;
    let sender_b = seed_user(app.pool(), &unique_tag("messages-read-all-b"), "concierge").await;
    let recipient = seed_user(
        app.pool(),
        &unique_tag("messages-read-all-recipient"),
        "billing",
    )
    .await;
    let auth_a = auth_header_with_id("ceo", sender_a);
    let auth_b = auth_header_with_id("concierge", sender_b);
    let auth_recipient = auth_header_with_id("billing", recipient);

    for (auth, message) in [(&auth_a, "Message from A"), (&auth_b, "Message from B")] {
        let (status, _) = json_request(
            &app,
            "POST",
            &format!("/api/v1/messages/{recipient}"),
            auth,
            Some(json!({"message": message})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let (_, unread_before) = json_request(
        &app,
        "GET",
        "/api/v1/messages/unread-total",
        &auth_recipient,
        None,
    )
    .await;
    assert_eq!(unread_before["count"], 2);

    let (status, result) = json_request(
        &app,
        "POST",
        "/api/v1/messages/read-all",
        &auth_recipient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["marked_read_count"], 2);
    assert_eq!(result["notifications_marked_read"], 2);

    let (_, unread_after) = json_request(
        &app,
        "GET",
        "/api/v1/messages/unread-total",
        &auth_recipient,
        None,
    )
    .await;
    assert_eq!(unread_after["count"], 0);

    let unread_lamp_notifications: i64 = sqlx::query_scalar(
        r#"SELECT count(*)
           FROM user_notifications
           WHERE user_id = $1
             AND entity_type = 'message_peer'
             AND kind IN ('direct_message', 'direct_message_attachment')
             AND NOT is_read"#,
    )
    .bind(recipient)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(unread_lamp_notifications, 0);
}

// ════════════════════════════════════════════════════════════════
// CONVERSATIONS LIST
// ════════════════════════════════════════════════════════════════

#[tokio::test]
async fn conversations_list_shows_peers() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-convos-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-convos-b"), "billing").await;
    let user_c = seed_user(app.pool(), &unique_tag("messages-convos-c"), "interpreter").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    // A -> B and A -> C
    json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        Some(json!({"message": "hi B"})),
    )
    .await;
    json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_c}"),
        &auth_a,
        Some(json!({"message": "hi C"})),
    )
    .await;

    let (status, body) =
        json_request(&app, "GET", "/api/v1/messages/conversations", &auth_a, None).await;
    assert_eq!(status, StatusCode::OK);
    // Should have at least 2 conversations
    let convos = body.as_array().unwrap();
    assert!(convos.len() >= 2);
    // Each conversation has required fields
    for c in convos {
        assert!(c["user_id"].is_string());
        assert!(c["last_message"].is_string());
        assert!(c["last_at"].is_string());
    }
}

#[tokio::test]
async fn empty_conversations_for_new_user() {
    let Some(app) = test_app().await else { return };
    let new_user = seed_user(app.pool(), &unique_tag("messages-empty-user"), "concierge").await;
    let auth = auth_header_with_id("concierge", new_user);
    let (status, body) =
        json_request(&app, "GET", "/api/v1/messages/conversations", &auth, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.as_array().unwrap().is_empty());
}

// ════════════════════════════════════════════════════════════════
// FILE UPLOAD
// ════════════════════════════════════════════════════════════════

#[tokio::test]
async fn upload_file_with_message() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-upload-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-upload-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    let (status, body) = multipart_request(
        &app,
        &format!("/api/v1/messages/{user_b}/upload"),
        &auth_a,
        b"%PDF-1.4\nHello PDF content",
        "report.pdf",
        "application/pdf",
        Some("Check this report"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
    assert!(body["id"].is_string());
    assert!(body["attachment_key"].is_string());
    assert_eq!(body["attachment_filename"], "report.pdf");
    assert_eq!(body["attachment_mime"], "application/pdf");
    assert_eq!(body["attachment_size"], 26);
}

#[tokio::test]
async fn upload_file_without_message() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-upload-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-upload-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    let (status, body) = multipart_request(
        &app,
        &format!("/api/v1/messages/{user_b}/upload"),
        &auth_a,
        &[0xFF, 0xD8, 0xFF, 0xE0, b'J', b'F', b'I', b'F'],
        "photo.jpg",
        "image/jpeg",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
    assert_eq!(body["attachment_filename"], "photo.jpg");
    assert_eq!(body["attachment_mime"], "image/jpeg");
}

#[tokio::test]
async fn uploaded_file_appears_in_conversation() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-uploaded-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-uploaded-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);
    let auth_b = auth_header_with_id("billing", user_b);

    // Upload file from A to B
    multipart_request(
        &app,
        &format!("/api/v1/messages/{user_b}/upload"),
        &auth_a,
        b"test content",
        "notes.txt",
        "text/plain",
        Some("See attached"),
    )
    .await;

    // B fetches conversation
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{user_a}"),
        &auth_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let msgs = body.as_array().unwrap();
    let file_msg = msgs
        .iter()
        .find(|m| m["attachment_filename"] == "notes.txt")
        .expect("should find file message");
    assert_eq!(file_msg["message"], "See attached");
    assert_eq!(file_msg["attachment_mime"], "text/plain");
    assert!(file_msg["attachment_key"].is_string());
    assert!(file_msg["attachment_size"].as_i64().unwrap() > 0);
}

// ════════════════════════════════════════════════════════════════
// FILE DOWNLOAD
// ════════════════════════════════════════════════════════════════

#[tokio::test]
async fn download_uploaded_file() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-download-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-download-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    // Disallowed .zip extension is rejected server-side (CHAT-12).
    let (bad_status, _) = multipart_request(
        &app,
        &format!("/api/v1/messages/{user_b}/upload"),
        &auth_a,
        b"PK\x03\x04download-test-content-12345",
        "download-test.zip",
        "application/zip",
        None,
    )
    .await;
    assert_eq!(bad_status, StatusCode::UNPROCESSABLE_ENTITY);

    let mut docx_buf = std::io::Cursor::new(Vec::new());
    {
        use std::io::Write as _;
        let mut writer = zip::ZipWriter::new(&mut docx_buf);
        writer
            .start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        writer
            .write_all(
                b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
            )
            .unwrap();
        writer.finish().unwrap();
    }
    let file_content = docx_buf.into_inner();
    let docx_mime = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

    // Upload
    let (upload_status, upload_body) = multipart_request(
        &app,
        &format!("/api/v1/messages/{user_b}/upload"),
        &auth_a,
        &file_content,
        "download-test.docx",
        docx_mime,
        None,
    )
    .await;
    assert_eq!(upload_status, StatusCode::OK, "{upload_body}");
    let file_key = upload_body["attachment_key"].as_str().unwrap();

    // Download by sender (A)
    let req = Request::builder()
        .uri(format!("/api/v1/messages/file/{file_key}"))
        .header("Authorization", &auth_a)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(ct, docx_mime);

    let cd = resp
        .headers()
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cd.contains("download-test.docx"));

    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(bytes.as_ref(), file_content.as_slice());
}

#[tokio::test]
async fn download_by_recipient_works() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-download-a"), "ceo").await;
    let user_b = seed_user(
        app.pool(),
        &unique_tag("messages-download-b"),
        "interpreter",
    )
    .await;
    let auth_a = auth_header_with_id("ceo", user_a);
    let auth_b = auth_header_with_id("interpreter", user_b);

    // A uploads to B
    let (_, upload_body) = multipart_request(
        &app,
        &format!("/api/v1/messages/{user_b}/upload"),
        &auth_a,
        b"%PDF-1.4\nrecipient-can-download",
        "shared.pdf",
        "application/pdf",
        None,
    )
    .await;
    let file_key = upload_body["attachment_key"].as_str().unwrap();

    // B downloads
    let req = Request::builder()
        .uri(format!("/api/v1/messages/file/{file_key}"))
        .header("Authorization", &auth_b)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn download_by_non_participant_denied() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-download-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-download-b"), "billing").await;
    let user_c = seed_user(app.pool(), &unique_tag("messages-download-c"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);
    let auth_c = auth_header_with_id("billing", user_c);

    // A uploads to B
    let (_, upload_body) = multipart_request(
        &app,
        &format!("/api/v1/messages/{user_b}/upload"),
        &auth_a,
        b"secret-data",
        "secret.doc",
        "application/msword",
        None,
    )
    .await;
    let file_key = upload_body["attachment_key"].as_str().unwrap();

    // C (not a participant) tries to download — should fail
    let req = Request::builder()
        .uri(format!("/api/v1/messages/file/{file_key}"))
        .header("Authorization", &auth_c)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn download_nonexistent_file_returns_404() {
    let Some(app) = test_app().await else { return };
    let req = Request::builder()
        .uri("/api/v1/messages/file/nonexistent-key-12345")
        .header("Authorization", &app.auth_header("ceo"))
        .body(Body::empty())
        .unwrap();
    let resp = app.router().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

// ════════════════════════════════════════════════════════════════
// EDGE CASES
// ════════════════════════════════════════════════════════════════

#[tokio::test]
async fn get_conversation_with_no_messages() {
    let Some(app) = test_app().await else { return };
    let me = seed_user(app.pool(), &unique_tag("messages-empty-me"), "ceo").await;
    let stranger = seed_user(app.pool(), &unique_tag("messages-empty-peer"), "billing").await;
    let auth = auth_header_with_id("ceo", me);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{stranger}"),
        &auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn mark_read_on_empty_conversation_ok() {
    let Some(app) = test_app().await else { return };
    let stranger = seed_user(app.pool(), &unique_tag("messages-empty-peer"), "billing").await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{stranger}/read"),
        &app.auth_header("ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
}

#[tokio::test]
async fn send_long_message() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-long-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-long-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    let long_msg = "A".repeat(5000);
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        Some(json!({"message": long_msg})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
}

#[tokio::test]
async fn retry_with_same_client_message_id_is_idempotent() {
    let Some(app) = test_app().await else { return };
    let sender = seed_user(app.pool(), &unique_tag("messages-idempotent-a"), "ceo").await;
    let peer = seed_user(app.pool(), &unique_tag("messages-idempotent-b"), "billing").await;
    let auth = auth_header_with_id("ceo", sender);
    let client_message_id = Uuid::new_v4();

    for attempt in 0..2 {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/messages/{peer}"),
            &auth,
            Some(json!({
                "message": "sent once",
                "client_message_id": client_message_id,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["duplicate"], attempt == 1);
    }

    let (_, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{peer}"),
        &auth,
        None,
    )
    .await;
    let matching = body
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["client_message_id"] == client_message_id.to_string())
        .count();
    assert_eq!(matching, 1);
}

#[tokio::test]
async fn sender_can_delete_own_message_for_both_participants() {
    let Some(app) = test_app().await else { return };
    let sender = seed_user(app.pool(), &unique_tag("messages-delete-a"), "ceo").await;
    let peer = seed_user(app.pool(), &unique_tag("messages-delete-b"), "billing").await;
    let sender_auth = auth_header_with_id("ceo", sender);
    let peer_auth = auth_header_with_id("billing", peer);

    let (_, sent) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{peer}"),
        &sender_auth,
        Some(json!({"message": "remove me", "client_message_id": Uuid::new_v4()})),
    )
    .await;
    let message_id = Uuid::parse_str(sent["id"].as_str().unwrap()).unwrap();

    let (status, _) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/messages/{peer}/{message_id}"),
        &sender_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, sender_view) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{peer}"),
        &sender_auth,
        None,
    )
    .await;
    let (_, peer_view) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{sender}"),
        &peer_auth,
        None,
    )
    .await;
    assert!(sender_view.as_array().unwrap().is_empty());
    assert!(peer_view.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn recipient_cannot_delete_message_from_sender() {
    let Some(app) = test_app().await else { return };
    let sender = seed_user(app.pool(), &unique_tag("messages-delete-owner"), "ceo").await;
    let peer = seed_user(
        app.pool(),
        &unique_tag("messages-delete-recipient"),
        "billing",
    )
    .await;
    let sender_auth = auth_header_with_id("ceo", sender);
    let peer_auth = auth_header_with_id("billing", peer);

    let (_, sent) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{peer}"),
        &sender_auth,
        Some(json!({"message": "owner only", "client_message_id": Uuid::new_v4()})),
    )
    .await;
    let message_id = Uuid::parse_str(sent["id"].as_str().unwrap()).unwrap();

    let (status, _) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/messages/{sender}/{message_id}"),
        &peer_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, conversation) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{sender}"),
        &peer_auth,
        None,
    )
    .await;
    assert!(
        conversation
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["id"] == message_id.to_string())
    );
}

#[tokio::test]
async fn expired_message_is_hidden_and_not_unread() {
    let Some(app) = test_app().await else { return };
    let sender = seed_user(app.pool(), &unique_tag("messages-expire-a"), "ceo").await;
    let peer = seed_user(app.pool(), &unique_tag("messages-expire-b"), "billing").await;
    let sender_auth = auth_header_with_id("ceo", sender);
    let peer_auth = auth_header_with_id("billing", peer);

    let (status, sent) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{peer}"),
        &sender_auth,
        Some(json!({
            "message": "temporary",
            "client_message_id": Uuid::new_v4(),
            "expires_in_seconds": 60,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let message_id = Uuid::parse_str(sent["id"].as_str().unwrap()).unwrap();
    sqlx::query(
        "UPDATE direct_messages SET expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(message_id)
    .execute(app.pool())
    .await
    .unwrap();

    let (_, conversation) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{sender}"),
        &peer_auth,
        None,
    )
    .await;
    let (_, unread) = json_request(
        &app,
        "GET",
        "/api/v1/messages/unread-total",
        &peer_auth,
        None,
    )
    .await;
    assert!(conversation.as_array().unwrap().is_empty());
    assert_eq!(unread["count"], 0);
}

#[tokio::test]
async fn send_message_over_limit_is_rejected() {
    let Some(app) = test_app().await else { return };
    let peer = seed_user(app.pool(), &unique_tag("messages-too-long-peer"), "billing").await;
    let too_long = "A".repeat(10_001);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{peer}"),
        &app.auth_header("ceo"),
        Some(json!({"message": too_long})),
    )
    .await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["message"], "Message is too long");
}

#[tokio::test]
async fn send_unicode_message() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-unicode-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-unicode-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    let unicode_msg = "Привет! 你好 مرحبا 🎉🇺🇦";
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        Some(json!({"message": unicode_msg})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Verify it round-trips correctly
    let (_, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        None,
    )
    .await;
    let msgs = body.as_array().unwrap();
    let found = msgs.iter().any(|m| m["message"] == unicode_msg);
    assert!(found, "unicode message should round-trip");
}

#[tokio::test]
async fn upload_various_file_types() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-types-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-types-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    let cases = vec![
        (
            "test.png",
            "image/png",
            vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        ),
        (
            "document.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            vec![b'P', b'K', 0x03, 0x04],
        ),
        ("data.csv", "text/csv", b"col1,col2\n1,2\n".to_vec()),
        ("scan.pdf", "application/pdf", b"%PDF-1.4\nscan".to_vec()),
    ];

    for (filename, mime, bytes) in cases {
        let (status, body) = multipart_request(
            &app,
            &format!("/api/v1/messages/{user_b}/upload"),
            &auth_a,
            &bytes,
            filename,
            mime,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "upload {filename} should succeed");
        assert_eq!(body["attachment_filename"], filename);
        assert_eq!(body["attachment_mime"], mime);
    }

    // Disallowed extensions (including .zip, .html, .svg) are rejected server-side.
    for (filename, mime, bytes) in [
        (
            "archive.zip",
            "application/zip",
            vec![b'P', b'K', 0x03, 0x04],
        ),
        (
            "payload.html",
            "text/html",
            b"<html><script>alert(1)</script></html>".to_vec(),
        ),
        (
            "vector.svg",
            "image/svg+xml",
            b"<svg xmlns='http://www.w3.org/2000/svg'></svg>".to_vec(),
        ),
    ] {
        let (status, _) = multipart_request(
            &app,
            &format!("/api/v1/messages/{user_b}/upload"),
            &auth_a,
            &bytes,
            filename,
            mime,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "upload {filename} should be blocked"
        );
    }
}

#[tokio::test]
async fn messages_ordered_by_time_desc() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-order-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-order-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    for i in 0..5 {
        json_request(
            &app,
            "POST",
            &format!("/api/v1/messages/{user_b}"),
            &auth_a,
            Some(json!({"message": format!("order-{i}")})),
        )
        .await;
    }

    let (_, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        None,
    )
    .await;
    let msgs = body.as_array().unwrap();
    // API returns DESC — first message should be the newest
    assert_eq!(msgs[0]["message"], "order-4");
    assert_eq!(msgs[4]["message"], "order-0");
}

#[tokio::test]
async fn message_history_uses_stable_composite_cursor_beyond_100_rows() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-history-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-history-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);
    let base_time = chrono::Utc::now();

    for index in 0..205_i64 {
        sqlx::query(
            r#"INSERT INTO direct_messages (id, from_user, to_user, message, created_at)
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(Uuid::new_v4())
        .bind(user_a)
        .bind(user_b)
        .bind(format!("history-{index}"))
        // Deliberately share timestamps across three rows to prove the UUID
        // tie-breaker prevents duplicates and gaps.
        .bind(base_time - chrono::Duration::seconds(index / 3))
        .execute(app.pool())
        .await
        .unwrap();
    }

    let mut cursor: Option<(String, String)> = None;
    let mut seen = std::collections::HashSet::new();
    let mut page_sizes = Vec::new();
    loop {
        let path = match cursor.as_ref() {
            Some((created_at, id)) => format!(
                "/api/v1/messages/{user_b}?limit=100&before_created_at={}&before_id={id}",
                created_at.replace('+', "%2B")
            ),
            None => format!("/api/v1/messages/{user_b}?limit=100"),
        };
        let (status, body) = json_request(&app, "GET", &path, &auth_a, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let page = body.as_array().unwrap();
        page_sizes.push(page.len());
        for message in page {
            assert!(
                seen.insert(message["id"].as_str().unwrap().to_string()),
                "cursor pages must not overlap"
            );
        }
        let Some(last) = page.last() else { break };
        cursor = Some((
            last["created_at"].as_str().unwrap().to_string(),
            last["id"].as_str().unwrap().to_string(),
        ));
        if page.len() < 100 {
            break;
        }
    }

    assert_eq!(page_sizes, vec![100, 100, 5]);
    assert_eq!(seen.len(), 205);
}

#[tokio::test]
async fn unread_count_zero_for_sender() {
    let Some(app) = test_app().await else { return };
    let user_a = seed_user(app.pool(), &unique_tag("messages-unread-a"), "ceo").await;
    let user_b = seed_user(app.pool(), &unique_tag("messages-unread-b"), "billing").await;
    let auth_a = auth_header_with_id("ceo", user_a);

    // A sends to B — A's unread should not increase
    let (_, before) =
        json_request(&app, "GET", "/api/v1/messages/unread-total", &auth_a, None).await;
    let before_count = before["count"].as_i64().unwrap();

    json_request(
        &app,
        "POST",
        &format!("/api/v1/messages/{user_b}"),
        &auth_a,
        Some(json!({"message": "self-unread-test"})),
    )
    .await;

    let (_, after) =
        json_request(&app, "GET", "/api/v1/messages/unread-total", &auth_a, None).await;
    assert_eq!(
        after["count"].as_i64().unwrap(),
        before_count,
        "sender's unread count should not change"
    );
}
