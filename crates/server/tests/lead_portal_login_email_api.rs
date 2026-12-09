//! Integration tests for e-mailing a lead's sign-in data through eusend
//! (owner decision 2026-10-05). A local stand-in for the eusend API records
//! what would have been sent. Synthetic data only.

use crate::support;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Extension, Router};
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
use gmed_server::config::MailConfig;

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

async fn json_request(
    app: &Router,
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
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

/// What the stand-in eusend API received, the idempotency keys it knows and
/// the delivery status it reports per message id.
#[derive(Clone, Default)]
struct FakeMailApi {
    received: Arc<Mutex<Vec<(HeaderMap, Value)>>>,
    accepted: Arc<Mutex<HashMap<String, String>>>,
    statuses: Arc<Mutex<HashMap<String, Value>>>,
    status_requests: Arc<Mutex<Vec<String>>>,
}

async fn fake_status(
    State(fake): State<FakeMailApi>,
    Path(id): Path<String>,
) -> axum::response::Response {
    fake.status_requests.lock().unwrap().push(id.clone());
    match fake.statuses.lock().unwrap().get(&id) {
        Some(status) => axum::Json(status.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn fake_send(
    State(fake): State<FakeMailApi>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> (StatusCode, axum::Json<Value>) {
    let key = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    fake.received
        .lock()
        .unwrap()
        .push((headers, serde_json::from_slice(&body).unwrap()));
    let mut accepted = fake.accepted.lock().unwrap();
    if let Some(id) = accepted.get(&key) {
        return (StatusCode::OK, axum::Json(json!({ "id": id })));
    }
    let id = format!("email_{}", accepted.len() + 1);
    accepted.insert(key, id.clone());
    (StatusCode::CREATED, axum::Json(json!({ "id": id })))
}

async fn start_fake_mail_api() -> (String, FakeMailApi) {
    let fake = FakeMailApi::default();
    let router = Router::new()
        .route("/emails", post(fake_send))
        .route("/emails/{id}", get(fake_status))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (format!("http://{address}"), fake)
}

#[tokio::test]
async fn managers_email_the_current_sign_in_data_once_and_the_log_goes_with_the_lead() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &suite.pool;
    let manager_id = seed_user(pool, "login-email", "patient_manager").await;
    let sales_id = seed_user(pool, "login-email", "sales").await;
    let manager = bearer(manager_id, "patient_manager");
    let sales = bearer(sales_id, "sales");

    let (api_url, fake) = start_fake_mail_api().await;
    let state = suite.state.clone().with_mailer(MailConfig {
        api_key: Some(SecretString::from("eu_live_test")),
        api_url: Some(api_url),
        from: Some("zugang@gmed-health.test".into()),
        reply_to: None,
        console_url: Some("https://console.gmed-health.test".into()),
    });
    let app = gmed_server::build_app_for_role_contract_tests(state).layer(Extension(ConnectInfo(
        SocketAddr::from(([127, 0, 0, 1], 41000)),
    )));

    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/leads",
        &manager,
        Some(json!({
            "first_name": "Olena",
            "last_name": "Mailtest",
            "email": "olena.mailtest@example.com",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let user_id = created["portal_account"]["user_id"]
        .as_str()
        .unwrap()
        .to_string();
    let password = created["portal_account"]["one_time_password"]
        .as_str()
        .unwrap()
        .to_string();
    // The wizard stores the language after creation.
    sqlx::query("UPDATE leads SET primary_language = 'ru' WHERE id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let path = format!("/api/v1/leads/{lead_id}/portal-login-email");

    let (status, info) = json_request(&app, "GET", &path, &manager, None).await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["available"], true);
    assert_eq!(info["can_send"], true);
    assert_eq!(info["lead_language"], "ru");
    assert_eq!(info["sent"], json!([]));

    // Sales creates leads but never handles the password.
    let (status, _) = json_request(
        &app,
        "POST",
        &path,
        &sales,
        Some(json!({ "user_id": user_id, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A password that is not the login's current one is not sent.
    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "user_id": user_id, "password": "Wrong-123-pass" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "portal_password_outdated");

    // A login of another lead is not reachable through this lead.
    let (status, _) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "user_id": sales_id, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(fake.received.lock().unwrap().is_empty());

    // The lead's language (Russian) is used when the dialog sends none.
    let (status, sent) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "user_id": user_id, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["sent_to"], "olena.mailtest@example.com");
    assert_eq!(sent["language"], "ru");
    assert_eq!(sent["replayed"], false);
    {
        let received = fake.received.lock().unwrap();
        assert_eq!(received.len(), 1);
        let (headers, message) = &received[0];
        assert_eq!(headers["authorization"], "Bearer eu_live_test");
        assert!(
            headers["idempotency-key"]
                .to_str()
                .unwrap()
                .starts_with("gmed-portal-login-")
        );
        assert_eq!(message["from"], "zugang@gmed-health.test");
        assert_eq!(message["to"], "olena.mailtest@example.com");
        assert_eq!(message["subject"], "Ваш доступ в портал пациента GMED");
        for part in ["text", "html"] {
            let content = message[part].as_str().unwrap();
            // The HTML part escapes the password (it may contain & or <).
            let shown = if part == "html" {
                gmed_server::mail::templates::escape_html(&password)
            } else {
                password.clone()
            };
            assert!(content.contains(&shown), "{part}");
            assert!(content.contains("https://console.gmed-health.test/login"));
            assert!(content.contains("Olena Mailtest"));
        }
    }

    // A second click with the same password and language sends nothing new.
    let (status, again) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "user_id": user_id, "password": password, "language": "ru" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["replayed"], true);
    assert_eq!(again["message_id"], sent["message_id"]);

    // In another language it is a new message.
    let (status, german) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "user_id": user_id, "password": password, "language": "de" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(german["language"], "de");
    assert_eq!(
        fake.received.lock().unwrap()[2].1["subject"],
        "Ihr Zugang zum GMED-Patientenportal"
    );

    let (_, info) = json_request(&app, "GET", &path, &manager, None).await;
    let log = info["sent"].as_array().unwrap();
    assert_eq!(log.len(), 2, "{info}");
    assert!(log.iter().all(|row| row["status"] == "sent"));
    assert_eq!(log[0]["language"], "de");
    let (_, list) = json_request(&app, "GET", "/api/v1/leads", &manager, None).await;
    let listed = list
        .as_array()
        .or_else(|| list["items"].as_array())
        .or_else(|| list["data"].as_array())
        .unwrap()
        .iter()
        .find(|lead| lead["id"] == lead_id.to_string())
        .unwrap()
        .clone();
    assert!(
        listed["portal_account"]["login_emailed_at"].is_string(),
        "{listed}"
    );
    // Three sends (the first, its repeat, the German one), three audit rows.
    support::wait_until("audit rows", || {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM audit_log WHERE action = 'send_lead_portal_login_email' AND entity_id = $1",
            )
            .bind(lead_id)
            .fetch_one(&pool)
            .await
            .unwrap()
                == 3
        }
    })
    .await;

    // Without the mail settings nothing is sent.
    let (status, body) = json_request(
        &suite.app,
        "POST",
        &path,
        &manager,
        Some(json!({ "user_id": user_id, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "mail_not_configured");

    // The log names addresses, so it goes with the purged lead.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/failed-flow"),
        &manager,
        Some(json!({ "resolution": "delete", "reason": "not_our_lead" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM portal_login_emails WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn the_delivery_status_is_read_back_from_the_provider_and_shown_with_the_login() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &suite.pool;
    let manager_id = seed_user(pool, "login-delivery", "patient_manager").await;
    let manager = bearer(manager_id, "patient_manager");

    let (api_url, fake) = start_fake_mail_api().await;
    let state = suite.state.clone().with_mailer(MailConfig {
        api_key: Some(SecretString::from("eu_live_test")),
        api_url: Some(api_url),
        from: Some("zugang@gmed-health.test".into()),
        reply_to: None,
        console_url: Some("https://console.gmed-health.test".into()),
    });
    let app = gmed_server::build_app_for_role_contract_tests(state.clone()).layer(Extension(
        ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 41002))),
    ));

    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/leads",
        &manager,
        Some(json!({
            "first_name": "Petro",
            "last_name": "Deliverytest",
            "email": "petro.deliverytest@example.com",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let path = format!("/api/v1/leads/{lead_id}/portal-login-email");
    let (status, sent) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({
            "user_id": created["portal_account"]["user_id"],
            "password": created["portal_account"]["one_time_password"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let message_id = sent["message_id"].as_str().unwrap().to_string();
    let lead_row = |list: &Value| {
        list.as_array()
            .or_else(|| list["items"].as_array())
            .or_else(|| list["data"].as_array())
            .unwrap()
            .iter()
            .find(|lead| lead["id"] == lead_id.to_string())
            .unwrap()
            .clone()
    };

    // Not checked yet: no status.
    let (_, list) = json_request(&app, "GET", "/api/v1/leads", &manager, None).await;
    assert!(lead_row(&list)["portal_account"]["login_email_delivery"].is_null());

    // The receiving server asks to try later: shown, checked again later.
    fake.statuses.lock().unwrap().insert(
        message_id.clone(),
        json!({ "id": message_id, "status": "deferred", "smtp_code": "451" }),
    );
    let outcome = gmed_server::mail::delivery::sync_due(&state).await;
    assert_eq!(outcome.changed, 1, "{outcome:?}");
    let (_, info) = json_request(&app, "GET", &path, &manager, None).await;
    assert_eq!(info["sent"][0]["delivery_status"], "deferred", "{info}");
    assert!(info["sent"][0]["delivery_updated_at"].is_string());
    // Checked a moment ago: not asked again in the same minute.
    assert_eq!(
        gmed_server::mail::delivery::sync_due(&state).await.checked,
        0
    );

    // `sent` (the receiving server took it) is checked again for a day; a
    // `sent` unchanged for a day is final (DEV audit 2026-10-23).
    fake.statuses.lock().unwrap().insert(
        message_id.clone(),
        json!({ "id": message_id, "status": "sent", "smtp_code": "250" }),
    );
    let settled = |pool: PgPool| async move {
        sqlx::query_scalar::<_, bool>(
            "SELECT delivery_final FROM portal_login_emails WHERE lead_id = $1",
        )
        .bind(lead_id)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    sqlx::query("UPDATE portal_login_emails SET delivery_checked_at = NULL WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        gmed_server::mail::delivery::sync_due(&state).await.changed,
        1
    );
    assert!(!settled(pool.clone()).await);
    sqlx::query(
        "UPDATE portal_login_emails SET delivery_checked_at = NULL, delivery_updated_at = now() - interval '25 hours' WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(
        gmed_server::mail::delivery::sync_due(&state).await.checked,
        1
    );
    assert!(settled(pool.clone()).await);
    // (The fixture goes on with a late bounce: reopen the check.)
    sqlx::query("UPDATE portal_login_emails SET delivery_final = false WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();

    // Then the address bounces for good.
    fake.statuses.lock().unwrap().insert(
        message_id.clone(),
        json!({ "id": message_id, "status": "bounced", "smtp_code": "550" }),
    );
    sqlx::query("UPDATE portal_login_emails SET delivery_checked_at = NULL WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        gmed_server::mail::delivery::sync_due(&state).await.changed,
        1
    );
    let (_, list) = json_request(&app, "GET", "/api/v1/leads", &manager, None).await;
    assert_eq!(
        lead_row(&list)["portal_account"]["login_email_delivery"],
        "bounced"
    );
    let (final_, smtp_code): (bool, Option<String>) = sqlx::query_as(
        "SELECT delivery_final, smtp_code FROM portal_login_emails WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(final_);
    assert_eq!(smtp_code.as_deref(), Some("550"));
    // The manager who sent it is told once, without the address.
    let notices: Vec<(Uuid, Option<String>, Option<Value>)> = sqlx::query_as(
        "SELECT user_id, body, params FROM user_notifications
         WHERE kind = 'login_email_undelivered' AND entity_type = 'lead' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].0, manager_id);
    assert_eq!(
        notices[0].2,
        Some(json!({ "email": "login", "delivery_status": "bounced" }))
    );
    assert!(
        !notices[0]
            .1
            .clone()
            .unwrap_or_default()
            .contains("deliverytest"),
        "{notices:?}"
    );

    // A settled message is never asked about again.
    sqlx::query("UPDATE portal_login_emails SET delivery_checked_at = NULL WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let asked = fake.status_requests.lock().unwrap().len();
    assert_eq!(
        gmed_server::mail::delivery::sync_due(&state).await.checked,
        0
    );
    assert_eq!(fake.status_requests.lock().unwrap().len(), asked);

    // The bounce is audited (without the address).
    support::wait_until("undelivered audit row", || {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM audit_log WHERE action = 'portal_login_email_undelivered' AND entity_id = $1",
            )
            .bind(lead_id)
            .fetch_one(&pool)
            .await
            .unwrap()
                == 1
        }
    })
    .await;

    // A message the provider does not know is settled as unknown.
    let (status, again) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({
            "user_id": created["portal_account"]["user_id"],
            "password": created["portal_account"]["one_time_password"],
            "language": "en",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    gmed_server::mail::delivery::sync_due(&state).await;
    let (_, info) = json_request(&app, "GET", &path, &manager, None).await;
    assert_eq!(info["sent"][0]["delivery_status"], "unknown", "{info}");
    assert_eq!(info["sent"][1]["delivery_status"], "bounced", "{info}");

    // Every message records the provider it went through; a message of an
    // earlier provider is never sent to the current one's status endpoint
    // (migration 20261116150005).
    let providers: Vec<String> = sqlx::query_scalar(
        "SELECT provider FROM portal_login_emails WHERE lead_id = $1 ORDER BY created_at",
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(providers, ["eusend", "eusend"]);
    sqlx::query(
        "UPDATE portal_login_emails
         SET provider = 'earlier', delivery_final = false, delivery_checked_at = NULL
         WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let asked = fake.status_requests.lock().unwrap().len();
    gmed_server::mail::delivery::sync_due(&state).await;
    assert_eq!(fake.status_requests.lock().unwrap().len(), asked);
}

#[tokio::test]
async fn the_api_connections_page_saves_the_key_encrypted_over_the_environment() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &suite.pool;
    let ceo_id = seed_user(pool, "mail-connection", "ceo").await;
    let manager_id = seed_user(pool, "mail-connection", "patient_manager").await;
    let ceo = bearer(ceo_id, "ceo");
    let manager = bearer(manager_id, "patient_manager");

    let (api_url, fake) = start_fake_mail_api().await;
    let state = suite.state.clone().with_mailer(MailConfig {
        api_key: Some(SecretString::from("eu_live_envkey0000")),
        api_url: Some(api_url),
        from: Some("env@gmed-health.test".into()),
        reply_to: None,
        console_url: Some("https://console.gmed-health.test".into()),
    });
    let app = gmed_server::build_app_for_role_contract_tests(state).layer(Extension(ConnectInfo(
        SocketAddr::from(([127, 0, 0, 1], 41001)),
    )));

    // Only the roles of the API connections page.
    let (status, _) = json_request(&app, "GET", "/api/v1/mail/connection", &manager, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, info) = json_request(&app, "GET", "/api/v1/mail/connection", &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["source"], "environment");
    assert_eq!(info["configured"], true);
    assert_eq!(info["sender"], "env@gmed-health.test");
    assert_eq!(info["key_hint"], "…0000");

    // Without a saved key the key is required; a wrong key shape is refused.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection",
        &ceo,
        Some(json!({ "sender": "zugang@gmed-health.test" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "mail_api_key_required");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection",
        &ceo,
        Some(json!({ "api_key": "sk_live_wrong", "sender": "zugang@gmed-health.test" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "mail_api_key_invalid");

    let (status, info) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection",
        &ceo,
        Some(json!({
            "api_key": "eu_live_dbkeyAB12",
            "sender": " Zugang@GMED-health.test ",
            "reply_to": "info@gmed-health.test",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["source"], "database");
    assert_eq!(info["sender"], "zugang@gmed-health.test");
    assert_eq!(info["reply_to"], "info@gmed-health.test");
    assert_eq!(info["key_hint"], "…AB12");
    assert!(!info.to_string().contains("eu_live_dbkeyAB12"));
    let ciphertext: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM mail_provider_connection")
        .fetch_one(pool)
        .await
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&ciphertext).contains("dbkeyAB12"),
        "the key is stored encrypted"
    );

    // The test letter goes out with the saved key, to the signed-in user.
    let (status, sent) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection/test",
        &ceo,
        Some(json!({ "language": "ru" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["sent_to"], "mail-connection-ceo@example.com");
    {
        let received = fake.received.lock().unwrap();
        let (headers, message) = received.last().unwrap();
        assert_eq!(headers["authorization"], "Bearer eu_live_dbkeyAB12");
        assert_eq!(message["from"], "zugang@gmed-health.test");
        assert_eq!(message["reply_to"], "info@gmed-health.test");
        assert_eq!(message["subject"], "GMED: тестовое письмо");
    }

    // Changing only the sender keeps the saved key.
    let (status, info) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection",
        &ceo,
        Some(json!({ "sender": "portal@gmed-health.test" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["key_hint"], "…AB12");
    assert_eq!(info["reply_to"], Value::Null);
    let (status, _) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection/test",
        &ceo,
        Some(json!({ "to": "someone@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    {
        let received = fake.received.lock().unwrap();
        let (headers, message) = received.last().unwrap();
        assert_eq!(headers["authorization"], "Bearer eu_live_dbkeyAB12");
        assert_eq!(message["from"], "portal@gmed-health.test");
        assert_eq!(message["to"], "someone@example.com");
    }

    // Disconnecting switches e-mail off, also over the key in the environment.
    let (status, info) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection/disconnect",
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["source"], "disconnected");
    assert_eq!(info["configured"], false);
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection/test",
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "mail_not_configured");
    assert_eq!(info["reason_code"], "mail_disconnected");
    assert_eq!(info["sender"], Value::Null);

    // A key of the earlier provider is refused.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection",
        &ceo,
        Some(json!({ "api_key": "tx_live_oldkey1234", "sender": "zugang@gmed-health.test" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "mail_api_key_invalid");

    // The state the provider change left behind (migration 20261116150005):
    // switched off without a key, sender and reply-to kept for the form.
    sqlx::query(
        "UPDATE mail_provider_connection
         SET enabled = false, sender = 'zugang@gmed-health.test',
             reply_to = 'info@gmed-health.test', revision = gen_random_uuid()",
    )
    .execute(pool)
    .await
    .unwrap();
    let (status, info) = json_request(&app, "GET", "/api/v1/mail/connection", &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["provider"], "eusend");
    assert_eq!(info["source"], "disconnected");
    assert_eq!(info["configured"], false);
    assert_eq!(info["reason_code"], "mail_api_key_missing");
    assert_eq!(info["sender"], "zugang@gmed-health.test");
    assert_eq!(info["reply_to"], "info@gmed-health.test");
    assert_eq!(info["key_hint"], Value::Null);
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection",
        &ceo,
        Some(json!({ "sender": "zugang@gmed-health.test" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "mail_api_key_required");
    let (status, info) = json_request(
        &app,
        "POST",
        "/api/v1/mail/connection",
        &ceo,
        Some(json!({
            "api_key": "eu_test_newkeyCD34",
            "sender": "zugang@gmed-health.test",
            "reply_to": "info@gmed-health.test",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["configured"], true);
    assert_eq!(info["key_hint"], "…CD34");
}

/// The provider took the first message but its answer was lost, so that try is on
/// record as failed. The repeat click is a replay of the accepted message: it
/// is logged as sent then, so staff see it went out and its delivery is
/// followed. A replay of a message already on record stays a single row.
#[tokio::test]
async fn a_replay_of_a_message_logged_as_failed_is_logged_as_sent() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &suite.pool;
    let tag = Uuid::new_v4().simple().to_string();
    let manager_id = seed_user(pool, &format!("login-replay-{tag}"), "patient_manager").await;
    let manager = bearer(manager_id, "patient_manager");
    let (api_url, _fake) = start_fake_mail_api().await;
    let state = suite.state.clone().with_mailer(MailConfig {
        api_key: Some(SecretString::from("eu_live_test")),
        api_url: Some(api_url),
        from: Some("zugang@gmed-health.test".into()),
        reply_to: None,
        console_url: Some("https://console.gmed-health.test".into()),
    });
    let app = gmed_server::build_app_for_role_contract_tests(state).layer(Extension(ConnectInfo(
        SocketAddr::from(([127, 0, 0, 1], 41003)),
    )));
    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/leads",
        &manager,
        Some(json!({
            "first_name": "Iryna",
            "last_name": "Replaytest",
            "email": format!("iryna.replay.{tag}@example.com"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let send = json!({
        "user_id": created["portal_account"]["user_id"],
        "password": created["portal_account"]["one_time_password"],
        "language": "de",
    });
    let path = format!("/api/v1/leads/{lead_id}/portal-login-email");
    let (status, first) = json_request(&app, "POST", &path, &manager, Some(send.clone())).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    // As if the answer of that first try had been lost.
    sqlx::query(
        r#"UPDATE portal_login_emails
           SET status = 'failed', provider_message_id = NULL, error_code = 'mail_request'
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();

    let (status, again) = json_request(&app, "POST", &path, &manager, Some(send.clone())).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["replayed"], true);
    let (status, third) = json_request(&app, "POST", &path, &manager, Some(send)).await;
    assert_eq!(status, StatusCode::OK, "{third}");
    assert_eq!(third["replayed"], true);
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        r#"SELECT status, provider_message_id FROM portal_login_emails
           WHERE lead_id = $1 ORDER BY created_at, status"#,
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    let sent: Vec<_> = rows.iter().filter(|(status, _)| status == "sent").collect();
    assert_eq!(sent.len(), 1, "{rows:?}");
    assert_eq!(
        sent[0].1.as_deref(),
        first["message_id"].as_str(),
        "{rows:?}"
    );
    assert_eq!(rows.len(), 2, "{rows:?}");
}

/// The reminder to the lead three days before the 14-day deletion (owner
/// decision 2026-10-24): once, in the lead's language, to the own login; for
/// a minor to the parent with access in the parent's language; never for a
/// lead the sweep would not delete; a bounce is told to the lead's staff.
#[tokio::test]
async fn the_lead_is_reminded_once_before_the_deletion() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &suite.pool;
    let tag = Uuid::new_v4().simple().to_string();
    let manager_id = seed_user(pool, &format!("reminder-{tag}"), "patient_manager").await;
    let manager = bearer(manager_id, "patient_manager");
    let (api_url, fake) = start_fake_mail_api().await;
    let state = suite.state.clone().with_mailer(MailConfig {
        api_key: Some(SecretString::from("eu_live_test")),
        api_url: Some(api_url),
        from: Some("zugang@gmed-health.test".into()),
        reply_to: None,
        console_url: Some("https://console.gmed-health.test".into()),
    });
    let app = gmed_server::build_app_for_role_contract_tests(state.clone()).layer(Extension(
        ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 41005))),
    ));
    let policy = gmed_server::routes::leads::UnqualifiedLeadRetention {
        days: 14,
        effective_at: chrono::Utc::now() - chrono::Duration::days(90),
    };
    let create = |first: &'static str| {
        let app = app.clone();
        let manager = manager.clone();
        let email = format!("{}.{tag}@example.com", first.to_lowercase());
        async move {
            let (status, created) = json_request(
                &app,
                "POST",
                "/api/v1/leads",
                &manager,
                Some(json!({ "first_name": first, "last_name": "Remindertest", "email": email })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{created}");
            let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
            (lead_id, email)
        }
    };
    let (adult, adult_email) = create("Olha").await;
    let (signed, _) = create("Petra").await;
    let (minor, minor_email) = create("Mila").await;
    sqlx::query(
        "UPDATE leads SET created_at = now() - interval '12 days', primary_language = 'ru'
         WHERE id = ANY($1)",
    )
    .bind(vec![adult, signed, minor])
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE leads SET compliance_status = 'signed' WHERE id = $1")
        .bind(signed)
        .execute(pool)
        .await
        .unwrap();
    // The minor's request: the mother has access and chose English.
    let contact_id = Uuid::new_v4();
    let parent_email = format!("mother.{tag}@example.com");
    sqlx::query(
        "UPDATE leads SET date_of_birth = (CURRENT_DATE - INTERVAL '10 years')::date,
                trusted_contacts = $2
         WHERE id = $1",
    )
    .bind(minor)
    .bind(json!([{ "id": contact_id, "name": "Maria Remindertest", "relation": "mother", "email": parent_email }]))
    .execute(pool)
    .await
    .unwrap();
    let (status, issued) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{minor}/portal-guardians"),
        &manager,
        Some(json!({ "trusted_contact_id": contact_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let parent_id: Uuid = issued["user_id"].as_str().unwrap().parse().unwrap();
    sqlx::query("UPDATE users SET preferred_language = 'en' WHERE id = $1")
        .bind(parent_id)
        .execute(pool)
        .await
        .unwrap();

    let leads = [adult, signed, minor];
    let report = gmed_server::routes::leads::purge_unqualified_leads(
        &state,
        policy,
        chrono::Utc::now(),
        Some(&leads),
    )
    .await
    .unwrap();
    assert_eq!(report.reminded, 2, "{report:?}");
    // The date in the e-mail is the day the sweep really deletes: created 12
    // days ago, the lead was warned by this sweep, so three days after the
    // warning — the same day the staff notice names (QA 2026-10-24, D-2).
    let day = gmed_server::app_time::date_of(
        sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "SELECT GREATEST(created_at + interval '14 days',
                             retention_warning_sent_at + interval '3 days')
             FROM leads WHERE id = $1",
        )
        .bind(adult)
        .fetch_one(pool)
        .await
        .unwrap(),
    )
    .format("%d.%m.%Y")
    .to_string();
    let sent: Vec<Value> = fake
        .received
        .lock()
        .unwrap()
        .iter()
        .map(|(_, message)| message.clone())
        .collect();
    let to = |address: &str| {
        sent.iter()
            .filter(|message| message["to"] == address)
            .cloned()
            .collect::<Vec<_>>()
    };
    let lead_mail = to(&adult_email);
    assert_eq!(lead_mail.len(), 1, "{sent:?}");
    assert_eq!(lead_mail[0]["subject"], "Напоминание: ваша заявка в GMED");
    let text = lead_mail[0]["text"].as_str().unwrap();
    assert!(text.contains(&day), "{text}");
    assert!(
        text.contains("https://console.gmed-health.test/login"),
        "{text}"
    );
    assert!(text.contains("Olha Remindertest"), "{text}");
    // The minor gets nothing; the mother gets it in English.
    assert!(to(&minor_email).is_empty(), "{sent:?}");
    let parent_mail = to(&parent_email);
    assert_eq!(parent_mail.len(), 1, "{sent:?}");
    assert_eq!(parent_mail[0]["subject"], "Reminder: your request to GMED");
    assert!(
        parent_mail[0]["text"]
            .as_str()
            .unwrap()
            .contains("for your child")
    );
    // Nothing for the signed request.
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT lead_id, audience, language, status FROM lead_retention_reminder_emails
         WHERE lead_id = ANY($1) ORDER BY audience",
    )
    .bind(leads.to_vec())
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (minor, "guardian".into(), "en".into(), "sent".into()),
            (adult, "lead".into(), "ru".into(), "sent".into()),
        ]
    );
    let marked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM leads WHERE id = ANY($1) AND retention_reminder_sent_at IS NOT NULL",
    )
    .bind(leads.to_vec())
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(marked, 2);

    // A second sweep sends nothing again.
    let before = fake.received.lock().unwrap().len();
    let again = gmed_server::routes::leads::purge_unqualified_leads(
        &state,
        policy,
        chrono::Utc::now(),
        Some(&leads),
    )
    .await
    .unwrap();
    assert_eq!(again.reminded, 0);
    assert_eq!(fake.received.lock().unwrap().len(), before);

    // The lead's reminder bounces: the lead's staff are told once.
    let message_id: String = sqlx::query_scalar(
        "SELECT provider_message_id FROM lead_retention_reminder_emails WHERE lead_id = $1",
    )
    .bind(adult)
    .fetch_one(pool)
    .await
    .unwrap();
    fake.statuses.lock().unwrap().insert(
        message_id.clone(),
        json!({ "id": message_id, "status": "bounced", "smtp_code": "550" }),
    );
    for _ in 0..20 {
        gmed_server::mail::delivery::sync_due(&state).await;
        let status: Option<String> = sqlx::query_scalar(
            "SELECT delivery_status FROM lead_retention_reminder_emails WHERE lead_id = $1",
        )
        .bind(adult)
        .fetch_one(pool)
        .await
        .unwrap();
        if status.as_deref() == Some("bounced") {
            break;
        }
    }
    let told: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM user_notifications
         WHERE kind = 'retention_reminder_email_undelivered' AND entity_id = $1",
    )
    .bind(adult)
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(told.contains(&manager_id), "{told:?}");
}

/// A parent's sign-in e-mail uses the parent's own language when known (the
/// portal language the parent chose), else the child's request language.
#[tokio::test]
async fn a_parent_s_login_e_mail_defaults_to_the_parent_s_language() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = &suite.pool;
    let tag = Uuid::new_v4().simple().to_string();
    let manager_id = seed_user(pool, &format!("login-parent-{tag}"), "patient_manager").await;
    let manager = bearer(manager_id, "patient_manager");
    let (api_url, fake) = start_fake_mail_api().await;
    let state = suite.state.clone().with_mailer(MailConfig {
        api_key: Some(SecretString::from("eu_live_test")),
        api_url: Some(api_url),
        from: Some("zugang@gmed-health.test".into()),
        reply_to: None,
        console_url: Some("https://console.gmed-health.test".into()),
    });
    let app = gmed_server::build_app_for_role_contract_tests(state).layer(Extension(ConnectInfo(
        SocketAddr::from(([127, 0, 0, 1], 41004)),
    )));
    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/leads",
        &manager,
        Some(json!({
            "first_name": "Kira",
            "last_name": "Parenttest",
            "email": format!("kira.parent.{tag}@example.com"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let contact_id = Uuid::new_v4();
    let parent_email = format!("parent.{tag}@example.com");
    sqlx::query(
        "UPDATE leads SET primary_language = 'uk',
                date_of_birth = (CURRENT_DATE - INTERVAL '10 years')::date,
                trusted_contacts = $2
         WHERE id = $1",
    )
    .bind(lead_id)
    .bind(json!([{ "id": contact_id, "name": "Oksana Parenttest", "relation": "mother", "email": parent_email }]))
    .execute(pool)
    .await
    .unwrap();
    let (status, issued) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/portal-guardians"),
        &manager,
        Some(json!({ "trusted_contact_id": contact_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let parent_id: Uuid = issued["user_id"].as_str().unwrap().parse().unwrap();
    let password = issued["one_time_password"].as_str().unwrap().to_string();
    let path = format!("/api/v1/leads/{lead_id}/portal-login-email");
    let parent_path = format!("{path}?user_id={parent_id}");

    // Nothing known about the parent: the request's language. A Ukrainian
    // one stored before reads as none, so German (owner 2026-12-09, QA T9-15).
    let (_, info) = json_request(&app, "GET", &parent_path, &manager, None).await;
    assert_eq!(info["default_language"], "de", "{info}");
    assert_eq!(info["lead_language"], "de", "{info}");
    // A Ukrainian portal language of the parent is none either.
    sqlx::query("UPDATE users SET preferred_language = 'uk' WHERE id = $1")
        .bind(parent_id)
        .execute(pool)
        .await
        .unwrap();
    let (_, info) = json_request(&app, "GET", &parent_path, &manager, None).await;
    assert_eq!(info["default_language"], "de", "{info}");

    // The parent chose Russian for the portal: that is the default now.
    sqlx::query("UPDATE users SET preferred_language = 'ru' WHERE id = $1")
        .bind(parent_id)
        .execute(pool)
        .await
        .unwrap();
    let (_, info) = json_request(&app, "GET", &parent_path, &manager, None).await;
    assert_eq!(info["default_language"], "ru", "{info}");
    assert_eq!(info["lead_language"], "de", "{info}");
    // Without the login, or for a login that is not a parent's: the request's.
    let (_, info) = json_request(&app, "GET", &path, &manager, None).await;
    assert_eq!(info["default_language"], "de", "{info}");
    let other_path = format!("{path}?user_id={manager_id}");
    let (_, info) = json_request(&app, "GET", &other_path, &manager, None).await;
    assert_eq!(info["default_language"], "de", "{info}");

    // A send without a language goes out in the parent's.
    let (status, sent) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "user_id": parent_id, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["language"], "ru", "{sent}");
    assert_eq!(
        fake.received.lock().unwrap().last().unwrap().1["subject"],
        "Ваш доступ в портал пациента GMED"
    );
}
