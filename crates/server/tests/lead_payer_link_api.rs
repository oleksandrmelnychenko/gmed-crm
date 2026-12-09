//! Integration tests for the payer's own link (owner spec "Patientenformular",
//! section 10, phase 3a): sending, resending and revoking the link, the
//! e-mail code and the session, the questionnaire with its validation, the
//! payer's uploads, the check level, the submit with the adoption into the
//! declaration, the resets and the purge. A local stand-in for the eusend
//! API records what would have been sent. Every request carries a peer
//! address of its own, so the tight limiter of the link never interferes.
//! Synthetic data only.

use crate::support;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
use gmed_server::config::MailConfig;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const PDF: &[u8] = b"%PDF-1.4\n% synthetic payer upload\n%%EOF\n";
const OPEN: &str = "/api/v1/public/payer-link";
const CODE: &str = "/api/v1/public/payer-link/code";
const VERIFY: &str = "/api/v1/public/payer-link/verify";
const QUESTIONNAIRE: &str = "/api/v1/public/payer-link/questionnaire";
const CONSENT: &str = "/api/v1/public/payer-link/consent";
const IDENTITY: &str = "/api/v1/public/payer-link/identity-document";
const FUNDS: &str = "/api/v1/public/payer-link/funds-proof";
const SUBMIT: &str = "/api/v1/public/payer-link/submit";
const REGISTER_EXTRACT: &str = "/api/v1/public/payer-link/register-extract";

static NEXT_PEER: AtomicU32 = AtomicU32::new(1);

/// A peer address of its own for every request.
fn peer() -> ConnectInfo<SocketAddr> {
    let n = NEXT_PEER.fetch_add(1, Ordering::Relaxed);
    ConnectInfo(SocketAddr::from((
        [10, (n >> 16) as u8, (n >> 8) as u8, n as u8],
        40000,
    )))
}

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

/// What the stand-in eusend API received; `fail` answers 503.
#[derive(Clone, Default)]
struct FakeMailApi {
    received: Arc<Mutex<Vec<Value>>>,
    accepted: Arc<Mutex<HashMap<String, String>>>,
    fail: Arc<AtomicBool>,
    /// The delivery status reported per message id (`GET /emails/{id}`).
    statuses: Arc<Mutex<HashMap<String, Value>>>,
}

async fn fake_status(
    State(fake): State<FakeMailApi>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> axum::response::Response {
    match fake.statuses.lock().unwrap().get(&id) {
        Some(status) => axum::Json(status.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn fake_send(
    State(fake): State<FakeMailApi>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> axum::response::Response {
    if fake.fail.load(Ordering::SeqCst) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [("Retry-After", "0")],
            "busy",
        )
            .into_response();
    }
    let key = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    fake.received
        .lock()
        .unwrap()
        .push(serde_json::from_slice(&body).unwrap());
    let mut accepted = fake.accepted.lock().unwrap();
    let id = format!("email_{}", accepted.len() + 1);
    accepted.insert(key, id.clone());
    (StatusCode::CREATED, axum::Json(json!({ "id": id }))).into_response()
}

async fn start_fake_mail_api() -> (String, FakeMailApi) {
    let fake = FakeMailApi::default();
    let router = Router::new()
        .route("/emails", post(fake_send))
        .route("/emails/{id}", axum::routing::get(fake_status))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (format!("http://{address}"), fake)
}

struct PayerApp {
    suite: support::TestSuiteContext,
    app: Router,
    fake: FakeMailApi,
    users: Vec<(&'static str, Uuid)>,
    /// The state with the stand-in mailer, for the delivery sync.
    state: gmed_server::state::AppState,
}

impl PayerApp {
    fn staff(&self, role: &str) -> String {
        let (_, id) = self
            .users
            .iter()
            .find(|(name, _)| *name == role)
            .unwrap_or_else(|| panic!("unexpected role {role}"));
        bearer(*id, role)
    }

    fn manager(&self) -> String {
        self.staff("patient_manager")
    }

    fn pool(&self) -> &PgPool {
        &self.suite.pool
    }

    /// The text parts the stand-in received, oldest first.
    fn texts(&self) -> Vec<String> {
        self.fake
            .received
            .lock()
            .unwrap()
            .iter()
            .map(|message| message["text"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The token of the newest invitation.
    fn last_token(&self) -> String {
        let text = self
            .texts()
            .into_iter()
            .rev()
            .find(|text| text.contains("/payer#"))
            .expect("an invitation");
        let start = text.find("/payer#").unwrap() + "/payer#".len();
        text[start..start + 64].to_string()
    }

    /// The newest code.
    fn last_code(&self) -> String {
        self.texts()
            .into_iter()
            .rev()
            .find_map(|text| {
                text.lines().find_map(|line| {
                    let (_, code) = line.rsplit_once(": ")?;
                    (code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit()))
                        .then(|| code.to_string())
                })
            })
            .expect("a code e-mail")
    }
}

async fn payer_app() -> Option<PayerApp> {
    let suite = support::suite_context(TEST_SECRET).await?;
    let mut users = Vec::new();
    for role in [
        "patient_manager",
        "sales",
        "ceo_assistant",
        "billing",
        "concierge",
        "ceo",
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (email, password_hash, name, role) VALUES ($1, 'x', $2, $3) RETURNING id",
        )
        .bind(format!("payer-link-{role}-{}@example.com", Uuid::new_v4().simple()))
        .bind(format!("{role} payer link"))
        .bind(role)
        .fetch_one(&suite.pool)
        .await
        .unwrap();
        users.push((role, id));
    }
    let (api_url, fake) = start_fake_mail_api().await;
    let state = suite.state.clone().with_mailer(MailConfig {
        api_key: Some(SecretString::from("eu_live_test")),
        api_url: Some(api_url),
        from: Some("zugang@gmed-health.test".into()),
        reply_to: None,
        console_url: Some("https://console.gmed-health.test".into()),
    });
    let app = gmed_server::build_app_for_role_contract_tests(state.clone());
    Some(PayerApp {
        suite,
        app,
        fake,
        users,
        state,
    })
}

async fn call(app: &PayerApp, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let mut request = request;
    request.extensions_mut().insert(peer());
    let response = app.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

/// A request with a bearer (staff or a cabinet login).
async fn with_login(
    app: &PayerApp,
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
    let (status, _, body) = call(app, request).await;
    (status, body)
}

/// A request of the payer: token and session in their headers, never in
/// the URL.
async fn as_payer(
    app: &PayerApp,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("Content-Type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(match body {
            Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let (status, _, body) = call(app, request).await;
    (status, body)
}

async fn payer_upload(
    app: &PayerApp,
    path: &str,
    token: &str,
    session: &str,
    file_name: &str,
) -> (StatusCode, Value) {
    let boundary = format!("----gmed-boundary-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/pdf\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(PDF);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("X-Payer-Link", token)
        .header("X-Payer-Session", session)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let (status, _, body) = call(app, request).await;
    (status, body)
}

fn viktor() -> Value {
    json!({
        "payer_kind": "third_party",
        "payer_type": "person",
        "first_name": "Viktor",
        "last_name": "Zahler",
        "date_of_birth": "1970-05-01",
        "citizenships": ["AT"],
        "relationship_kind": "friend",
        "email": "viktor.zahler@example.com",
        "contact_consent": true
    })
}

/// A lead whose request was sent, with its own login; returns the lead and
/// the login's bearer.
async fn lead(app: &PayerApp, tag: &str) -> (Uuid, String) {
    let (status, created) = with_login(
        app,
        "POST",
        "/api/v1/leads",
        &app.manager(),
        Some(json!({
            "first_name": "Mia",
            "last_name": "Muster",
            "email": format!("mia.{tag}.{}@example.com", Uuid::new_v4().simple()),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let user_id: Uuid = created["portal_account"]["user_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    // The lead fills the request in the cabinet and sends it.
    fill_mode(app, lead_id, "patient").await;
    (lead_id, bearer(user_id, "patient"))
}

/// Step 1 of the wizard: "the patient fills it in" or "Заполняю сам".
async fn fill_mode(app: &PayerApp, lead_id: Uuid, mode: &str) {
    let (status, body) = with_login(
        app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/portal-intake/fill-mode"),
        &app.manager(),
        Some(json!({ "mode": mode })),
    )
    .await;
    assert!(status.is_success(), "{status} {body}");
}

async fn submit_request(app: &PayerApp, lead_id: Uuid) {
    // Sent after the consent it carries: a wall clock stepped back between
    // the two must not make the consent look newer than the request.
    sqlx::query(
        r#"UPDATE leads
           SET portal_submitted_at = GREATEST(
               clock_timestamp(),
               (SELECT contact_consent_at FROM lead_payer_declarations WHERE lead_id = $1))
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
}

/// Names the payer from the cabinet. On a sent request that takes a request
/// reopened for it (QA 2026-10-31: a sent form keeps the payer): the send
/// stays recorded afterwards.
async fn name_payer(app: &PayerApp, lead_id: Uuid, patient: &str, payer: Value) {
    let sent: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT portal_submitted_at FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_one(app.pool())
            .await
            .unwrap();
    sqlx::query("UPDATE leads SET portal_submitted_at = NULL WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    // Another payer in place of one with a link or answers is the person's
    // confirmed choice, as the cabinet sends it after its dialog (release QA
    // 2026-11-11, F2); the first naming ignores the key.
    let mut payer = payer;
    payer["payer_replacement_confirmed"] = json!(true);
    let (status, body) = with_login(
        app,
        "POST",
        &format!("/api/v1/me/lead-requests/{lead_id}/payer"),
        patient,
        Some(payer),
    )
    .await;
    sqlx::query("UPDATE leads SET portal_submitted_at = $2 WHERE id = $1")
        .bind(lead_id)
        .bind(sent)
        .execute(app.pool())
        .await
        .unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// A sent request whose third party is Viktor Zahler.
async fn lead_with_payer(app: &PayerApp, tag: &str) -> (Uuid, String) {
    let (lead_id, patient) = lead(app, tag).await;
    name_payer(app, lead_id, &patient, viktor()).await;
    submit_request(app, lead_id).await;
    (lead_id, patient)
}

async fn send_link(app: &PayerApp, lead_id: Uuid, body: Value) -> (String, Value) {
    let (status, sent) = with_login(
        app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    (app.last_token(), sent)
}

/// Code and verification: the session secret.
async fn open_session(app: &PayerApp, token: &str) -> String {
    let (status, body) = as_payer(app, "POST", CODE, &[("X-Payer-Link", token)], None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let code = app.last_code();
    let (status, verified) = as_payer(
        app,
        "POST",
        VERIFY,
        &[("X-Payer-Link", token)],
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    verified["session"].as_str().unwrap().to_string()
}

async fn consent(app: &PayerApp, token: &str, session: &str) {
    let (status, body) = as_payer(
        app,
        "POST",
        CONSENT,
        &[("X-Payer-Link", token), ("X-Payer-Session", session)],
        Some(json!({ "acknowledged": true, "contact_channels": ["email"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn patch(app: &PayerApp, token: &str, session: &str, body: Value) -> (StatusCode, Value) {
    as_payer(
        app,
        "POST",
        QUESTIONNAIRE,
        &[("X-Payer-Link", token), ("X-Payer-Session", session)],
        Some(body),
    )
    .await
}

/// Everything a person states for the submit except the files. The link
/// prefills what the lead entered about the payer (owner 2026-10-10); what
/// the payer states here replaces it.
fn person_answers() -> Value {
    json!({
        "salutation": "mr",
        "date_of_birth": "1970-05-01",
        "citizenships": ["AT"],
        "birth_place": "Graz",
        "birth_country": "AT",
        "street": "Ringstraße 9",
        "zip": "1010",
        "city": "Wien",
        "country": "AT",
        "habitual_residence_country": "AT",
        "id_document_type": "passport",
        "id_document_number": "P1234567",
        "id_issuing_authority": "BH Wien",
        "id_issuing_country": "AT",
        "id_valid_until": "2099-12-31",
        "relationship_kind": "other",
        "relationship": "Onkel",
        "occupation": "Kaufmann",
        "funds_sources": ["savings"],
        "pep_self": false,
        "pep_related": false,
        "high_risk_country": false,
        "sanctions_links": false,
        "payment_method": "bank_transfer",
        "account_country": "AT",
        "account_holder": "Viktor Zahler",
        "bank_name": "Beispielbank",
        "via_third_party": false
    })
}

async fn active_links(pool: &PgPool, lead_id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM lead_payer_links WHERE lead_id = $1 AND revoked_at IS NULL",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn audit_contexts(pool: &PgPool, action: &str, lead_id: Uuid) -> Vec<(Option<Uuid>, Value)> {
    sqlx::query_as(
        r#"SELECT user_id, context FROM audit_log
           WHERE action = $1 AND (entity_id = $2 OR context->>'lead_id' = $2::text)
           ORDER BY created_at"#,
    )
    .bind(action)
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn staff_send_the_link_only_through_the_gate_and_resend_or_revoke_it() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, patient) = lead(&app, "gate").await;
    let path = format!("/api/v1/leads/{lead_id}/payer-link");

    // Nobody named yet, nothing sent.
    let (status, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert!(info["mode"].is_null(), "{info}");
    assert_eq!(info["blocked_reason"], "request_not_submitted", "{info}");
    assert_eq!(info["can_send"], false);
    assert_eq!(info["mail_available"], true);
    assert!(info["link"].is_null());
    assert!(info["questionnaire"].is_null());
    // No amount asks for the proof of funds any more (owner rule 2026-10-07).
    assert!(info.get("funds_proof_threshold_eur").is_none(), "{info}");
    let (status, refused) = with_login(&app, "POST", &path, &app.manager(), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "request_not_submitted");

    // The gate, reason by reason.
    submit_request(&app, lead_id).await;
    name_payer(
        &app,
        lead_id,
        &patient,
        json!({ "payer_kind": "self", "acts_on_own_account": true }),
    )
    .await;
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["blocked_reason"], "no_third_party", "{info}");
    let mut without_consent = viktor();
    without_consent["contact_consent"] = json!(false);
    name_payer(&app, lead_id, &patient, without_consent).await;
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["mode"], "link", "{info}");
    assert_eq!(info["blocked_reason"], "contact_consent_missing", "{info}");
    let mut without_email = viktor();
    without_email["email"] = Value::Null;
    name_payer(&app, lead_id, &patient, without_email).await;
    submit_request(&app, lead_id).await;
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["blocked_reason"], "payer_email_missing", "{info}");
    name_payer(&app, lead_id, &patient, viktor()).await;
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert!(info["blocked_reason"].is_null(), "{info}");
    assert_eq!(info["can_send"], true, "{info}");

    // Who may: everybody who works leads reads and sends; the CEO Assistant
    // only reads; Billing and the concierge neither.
    for role in ["billing", "concierge"] {
        let (status, _) = with_login(&app, "GET", &path, &app.staff(role), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}");
    }
    let (status, assistant) =
        with_login(&app, "GET", &path, &app.staff("ceo_assistant"), None).await;
    assert_eq!(status, StatusCode::OK, "{assistant}");
    assert_eq!(assistant["can_send"], false, "{assistant}");
    for write in [path.clone(), format!("{path}/revoke")] {
        let (status, _) = with_login(
            &app,
            "POST",
            &write,
            &app.staff("ceo_assistant"),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{write}");
    }
    // The staff "expected total" is gone (T10/T11 retired; endpoint removed
    // 2026-10-22).
    {
        let (status, _) = with_login(
            &app,
            "POST",
            &format!("{path}/estimated-total"),
            &app.manager(),
            Some(json!({ "estimated_total_eur": "12000" })),
        )
        .await;
        assert!(
            matches!(
                status,
                StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
            ),
            "{status}"
        );
    }
    let (status, _) = with_login(&app, "GET", &path, &app.staff("sales"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{}/payer-link", Uuid::new_v4()),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, refused) = with_login(
        &app,
        "POST",
        &path,
        &app.manager(),
        Some(json!({ "language": "fr" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["field"], "language");

    // Sent in English: the invitation names the patient, carries the link
    // with the token in the fragment and the privacy notice, and records
    // that the payer was informed.
    let (token, sent) = send_link(&app, lead_id, json!({ "language": "en" })).await;
    assert_eq!(sent["link"]["status"], "sent", "{sent}");
    assert_eq!(sent["link"]["email"], "viktor.zahler@example.com");
    assert_eq!(sent["link"]["language"], "en");
    assert_eq!(sent["link"]["last_email_status"], "sent");
    assert_eq!(sent["link"]["sent_by_name"], "patient_manager payer link");
    assert!(sent["link"]["expires_at"].is_string());
    {
        let received = app.fake.received.lock().unwrap();
        let invitation = received.last().unwrap();
        assert_eq!(invitation["to"], "viktor.zahler@example.com");
        assert_eq!(
            invitation["subject"],
            "Details for the cost coverage – GMED"
        );
        let text = invitation["text"].as_str().unwrap();
        assert!(text.contains("Mia Muster"), "{text}");
        assert!(text.contains(&format!("https://console.gmed-health.test/payer#{token}")));
        assert!(text.contains("https://console.gmed-health.test/legal#privacy"));
    }
    let (_, declaration) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &app.manager(),
        None,
    )
    .await;
    assert!(
        declaration["declaration"]["payer_informed_at"].is_string(),
        "{declaration}"
    );
    // The token is in no audit row and no log table.
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT context::text FROM audit_log WHERE action LIKE 'payer_link%' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(!audited.is_empty());
    assert!(audited.iter().all(|context| !context.contains(&token)));
    let stored: (String, i64) = sqlx::query_as(
        r#"SELECT token_hash,
                  (SELECT count(*) FROM lead_payer_link_emails e WHERE e.lead_id = $1)
           FROM lead_payer_links WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_ne!(stored.0, token, "only the hash is stored");
    assert_eq!(stored.0, gmed_server::auth::tokens::hash_token(&token));
    assert_eq!(stored.1, 1);

    // The payer opens it: the patient's name and the masked address only.
    let (status, opened) =
        as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["state"], "code_required");
    assert_eq!(opened["patient_name"], "Mia Muster");
    assert_eq!(opened["payer_type"], "person");
    assert_eq!(opened["email_masked"], "v***r@example.com");
    assert_eq!(opened["language"], "en");
    assert_eq!(opened["session_valid"], false);
    assert!(opened["code_sent_at"].is_null());
    assert_eq!(opened["code_pending"], false, "{opened}");
    assert!(!opened.to_string().contains(&lead_id.to_string()));
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["link"]["status"], "opened", "{info}");

    // The token never works in the URL; a wrong or missing one is unknown.
    let (status, _) = as_payer(&app, "GET", &format!("{OPEN}/{token}"), &[], None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = as_payer(
        &app,
        "GET",
        &format!("{OPEN}?token={token}"),
        &[("X-Payer-Link", token.as_str())],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for headers in [vec![], vec![("X-Payer-Link", "not-a-token")]] {
        let (status, body) = as_payer(&app, "GET", OPEN, &headers, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        assert_eq!(body["code"], "link_invalid");
    }
    let unknown = "ab".repeat(32);
    let (status, body) = as_payer(
        &app,
        "GET",
        OPEN,
        &[("X-Payer-Link", unknown.as_str())],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");

    // A resend revokes the first link.
    let (second, resent) = send_link(&app, lead_id, json!({ "language": "de" })).await;
    assert_ne!(second, token);
    assert_eq!(resent["link"]["language"], "de", "{resent}");
    assert_eq!(active_links(pool, lead_id).await, 1);
    let (status, body) =
        as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["code"], "link_revoked");
    let reasons: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT revoked_reason FROM lead_payer_links WHERE lead_id = $1 ORDER BY created_at",
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(reasons, [Some("resent".to_string()), None]);
    let (status, _) = as_payer(
        &app,
        "GET",
        OPEN,
        &[("X-Payer-Link", second.as_str())],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Staff revoke it.
    let (status, revoked) = with_login(
        &app,
        "POST",
        &format!("{path}/revoke"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{revoked}");
    assert_eq!(revoked["link"]["status"], "revoked");
    assert_eq!(revoked["link"]["revoked_reason"], "staff_revoked");
    let (status, _) = as_payer(
        &app,
        "GET",
        OPEN,
        &[("X-Payer-Link", second.as_str())],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::GONE);

    // A failed invitation leaves no live link.
    app.fake.fail.store(true, Ordering::SeqCst);
    let (status, failed) = with_login(&app, "POST", &path, &app.manager(), Some(json!({}))).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{failed}");
    assert_eq!(failed["code"], "mail_unavailable");
    app.fake.fail.store(false, Ordering::SeqCst);
    assert_eq!(active_links(pool, lead_id).await, 0);
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["link"]["status"], "revoked", "{info}");
    assert_eq!(info["link"]["revoked_reason"], "email_failed");
    assert_eq!(info["link"]["last_email_status"], "failed");
    assert_eq!(
        audit_contexts(pool, "payer_link_send_failed", lead_id)
            .await
            .len(),
        1
    );

    // An expired link.
    let (third, _) = send_link(&app, lead_id, json!({})).await;
    sqlx::query(
        "UPDATE lead_payer_links SET expires_at = now() - interval '1 minute' WHERE lead_id = $1 AND revoked_at IS NULL",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, body) =
        as_payer(&app, "GET", OPEN, &[("X-Payer-Link", third.as_str())], None).await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["code"], "link_expired");
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["link"]["status"], "expired", "{info}");
}

/// Walk-through 2026-10-24: in mode "Заполняю сам" nothing is sent from the
/// cabinet, so the link could never be sent. Staff's entries stand for the
/// request there; a lead who fills the cabinet still sends it first.
#[tokio::test]
async fn staff_who_fill_the_request_send_the_link_without_a_cabinet_request() {
    let Some(app) = payer_app().await else { return };
    let (lead_id, patient) = lead(&app, "staff-fill").await;
    let path = format!("/api/v1/leads/{lead_id}/payer-link");
    name_payer(&app, lead_id, &patient, viktor()).await;
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["blocked_reason"], "request_not_submitted", "{info}");

    fill_mode(&app, lead_id, "staff").await;
    let (status, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert!(info["blocked_reason"].is_null(), "{info}");
    assert_eq!(info["can_send"], true, "{info}");
    // The rest of the gate still applies.
    let mut without_email = viktor();
    without_email["email"] = Value::Null;
    name_payer(&app, lead_id, &patient, without_email).await;
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["blocked_reason"], "payer_email_missing", "{info}");
    name_payer(&app, lead_id, &patient, viktor()).await;
    let (_, sent) = send_link(&app, lead_id, json!({})).await;
    assert!(sent["link"].is_object(), "{sent}");
    assert_eq!(active_links(app.pool(), lead_id).await, 1);

    // Back to the cabinet: the request is sent there first.
    fill_mode(&app, lead_id, "patient").await;
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["blocked_reason"], "request_not_submitted", "{info}");
}

#[tokio::test]
async fn the_code_yields_a_session_and_wrong_codes_lock_the_link() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "code").await;
    let path = format!("/api/v1/leads/{lead_id}/payer-link");
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let link = [("X-Payer-Link", token.as_str())];

    // No code yet.
    let (status, body) = as_payer(
        &app,
        "POST",
        VERIFY,
        &link,
        Some(json!({ "code": "123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "code_expired");
    assert_eq!(body["reason"], "expired", "{body}");

    let (status, sent) = as_payer(&app, "POST", CODE, &link, None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{sent}");
    assert_eq!(sent["resend_after_seconds"], 60);
    assert!(sent["sent_at"].is_string());
    let code = app.last_code();
    {
        let received = app.fake.received.lock().unwrap();
        let message = received.last().unwrap();
        assert_eq!(message["subject"], "Ihr Bestätigungscode – GMED");
        assert_eq!(message["to"], "viktor.zahler@example.com");
    }
    let (status, limited) = as_payer(&app, "POST", CODE, &link, None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{limited}");
    assert_eq!(limited["code"], "code_rate_limited");
    assert!(limited["retry_after_seconds"].as_i64().unwrap() > 0);
    let (_, opened) = as_payer(&app, "GET", OPEN, &link, None).await;
    assert!(opened["code_sent_at"].is_string(), "{opened}");
    // The mailed code can be entered: the page shows the code field.
    assert_eq!(opened["code_pending"], true, "{opened}");

    // Five wrong tries void the code.
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for left in [4, 3, 2, 1] {
        let (status, body) =
            as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": wrong }))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["code"], "code_invalid");
        assert_eq!(body["attempts_left"], left);
    }
    let (status, body) =
        as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": wrong }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "code_expired");
    assert_eq!(body["reason"], "too_many_attempts", "{body}");
    let (_, body) = as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": code }))).await;
    assert_eq!(body["code"], "code_expired", "the right code is void too");
    assert_eq!(body["reason"], "too_many_attempts", "{body}");
    // A code used up by wrong tries is no code to enter any more.
    let (_, opened) = as_payer(&app, "GET", OPEN, &link, None).await;
    assert_eq!(opened["code_pending"], false, "{opened}");

    // A new code; five more wrong tries make ten and lock the link.
    sqlx::query(
        "UPDATE lead_payer_links SET code_sent_at = now() - interval '2 minutes' WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, _) = as_payer(&app, "POST", CODE, &link, None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let code = app.last_code();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for _ in 0..4 {
        let (status, _) =
            as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": wrong }))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (status, body) =
        as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": wrong }))).await;
    assert_eq!(status, StatusCode::LOCKED, "{body}");
    assert_eq!(body["code"], "link_locked");
    let (status, _) = as_payer(&app, "GET", OPEN, &link, None).await;
    assert_eq!(status, StatusCode::LOCKED);
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["link"]["status"], "locked", "{info}");
    let locked = audit_contexts(pool, "payer_link_locked", lead_id).await;
    assert_eq!(locked.len(), 1);
    assert_eq!(locked[0].0, None, "the payer has no login");

    // A new link: the right code yields the session.
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let link = [("X-Payer-Link", token.as_str())];
    let (status, _) = as_payer(&app, "POST", CODE, &link, None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let code = app.last_code();
    let (status, verified) =
        as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": code }))).await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    let session = verified["session"].as_str().unwrap().to_string();
    assert_eq!(session.len(), 64);
    assert!(verified["session_expires_at"].is_string());
    let questionnaire = &verified["questionnaire"];
    assert_eq!(questionnaire["state"], "draft", "{verified}");
    assert_eq!(questionnaire["source"], "link");
    assert_eq!(questionnaire["patient_name"], "Mia Muster");
    assert_eq!(questionnaire["email"], "viktor.zahler@example.com");
    assert!(questionnaire["email_confirmed_at"].is_string());
    assert!(questionnaire["privacy"]["acknowledged_at"].is_null());
    assert_eq!(
        questionnaire["privacy"]["text_version"],
        "payer-privacy-2026-10-06"
    );
    assert_eq!(questionnaire["answers"]["first_name"], "Viktor");
    assert!(questionnaire["answers"]["organisation_name"].is_null());
    // A person chooses from the declaration's sources of funds.
    assert_eq!(
        questionnaire["funds_source_options"],
        json!([
            "employment",
            "business_income",
            "savings",
            "asset_sale",
            "inheritance_gift",
            "other"
        ]),
        "{verified}"
    );
    assert_eq!(questionnaire["payment_route"]["asked"], true);
    assert_eq!(
        questionnaire["payment_route"]["account_holder_suggestion"],
        "Viktor Zahler"
    );
    assert_eq!(questionnaire["missing_for_submit"][0], "privacy_ack");
    for hidden in [
        "check_level",
        "check_reasons",
        "estimated_total_eur",
        "lead_id",
    ] {
        assert!(!questionnaire.to_string().contains(hidden), "{hidden}");
    }
    // The code is used up.
    let (_, body) = as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": code }))).await;
    assert_eq!(body["code"], "code_expired");
    assert_eq!(body["reason"], "expired", "{body}");

    let with_session = [
        ("X-Payer-Link", token.as_str()),
        ("X-Payer-Session", session.as_str()),
    ];
    let (_, opened) = as_payer(&app, "GET", OPEN, &with_session, None).await;
    assert_eq!(opened["state"], "active", "{opened}");
    assert_eq!(opened["session_valid"], true);
    // QA 2026-11-10: the link opened again in another browser said "we have
    // sent a code" for the code used before. When it was mailed stays known
    // (the minute between two codes), but there is none to enter.
    let (_, opened) = as_payer(&app, "GET", OPEN, &link, None).await;
    assert_eq!(opened["state"], "code_required", "{opened}");
    assert!(opened["code_sent_at"].is_string(), "{opened}");
    assert_eq!(opened["code_pending"], false, "{opened}");
    let (status, body) = as_payer(&app, "GET", QUESTIONNAIRE, &link, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "session_required");
    let other = "cd".repeat(32);
    let (status, body) = as_payer(
        &app,
        "GET",
        QUESTIONNAIRE,
        &[
            ("X-Payer-Link", token.as_str()),
            ("X-Payer-Session", other.as_str()),
        ],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "session_expired");
    let (status, _) = as_payer(&app, "GET", QUESTIONNAIRE, &with_session, None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["link"]["status"], "verified", "{info}");

    // Five codes an hour at most.
    sqlx::query(
        r#"INSERT INTO lead_payer_link_emails
               (lead_id, link_id, kind, recipient, language, status, provider_message_id)
           SELECT lead_id, id, 'code', email, 'de', 'sent', 'email_seeded'
           FROM lead_payer_links, generate_series(1, 4)
           WHERE lead_id = $1 AND revoked_at IS NULL"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE lead_payer_links SET code_sent_at = now() - interval '2 minutes' WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, body) = as_payer(&app, "POST", CODE, &link, None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");

    // The session ends after an hour without a call.
    sqlx::query(
        "UPDATE lead_payer_links SET session_expires_at = now() - interval '1 minute' WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, body) = as_payer(&app, "GET", QUESTIONNAIRE, &with_session, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "session_expired");
}

/// QA 2026-11-10: the code e-mail was German although the payer had switched
/// the page to Russian. "Send the code" names the language of the page; the
/// e-mail and its log follow it. Without one, or with one the page does not
/// offer, the e-mail stays in the language the link was sent in.
#[tokio::test]
async fn the_code_email_follows_the_language_of_the_page() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "code-language").await;
    let (token, _) = send_link(&app, lead_id, json!({ "language": "de" })).await;
    let link = [("X-Payer-Link", token.as_str())];
    for (body, subject) in [
        (
            Some(json!({ "language": "ru" })),
            "Ваш код подтверждения – GMED",
        ),
        (
            Some(json!({ "language": "fr" })),
            "Ihr Bestätigungscode – GMED",
        ),
        (None, "Ihr Bestätigungscode – GMED"),
    ] {
        // Past the minute between two codes.
        sqlx::query(
            "UPDATE lead_payer_links SET code_sent_at = now() - interval '2 minutes' WHERE lead_id = $1",
        )
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
        let (status, sent) = as_payer(&app, "POST", CODE, &link, body).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{sent}");
        let received = app.fake.received.lock().unwrap();
        assert_eq!(received.last().unwrap()["subject"], subject);
    }
    let mut logged: Vec<String> = sqlx::query_scalar(
        "SELECT language FROM lead_payer_link_emails WHERE lead_id = $1 AND kind = 'code'",
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    logged.sort();
    assert_eq!(logged, ["de", "de", "ru"]);
    // The link itself keeps the language it was sent in.
    let (_, opened) = as_payer(&app, "GET", OPEN, &link, None).await;
    assert_eq!(opened["language"], "de", "{opened}");
}

/// Owner 2026-12-09, QA T9-15 («UA немає бути взагалі»): staff send no link,
/// and the payer states and reads no notice, in Ukrainian any more. A link
/// and an answer stored in Ukrainian before still open, save and resend; the
/// mails then go out in another language.
#[tokio::test]
async fn ukrainian_is_no_payer_language_but_a_stored_one_still_works() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "no-ukrainian").await;
    let path = format!("/api/v1/leads/{lead_id}/payer-link");
    let (status, refused) = with_login(
        &app,
        "POST",
        &path,
        &app.manager(),
        Some(json!({ "language": "uk" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["field"], "language", "{refused}");

    // A link sent in Ukrainian before.
    let (token, _) = send_link(&app, lead_id, json!({ "language": "de" })).await;
    sqlx::query("UPDATE lead_payer_links SET language = 'uk' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let link = [("X-Payer-Link", token.as_str())];
    let (status, opened) = as_payer(&app, "GET", OPEN, &link, None).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["language"], "uk", "{opened}");
    // Its code e-mail goes out in German.
    let session = open_session(&app, &token).await;
    assert_eq!(
        app.fake.received.lock().unwrap().last().unwrap()["subject"],
        "Ihr Bestätigungscode – GMED"
    );
    let headers = [
        ("X-Payer-Link", token.as_str()),
        ("X-Payer-Session", session.as_str()),
    ];
    // The notice read in Ukrainian is refused; without a language it is
    // recorded without one, not as the link's Ukrainian.
    let (status, body) = as_payer(
        &app,
        "POST",
        CONSENT,
        &headers,
        Some(json!({ "acknowledged": true, "contact_channels": ["email"], "language": "uk" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    consent(&app, &token, &session).await;
    let privacy_language: Option<String> =
        sqlx::query_scalar("SELECT privacy_language FROM lead_payer_statements WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(privacy_language, None);

    // The payer's language: Ukrainian is no answer any more.
    let (status, body) = patch(&app, &token, &session, json!({ "language": "uk" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["field"], "language", "{body}");
    // An answer stored in Ukrainian before: the questionnaire loads and saves.
    sqlx::query("UPDATE lead_payer_statements SET language = 'uk' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let (status, body) = as_payer(&app, "GET", QUESTIONNAIRE, &headers, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = patch(&app, &token, &session, json!({ "occupation": "Kaufmann" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // A resend without a language skips the Ukrainian answer: the lead's.
    sqlx::query("UPDATE leads SET primary_language = 'ru' WHERE id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let (_, resent) = send_link(&app, lead_id, json!({})).await;
    assert_eq!(resent["link"]["language"], "ru", "{resent}");
    assert_eq!(
        app.fake.received.lock().unwrap().last().unwrap()["subject"],
        "Данные для оплаты расходов – GMED"
    );
}

#[tokio::test]
async fn the_payer_answers_uploads_and_submits_and_the_identity_is_adopted() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, patient) = lead_with_payer(&app, "submit").await;
    let path = format!("/api/v1/leads/{lead_id}/payer-link");
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    let headers = [
        ("X-Payer-Link", token.as_str()),
        ("X-Payer-Session", session.as_str()),
    ];

    // Nothing is writable before the privacy notice is acknowledged.
    let (status, body) = patch(&app, &token, &session, json!({ "occupation": "Kaufmann" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "payer_consent_required");
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = as_payer(
        &app,
        "POST",
        CONSENT,
        &headers,
        Some(json!({ "acknowledged": false })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["field"], "acknowledged");
    let (status, body) = as_payer(
        &app,
        "POST",
        CONSENT,
        &[
            ("X-Payer-Link", token.as_str()),
            ("X-Payer-Session", session.as_str()),
            ("X-Forwarded-For", "203.0.113.7"),
        ],
        Some(json!({ "acknowledged": true, "contact_channels": ["phone", "email", "phone"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["privacy"]["acknowledged_at"].is_string());
    assert_eq!(
        body["privacy"]["contact_channels"],
        json!(["email", "phone"])
    );
    assert!(body["privacy"].get("ip").is_none(), "the payer sees no IP");
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(
        info["questionnaire"]["privacy"]["ip"], "203.0.113.7",
        "{info}"
    );
    assert_eq!(info["questionnaire"]["check_level"], 1);

    // Validation per key and per payer type.
    for (body, field, code) in [
        (json!({ "nickname": "Vik" }), "nickname", "invalid_field"),
        (
            json!({ "organisation_name": "Beispiel GmbH" }),
            "organisation_name",
            "invalid_field",
        ),
        (
            json!({ "beneficial_owners": [] }),
            "beneficial_owners",
            "invalid_field",
        ),
        (
            json!({ "invoice_to": "payer" }),
            "invoice_to",
            "invalid_field",
        ),
        (json!({ "country": "Austria" }), "country", "invalid_field"),
        (
            json!({ "payment_method": "cheque" }),
            "payment_method",
            "invalid_field",
        ),
        (json!({ "pep_self": "no" }), "pep_self", "invalid_field"),
        (
            json!({ "id_valid_until": "2020-01-01" }),
            "id_valid_until",
            "id_document_expired",
        ),
    ] {
        let (status, refused) = patch(&app, &token, &session, body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert_eq!(refused["code"], code, "{refused}");
        assert_eq!(refused["field"], field, "{refused}");
    }

    // The answers, with section 8 on the declaration; the server clears what
    // does not apply. Without the enhanced check the occupation is optional
    // (owner rule 2026-10-07; QA 2026-10-24, C-3): the relationship stays
    // required, and the answers are complete without the occupation.
    let mut without_occupation = person_answers();
    without_occupation
        .as_object_mut()
        .unwrap()
        .remove("occupation");
    let (status, body) = patch(&app, &token, &session, without_occupation).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["answers"]["occupation"].is_null(), "{body}");
    assert!(
        body["answers"]["habitual_residence_country"].is_null(),
        "equal to the residence: {body}"
    );
    assert_eq!(body["answers"]["relationship"], "Onkel");
    assert_eq!(body["payment_route"]["payment_method"], "bank_transfer");
    assert_eq!(
        body["missing_for_submit"],
        json!(["id_document_upload"]),
        "{body}"
    );
    let updates = audit_contexts(pool, "payer_questionnaire_update", lead_id).await;
    assert_eq!(updates.len(), 1);
    let (user, context) = &updates[0];
    assert!(user.is_none());
    assert!(
        context["fields"]
            .as_array()
            .unwrap()
            .contains(&json!("payment_method"))
    );
    assert!(!context.to_string().contains("Graz"), "{context}");
    let (_, declaration) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(
        declaration["declaration"]["payment_method"],
        "bank_transfer"
    );
    assert!(
        declaration["declaration"]["place_of_birth"].is_null(),
        "the declaration waits for the submit: {declaration}"
    );
    // An occupation given all the same is kept; the same values again change
    // nothing.
    let (status, body) = patch(&app, &token, &session, json!({ "occupation": "Kaufmann" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["answers"]["occupation"], "Kaufmann", "{body}");
    let (status, _) = patch(&app, &token, &session, json!({ "occupation": "Kaufmann" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        audit_contexts(pool, "payer_questionnaire_update", lead_id)
            .await
            .len(),
        2
    );

    // The identity document; a second citizenship on the black list asks for the proof of funds (the
    // enhanced check of the owner's rule 2026-10-07: check level 2).
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["identity_documents"][0]["can_delete"], true);
    // A copy of the ID is no register extract.
    assert_eq!(body["identity_documents"][0]["register_extract"], false);
    assert_eq!(body["missing_for_submit"], json!([]), "{body}");
    let identity_document = body["identity_documents"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, estimated) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(status, StatusCode::OK, "{estimated}");
    assert!(
        estimated.get("estimated_total_eur").is_none(),
        "{estimated}"
    );
    // The amount is no trigger since 2026-10-12 (owner: GMED sets the order;
    // T10 / T11 retired, staff no longer enter an expected total): a friend
    // (T4 + T5) stays at level 1, without the proof of funds.
    assert_eq!(estimated["questionnaire"]["check_level"], 1, "{estimated}");
    assert_eq!(estimated["questionnaire"]["funds_proof_required"], false);
    // A public office of the payer (a knock-out) keeps it so.
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({
            "citizenships": ["AT", "RU"],
            "pep_self": true,
            "pep_self_details": "Gemeinderat 2015–2020"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["funds_proof_required"], true, "{body}");
    assert_eq!(
        body["missing_for_submit"],
        json!(["funds_proof_upload"]),
        "{body}"
    );
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({ "citizenships": ["AT", "IR"], "pep_self": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, staff) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(staff["questionnaire"]["check_level"], 2, "{staff}");
    assert_eq!(
        staff["questionnaire"]["check_reasons"],
        json!(["payer_citizenship_blacklist"])
    );
    let (_, body) = as_payer(&app, "GET", QUESTIONNAIRE, &headers, None).await;
    assert_eq!(body["funds_proof_required"], true, "{body}");
    assert_eq!(body["missing_for_submit"], json!(["funds_proof_upload"]));
    // The payer never sees the estimate or why the proof is asked for.
    assert!(body.get("estimated_total_eur").is_none(), "{body}");
    assert!(body.get("check_reasons").is_none(), "{body}");
    assert!(!body.to_string().contains("blacklist"), "{body}");
    let (status, body) = as_payer(
        &app,
        "POST",
        SUBMIT,
        &headers,
        Some(json!({ "declared_correct": true })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "questionnaire_incomplete");
    assert_eq!(body["missing"], json!(["funds_proof_upload"]));

    // A proof, withdrawn and uploaded again.
    let (status, body) = payer_upload(&app, FUNDS, &token, &session, "konto.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let first_proof = body["funds_proof_documents"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // The payer has the own identity copy read (a proposal for the form,
    // nothing stored). The test file has no machine readable zone and a host
    // may lack the OCR tools: the server says which. A proof of funds is no
    // identity copy, and without the session nothing is read.
    let identity_copy = body["identity_documents"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let recognition =
        format!("/api/v1/public/payer-link/documents/{identity_copy}/identity-recognition");
    let (status, read) = as_payer(&app, "POST", &recognition, &headers, None).await;
    let read_nothing = status == StatusCode::OK && read == json!({ "status": "not_found" });
    let no_tools = matches!(
        status,
        StatusCode::SERVICE_UNAVAILABLE | StatusCode::BAD_GATEWAY
    ) && matches!(
        read["code"].as_str(),
        Some("recognition_unavailable" | "recognition_failed")
    );
    assert!(read_nothing || no_tools, "{status} {read}");
    let (status, read) = as_payer(
        &app,
        "POST",
        &format!("/api/v1/public/payer-link/documents/{first_proof}/identity-recognition"),
        &headers,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{read}");
    let (status, read) = as_payer(
        &app,
        "POST",
        &recognition,
        &[("X-Payer-Link", token.as_str())],
        None,
    )
    .await;
    assert!(status.is_client_error(), "{status} {read}");
    let (status, body) = as_payer(
        &app,
        "DELETE",
        &format!("/api/v1/public/payer-link/documents/{first_proof}"),
        &headers,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["funds_proof_documents"], json!([]));
    let (status, _) = as_payer(
        &app,
        "DELETE",
        &format!("/api/v1/public/payer-link/documents/{}", Uuid::new_v4()),
        &headers,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = payer_upload(&app, FUNDS, &token, &session, "konto.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let proof: Uuid = body["funds_proof_documents"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // The payer's files: no uploader, not the lead's, invisible to the lead.
    let rows: Vec<(Option<Uuid>, String, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT uploaded_by, access_kind, payer_link_id FROM lead_portal_uploads
           WHERE lead_id = $1 AND withdrawn_at IS NULL ORDER BY created_at"#,
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|(by, kind, link)| by.is_none() && kind == "payer" && link.is_some())
    );
    let (status, request) = with_login(
        &app,
        "GET",
        &format!("/api/v1/me/lead-requests/{lead_id}"),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{request}");
    assert_eq!(request["documents"], json!([]));
    assert_eq!(request["identity_documents"], json!([]));
    assert!(!request.to_string().contains(&identity_document));
    assert!(request["billing"]["payment_method"].is_null(), "{request}");
    assert!(request["payer_questionnaire"].is_null());
    let (status, intake) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    assert_eq!(intake["identity_documents"], json!([]), "{intake}");
    assert_eq!(intake["payer_link"]["mode"], "link", "{intake}");
    assert_eq!(intake["payer_link"]["status"], "verified");
    assert_eq!(intake["payer_link"]["check_level"], 2);
    let (status, _) = with_login(
        &app,
        "DELETE",
        &format!("/api/v1/me/lead-requests/{lead_id}/documents/{proof}"),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "the lead cannot remove it");

    // Submit: the confirmation first, then the adoption.
    let (status, body) = as_payer(&app, "POST", SUBMIT, &headers, Some(json!({}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "declaration_required");

    // A database error in the middle of the submit: the partial work rolls
    // back to the savepoint, the session renewal is still committed (a
    // transaction left aborted would have lost it).
    let suffix = lead_id.simple().to_string();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"CREATE FUNCTION test_fail_payer_submit_{suffix}() RETURNS trigger
           LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'test: submit fails'; END $$"#
    )))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"CREATE TRIGGER test_fail_payer_submit_{suffix}
           BEFORE UPDATE ON lead_payer_statements FOR EACH ROW
           WHEN (OLD.submitted_at IS NULL AND NEW.submitted_at IS NOT NULL
                 AND NEW.lead_id = '{lead_id}'::uuid)
           EXECUTE FUNCTION test_fail_payer_submit_{suffix}()"#
    )))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE lead_payer_links SET last_seen_at = '2000-01-01T00:00:00Z' WHERE lead_id = $1 AND revoked_at IS NULL",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, body) = as_payer(
        &app,
        "POST",
        SUBMIT,
        &headers,
        Some(json!({ "declared_correct": true })),
    )
    .await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP TRIGGER test_fail_payer_submit_{suffix} ON lead_payer_statements"
    )))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP FUNCTION test_fail_payer_submit_{suffix}()"
    )))
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    let renewed: bool = sqlx::query_scalar(
        r#"SELECT last_seen_at > '2000-01-02T00:00:00Z'::timestamptz FROM lead_payer_links
           WHERE lead_id = $1 AND revoked_at IS NULL"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(
        renewed,
        "the session renewal is committed after the refusal"
    );
    let submitted: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT submitted_at FROM lead_payer_statements WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(submitted, None);
    assert!(
        audit_contexts(pool, "payer_questionnaire_submitted", lead_id)
            .await
            .is_empty()
    );

    let (status, body) = as_payer(
        &app,
        "POST",
        SUBMIT,
        &headers,
        Some(json!({ "declared_correct": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "submitted");
    assert!(body["submitted_at"].is_string());
    assert!(body["declared_correct_at"].is_string());
    assert_eq!(body["identity_documents"][0]["can_delete"], false);
    let (_, declaration) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &app.manager(),
        None,
    )
    .await;
    let adopted = &declaration["declaration"];
    assert_eq!(adopted["place_of_birth"], "Graz", "{declaration}");
    assert_eq!(adopted["street"], "Ringstraße 9");
    assert_eq!(adopted["country"], "AT");
    assert_eq!(adopted["relationship_kind"], "other");
    assert_eq!(adopted["relationship"], "Onkel");
    // One source per person (owner decision 2026-10-23): the payer's funds
    // are the sent statement, never copied onto the declaration.
    assert!(adopted["source_of_funds"].is_null(), "{declaration}");
    assert!(adopted["source_of_funds_document_id"].is_null());
    let funds = &declaration["funds"];
    assert_eq!(funds["relevant"], "payer", "{declaration}");
    assert_eq!(funds["payer"]["sources"], json!(["savings"]));
    assert_eq!(funds["payer"]["entered_by"], "payer");
    assert_eq!(funds["payer"]["stated"], true);
    assert_eq!(
        funds["payer"]["proof_documents"][0]["id"],
        proof.to_string()
    );
    assert_eq!(adopted["email"], "viktor.zahler@example.com");
    assert_eq!(
        adopted["payment_method"], "bank_transfer",
        "section 8 stays"
    );
    assert!(adopted["identity_adopted_at"].is_string(), "{declaration}");
    let keys: (Value, Value, Value, Option<Value>) = sqlx::query_as(
        r#"SELECT k.payer_key, s.payer_key,
                  jsonb_build_array(d.payer_type, d.organisation_name, d.first_name,
                                    d.last_name, d.date_of_birth),
                  d.identity_adopted_key
           FROM lead_payer_links k
           JOIN lead_payer_statements s ON s.lead_id = k.lead_id
           JOIN lead_payer_declarations d ON d.lead_id = k.lead_id
           WHERE k.lead_id = $1 AND k.revoked_at IS NULL"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(keys.0, keys.2);
    assert_eq!(keys.1, keys.2);
    assert_eq!(keys.3.as_ref(), Some(&keys.2), "the adopted payer key");
    let submitted = audit_contexts(pool, "payer_questionnaire_submitted", lead_id).await;
    assert_eq!(submitted[0].1["check_level"], 2);
    assert_eq!(
        audit_contexts(pool, "payer_link_adopt_payer_declaration", lead_id)
            .await
            .len(),
        1
    );
    let notifications: Vec<(String, String)> = sqlx::query_as(
        "SELECT title, body FROM user_notifications WHERE kind = 'lead_payer_submitted' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(!notifications.is_empty());
    assert!(
        notifications
            .iter()
            .all(|(title, body)| !title.contains("Zahler") && !body.contains("Viktor"))
    );
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["link"]["status"], "submitted", "{info}");
    assert!(info["questionnaire"]["adopted_at"].is_string());

    // The old token still opens, read-only. No signature package yet (phase
    // 3b): the key is there and empty.
    let (status, opened) = as_payer(&app, "GET", OPEN, &headers, None).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["state"], "submitted");
    assert!(
        opened
            .get("signature_package")
            .is_some_and(serde_json::Value::is_null),
        "{opened}"
    );
    let (status, body) = patch(&app, &token, &session, json!({ "occupation": "Händler" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "payer_submitted");
    let (status, _) = as_payer(
        &app,
        "DELETE",
        &format!("/api/v1/public/payer-link/documents/{proof}"),
        &headers,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // The lead's cabinet (QA 2026-10-06): the payer's own answers are not
    // shown — name, type, relationship and the consent only — and the lead
    // no longer changes the payer; the missing list stays as it was.
    let request_path = format!("/api/v1/me/lead-requests/{lead_id}");
    let (_, before) = with_login(&app, "GET", &request_path, &patient, None).await;
    let shown = &before["payer"];
    assert_eq!(shown["answered_by_payer"], true, "{before}");
    assert_eq!(shown["payer_kind"], "third_party");
    assert_eq!(shown["payer_type"], "person");
    assert_eq!(shown["first_name"], "Viktor");
    assert_eq!(shown["last_name"], "Zahler");
    assert_eq!(shown["relationship_kind"], "other");
    assert_eq!(shown["relationship"], "Onkel");
    assert!(shown["contact_consent_at"].is_string(), "{before}");
    for hidden in [
        "date_of_birth",
        "street",
        "zip",
        "city",
        "country",
        "citizenships",
        "email",
        "phone",
    ] {
        assert!(shown[hidden].is_null(), "{hidden}: {before}");
    }
    for value in [
        "1970-05-01",
        "Ringstraße",
        "Graz",
        "viktor.zahler@example.com",
    ] {
        assert!(!before.to_string().contains(value), "{value}: {before}");
    }
    let (status, refused) = with_login(
        &app,
        "POST",
        &format!("{request_path}/payer"),
        &patient,
        Some(json!({
            "payer_kind": "third_party",
            "payer_type": "person",
            "first_name": "Viktor",
            "last_name": "Zahler",
            "street": "Zahlerstraße 7",
            "citizenships": ["AT"],
            "relationship_kind": "other",
            "relationship": "Onkel",
            "contact_consent": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "payer_answered_by_payer");
    let (_, after) = with_login(&app, "GET", &request_path, &patient, None).await;
    assert_eq!(
        after["progress"]["missing_for_submit"], before["progress"]["missing_for_submit"],
        "{after}"
    );
    // The consent to pass the cost estimate on to the payer stays the
    // patient's own (phase 3b): given also while the payer's identity is the
    // payer's answer, and it reveals nothing of that identity.
    assert!(
        after["progress"]["missing_for_submit"]
            .as_array()
            .unwrap()
            .contains(&json!("payer_cost_estimate_consent")),
        "{after}"
    );
    let (status, consented) = with_login(
        &app,
        "POST",
        &format!("{request_path}/payer/cost-estimate-consent"),
        &patient,
        Some(json!({ "consent": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consented}");
    assert_eq!(consented["payer"]["answered_by_payer"], true, "{consented}");
    assert!(
        consented["payer"]["cost_estimate_consent_at"].is_string(),
        "{consented}"
    );
    assert!(consented["payer"]["street"].is_null(), "{consented}");
    assert!(
        !consented["progress"]["missing_for_submit"]
            .as_array()
            .unwrap()
            .contains(&json!("payer_cost_estimate_consent")),
        "{consented}"
    );
    let (_, declaration) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(
        declaration["declaration"]["street"], "Ringstraße 9",
        "nothing saved: {declaration}"
    );
    assert_eq!(active_links(pool, lead_id).await, 1);
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["link"]["status"], "submitted", "{info}");

    // Follow-up block L still asks the patient's own economic interest: that
    // answer alone is saved, the payer's statement stays (QA 2026-11-04 B S1).
    let (status, own) = with_login(
        &app,
        "POST",
        &format!("{request_path}/payer"),
        &patient,
        Some(json!({
            "payer_kind": "third_party",
            "payer_type": "person",
            "first_name": "Mallory",
            "street": "Fremdweg 1",
            "acts_on_own_account": false,
            "beneficial_owner": "Viktor Zahler, 01.05.1970"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert_eq!(own["payer"]["acts_on_own_account"], false, "{own}");
    assert_eq!(own["payer"]["first_name"], "Viktor", "{own}");
    let (_, declaration) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(
        declaration["declaration"]["street"], "Ringstraße 9",
        "{declaration}"
    );
    assert_eq!(
        declaration["declaration"]["first_name"], "Viktor",
        "{declaration}"
    );
    assert_eq!(
        declaration["declaration"]["beneficial_owner_name"], "Viktor Zahler, 01.05.1970",
        "{declaration}"
    );

    // The public office was a draft «Ja» corrected before the submit: it left
    // nothing (owner decision 2026-10-25 «Рахувати лише відправлене»), so no
    // knock-out holds the link (the sent «Ja» is
    // `a_submitted_payer_yes_is_sticky`).
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert!(info["risk_hold"].is_null(), "{info}");
    assert_eq!(stored_payer_triggers(pool, lead_id, &["T14"]).await, vec![]);
    // A resend needs "reopen", which keeps the answers; the payer corrects
    // them, so the lead still sees nothing of them.
    let (status, refused) = with_login(&app, "POST", &path, &app.manager(), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "payer_already_submitted");
    let (_, reopened) = send_link(&app, lead_id, json!({ "reopen": true })).await;
    assert!(
        reopened["questionnaire"]["submitted_at"].is_null(),
        "{reopened}"
    );
    assert_eq!(
        reopened["questionnaire"]["answers"]["occupation"],
        "Kaufmann"
    );
    // The reopen has an audit row of its own, committed with it.
    let reopens: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE action = 'payer_questionnaire_reopened' AND entity_id = $1"#,
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(reopens, 1);
    let (_, request) = with_login(&app, "GET", &request_path, &patient, None).await;
    assert_eq!(request["payer"]["answered_by_payer"], true, "{request}");
    assert!(request["payer"]["street"].is_null(), "{request}");
}

/// QA 2026-10-12 (round 3): an organisation whose contact person the lead
/// named is greeted by that person — never by the organisation's name.
#[tokio::test]
async fn an_organisation_with_a_contact_person_is_greeted_by_that_person() {
    let Some(app) = payer_app().await else { return };
    let (lead_id, patient) = lead(&app, "company-contact").await;
    name_payer(
        &app,
        lead_id,
        &patient,
        json!({
            "payer_kind": "third_party",
            "payer_type": "company",
            "organisation_name": "Beispiel GmbH",
            "organisation_contact_name": "Erika Beispiel",
            "country": "DE",
            "relationship_kind": "employer",
            "email": "kasse.kontakt@example.com",
            "contact_consent": true
        }),
    )
    .await;
    submit_request(&app, lead_id).await;
    send_link(&app, lead_id, json!({})).await;
    let invitation = app
        .texts()
        .into_iter()
        .rev()
        .find(|text| text.contains("/payer#"))
        .expect("an invitation");
    assert!(
        invitation.starts_with("Guten Tag Erika Beispiel,\n"),
        "{invitation}"
    );
    assert!(
        invitation.contains("hat Ihre Organisation als zahlende Partei"),
        "{invitation}"
    );
    assert!(!invitation.contains("Beispiel GmbH"), "{invitation}");
}

#[tokio::test]
async fn an_organisation_states_its_representative_and_beneficial_owners() {
    let Some(app) = payer_app().await else { return };
    let (lead_id, patient) = lead(&app, "company").await;
    name_payer(
        &app,
        lead_id,
        &patient,
        json!({
            "payer_kind": "third_party",
            "payer_type": "company",
            "organisation_name": "Beispiel GmbH",
            "country": "DE",
            "relationship_kind": "employer",
            "email": "kasse@example.com",
            "contact_consent": true
        }),
    )
    .await;
    submit_request(&app, lead_id).await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    // The invitation greets the company neutrally and names "your
    // organisation" as the paying party (QA 2026-10-06, C7-b).
    let invitation = app
        .texts()
        .into_iter()
        .rev()
        .find(|text| text.contains("/payer#"))
        .expect("an invitation");
    assert!(invitation.starts_with("Guten Tag,\n"), "{invitation}");
    assert!(
        invitation.contains("hat Ihre Organisation als zahlende Partei"),
        "{invitation}"
    );
    assert!(!invitation.contains("Beispiel GmbH"), "{invitation}");
    let (_, opened) = as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(opened["payer_type"], "company");
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let (status, body) = patch(&app, &token, &session, json!({ "first_name": "Viktor" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["field"], "first_name");
    // An organisation chooses from its own sources of funds; a person's
    // source is refused.
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({ "funds_sources": ["employment"] }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "invalid_field", "{body}");
    assert_eq!(body["field"], "funds_sources", "{body}");
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({ "funds_sources": ["loan", "business_revenue"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["answers"]["funds_sources"],
        json!(["business_revenue", "loan"]),
        "{body}"
    );
    // The industry is asked only with the enhanced check (owner 2026-10-07,
    // applied 2026-10-24); the seat in Germany keeps level 1.
    assert!(
        !body["missing_for_submit"]
            .as_array()
            .unwrap()
            .contains(&json!("industry")),
        "{body}"
    );
    assert_eq!(
        body["funds_source_options"],
        json!([
            "business_revenue",
            "equity",
            "loan",
            "insurance_benefit",
            "donation",
            "other"
        ]),
        "{body}"
    );
    let owner = |first: &str, share: Value| {
        json!({ "first_name": first, "last_name": "Muster", "date_of_birth": "1980-02-03",
                "country": "de", "share_percent": share })
    };
    for owners in [
        json!([owner("Anna", json!(60)), owner("Ben", json!(41))]),
        json!([owner("Anna", json!(0))]),
        json!([{ "first_name": "Anna", "share_percent": 30 }]),
    ] {
        let (status, body) = patch(
            &app,
            &token,
            &session,
            json!({ "beneficial_owners": owners }),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["field"], "beneficial_owners");
    }
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({
            "beneficial_owners": [owner("Anna", json!(60)), owner("Ben", json!("40"))],
            "representative_first_name": "Viktor",
            "representative_last_name": "Zahler",
            "representative_role": "Geschäftsführer",
            "country": "IR"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let answers = &body["answers"];
    assert!(answers["first_name"].is_null());
    assert!(answers["citizenships"].is_null());
    assert_eq!(answers["organisation_name"], "Beispiel GmbH");
    assert_eq!(answers["beneficial_owners"][0]["country"], "DE");
    assert_eq!(
        answers["beneficial_owners"][1]["share_percent"],
        json!(40.0)
    );
    let missing = body["missing_for_submit"].as_array().unwrap();
    // The seat in a black-list country opens block E of the risk
    // assessment: the legal form and why the organisation pays are asked.
    assert_eq!(missing[0], "legal_form", "{body}");
    assert_eq!(missing[1], "street", "{body}");
    assert!(missing.contains(&json!("payment_reason")));
    assert!(missing.contains(&json!("register_court")));
    // Level 2 now: the industry is asked.
    assert!(missing.contains(&json!("industry")), "{body}");
    assert!(!missing.contains(&json!("beneficial_owners")));
    assert!(!missing.contains(&json!("first_name")));
    // Several citizenships of the representative and of each owner (client
    // decision 2026-11-02), ISO codes only; optional.
    assert_eq!(answers["representative_citizenships"], json!([]), "{body}");
    assert!(!missing.contains(&json!("representative_citizenships")));
    let mut anna = owner("Anna", json!(60));
    anna["citizenships"] = json!(["de", "UA", "DE"]);
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({
            "beneficial_owners": [anna, owner("Ben", json!("40"))],
            "representative_citizenships": ["at", "PL"]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let answers = &body["answers"];
    assert_eq!(answers["representative_citizenships"], json!(["AT", "PL"]));
    assert_eq!(
        answers["beneficial_owners"][0]["citizenships"],
        json!(["DE", "UA"])
    );
    assert_eq!(answers["beneficial_owners"][1]["citizenships"], json!([]));
    let (stored, owners): (Vec<String>, Value) = sqlx::query_as(
        "SELECT representative_citizenships, beneficial_owners FROM lead_payer_statements WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(stored, ["AT", "PL"]);
    assert_eq!(owners[0]["citizenships"], json!(["DE", "UA"]));
    let (_, staff) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(
        staff["questionnaire"]["answers"]["representative_citizenships"],
        json!(["AT", "PL"]),
        "{staff}"
    );
    for refused in [
        json!({ "representative_citizenships": ["Polen"] }),
        json!({ "beneficial_owners": [{ "first_name": "Anna", "last_name": "Muster",
                                        "citizenships": ["XX"], "share_percent": 60 }] }),
    ] {
        let (status, body) = patch(&app, &token, &session, refused).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    // A seat in a black-list country requires the enhanced check: level 2.
    let (_, info) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(info["questionnaire"]["check_level"], 2, "{info}");
    assert_eq!(
        info["questionnaire"]["check_reasons"],
        json!(["payer_residence_blacklist"])
    );
    assert_eq!(info["questionnaire"]["funds_proof_required"], true);
    // The questionnaire asks by the payer's draft; the lead's stored check
    // counts the seat once the payer sent it (owner decision 2026-10-25
    // «Рахувати лише відправлене»).
    let (_, check) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/enhanced-check"),
        &app.manager(),
        None,
    )
    .await;
    assert!(
        !check["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("payer_residence_blacklist")),
        "{check}"
    );
    assert_eq!(check["countries"], json!([]), "{check}");
    // "Nobody over 25 %" clears the list.
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({ "beneficial_owners_none": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["answers"]["beneficial_owners"], json!([]));
}

#[tokio::test]
async fn another_payer_or_address_ends_the_link_and_the_purge_removes_it() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, patient) = lead_with_payer(&app, "reset").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let (status, _) = patch(&app, &token, &session, json!({ "occupation": "Kaufmann" })).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let document: Uuid = body["identity_documents"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // The same payer at another address: the link ends and — the holder of
    // the new address may be somebody else (QA 2026-10-06) — the answers go
    // and the files are withdrawn as for another payer.
    let mut moved = viktor();
    moved["email"] = json!("viktor.neu@example.com");
    name_payer(&app, lead_id, &patient, moved).await;
    let reason: Option<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM lead_payer_links WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("email_changed"));
    let (status, _) = as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::GONE);
    let (occupation, withdrawn): (Option<String>, bool) = sqlx::query_as(
        r#"SELECT s.occupation,
                  (SELECT u.withdrawn_at IS NOT NULL FROM lead_portal_uploads u
                   WHERE u.document_id = $2)
           FROM lead_payer_statements s WHERE s.lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(document)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!((occupation, withdrawn), (None, true));
    let resets = audit_contexts(pool, "payer_questionnaire_reset", lead_id).await;
    assert_eq!(resets.len(), 1);
    assert_eq!(resets[0].1["reason"], "email_changed", "{:?}", resets[0]);

    // Another payer: the link ends, the answers go, the files are withdrawn
    // (the documents stay with the lead for staff).
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass-neu.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let current_copy: Uuid = body["identity_documents"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    // The same file again in the same place is not stored twice.
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass-neu.pdf").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "duplicate_document", "{body}");
    let mut other = viktor();
    other["first_name"] = json!("Ben");
    other["email"] = json!("ben.zahler@example.com");
    name_payer(&app, lead_id, &patient, other).await;
    let (status, body) =
        as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    let reasons: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT revoked_reason FROM lead_payer_links WHERE lead_id = $1 ORDER BY created_at",
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(reasons.last().unwrap().as_deref(), Some("payer_changed"));
    let cleared: (
        Option<String>,
        Option<chrono::DateTime<chrono::Utc>>,
        bool,
        bool,
    ) = sqlx::query_as(
        r#"SELECT s.occupation, s.privacy_ack_at,
                      (SELECT u.withdrawn_at IS NOT NULL FROM lead_portal_uploads u
                       WHERE u.document_id = $2),
                      (SELECT d.storage_key IS NOT NULL FROM documents d WHERE d.id = $2)
               FROM lead_payer_statements s WHERE s.lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(document)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(cleared, (None, None, true, true));
    let resets = audit_contexts(pool, "payer_questionnaire_reset", lead_id).await;
    assert_eq!(resets.len(), 2);
    assert_eq!(resets[1].1["reason"], "payer_changed", "{:?}", resets[1]);
    // The previous payer's copy is archived as such: kept with the lead, not
    // current (owner 2026-10-24); so is the copy of before the address
    // change.
    let (status, name, file_kept): (String, String, bool) = sqlx::query_as(
        "SELECT status, auto_name, storage_key IS NOT NULL FROM documents WHERE id = $1",
    )
    .bind(current_copy)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(status, "archived");
    assert!(name.starts_with("Früherer Zahler – "), "{name}");
    assert!(file_kept);
    assert_eq!(
        resets[1].1["archived_previous_payer_documents"],
        json!([current_copy]),
        "{:?}",
        resets[1]
    );
    let first_status: String = sqlx::query_scalar("SELECT status FROM documents WHERE id = $1")
        .bind(document)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(first_status, "archived");
    assert_eq!(
        resets[0].1["archived_previous_payer_documents"],
        json!([document]),
        "{:?}",
        resets[0]
    );

    // The newly named payer and contact consent need a freshly submitted
    // request before another invitation can be issued.
    let (status, refused) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "request_not_submitted", "{refused}");
    submit_request(&app, lead_id).await;
    // A converted lead's link stops working.
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let (status, _) = as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::OK);
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Mia', 'Muster', '1990-01-01', 'female', $2)
           RETURNING id"#,
    )
    .bind(format!("PT-PAYER-{}", Uuid::new_v4().simple()))
    .bind(app.suite.admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE leads SET converted_patient_id = $2 WHERE id = $1")
        .bind(lead_id)
        .bind(patient_id)
        .execute(pool)
        .await
        .unwrap();
    let (status, body) =
        as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["code"], "link_revoked");
    let (status, refused) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "lead_converted");
    let (status, _) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "staff still read it");

    // The purge of an unconverted lead takes statement, links and e-mails.
    let (purged, _) = lead_with_payer(&app, "purge").await;
    let (token, _) = send_link(&app, purged, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{purged}/failed-flow"),
        &app.manager(),
        Some(json!({ "resolution": "delete", "reason": "not_our_lead" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let left: (i64, i64, i64, i64, i64) = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM lead_payer_statements WHERE lead_id = $1),
                  (SELECT count(*) FROM lead_payer_statement_archive WHERE lead_id = $1),
                  (SELECT count(*) FROM lead_payer_links WHERE lead_id = $1),
                  (SELECT count(*) FROM lead_payer_link_emails WHERE lead_id = $1),
                  (SELECT count(*) FROM lead_portal_uploads WHERE lead_id = $1)"#,
    )
    .bind(purged)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(left, (0, 0, 0, 0, 0));
    let (status, _) = as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// The answers of a payer that sent them through the link: everything of
/// them the page could show, as text.
const OLD_ANSWERS: [&str; 7] = [
    "P1234567",
    "Graz",
    "Ringstraße",
    "Kaufmann",
    "Beispielbank",
    "BH Wien",
    "pass.pdf",
];

/// The staff form of the declaration as the wizard sends it back: every key it
/// edits, as stored.
fn staff_form(current: &Value) -> serde_json::Map<String, Value> {
    let mut form = serde_json::Map::new();
    for key in [
        "payer_kind",
        "acts_on_own_account",
        "beneficial_owner_name",
        "beneficial_owner_note",
        "source_of_funds",
        "source_of_funds_description",
        "source_of_funds_document_id",
        "payer_type",
        "organisation_name",
        "first_name",
        "last_name",
        "date_of_birth",
        "place_of_birth",
        "street",
        "zip",
        "city",
        "country",
        "citizenships",
        "relationship_kind",
        "relationship",
        "email",
        "phone",
    ] {
        form.insert(key.to_string(), current[key].clone());
    }
    form.insert("payer_informed".into(), json!(true));
    form
}

/// Staff save the declaration with `change` applied to the stored form;
/// returns the saved declaration.
async fn staff_save(
    app: &PayerApp,
    lead_id: Uuid,
    change: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Value {
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let (_, stored) = with_login(app, "GET", &path, &app.manager(), None).await;
    let mut form = staff_form(&stored["declaration"]);
    change(&mut form);
    let (status, saved) = with_login(
        app,
        "POST",
        &path,
        &app.manager(),
        Some(Value::Object(form)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    saved["declaration"].clone()
}

/// QA 2026-10-06 (S1): the payer's address changes after the payer sent the
/// answers. Whoever holds the new address opens a new link: it shows none of
/// the old answers, no payment route, no files and no acknowledgement — and
/// a link to a payer nobody answered for yet prefills what the lead entered
/// about the payer (owner 2026-10-10), while a link after a payer's answers
/// shows the name and the relationship only.
///
/// QA retest 2026-10-06 (R2-a): the declaration still holds the identity the
/// old address's payer stated, so the lead's cabinet keeps hiding it and does
/// not change the payer until staff name another payer.
#[tokio::test]
async fn a_new_address_gets_a_link_without_the_previous_answers() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, patient) = lead(&app, "address").await;
    let mut named = viktor();
    named["street"] = json!("Leadweg 3");
    named["zip"] = json!("10115");
    named["city"] = json!("Berlin");
    named["country"] = json!("DE");
    named["phone"] = json!("+49 30 5550100");
    name_payer(&app, lead_id, &patient, named).await;
    submit_request(&app, lead_id).await;
    // A historic expected total (the column stays; nothing writes it since
    // the endpoint was removed 2026-10-22).
    sqlx::query(
        "INSERT INTO lead_payer_statements (lead_id, source, estimated_total_eur)
         VALUES ($1, 'link', 500)
         ON CONFLICT (lead_id) DO UPDATE SET estimated_total_eur = EXCLUDED.estimated_total_eur",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();

    // A fresh link: what the lead entered about the payer, as editable
    // defaults (owner 2026-10-10, QA C4-f); never an identity document.
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    let headers = [
        ("X-Payer-Link", token.as_str()),
        ("X-Payer-Session", session.as_str()),
    ];
    let (status, fresh) = as_payer(&app, "GET", QUESTIONNAIRE, &headers, None).await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    let answers = &fresh["answers"];
    assert_eq!(answers["first_name"], "Viktor", "{fresh}");
    assert_eq!(answers["last_name"], "Zahler");
    assert_eq!(answers["relationship_kind"], "friend");
    for (key, value) in [
        ("date_of_birth", json!("1970-05-01")),
        ("citizenships", json!(["AT"])),
        ("street", json!("Leadweg 3")),
        ("zip", json!("10115")),
        ("city", json!("Berlin")),
        ("country", json!("DE")),
        ("phone", json!("+49 30 5550100")),
    ] {
        assert_eq!(answers[key], value, "{key}: {fresh}");
    }
    for key in [
        "birth_place",
        "id_document_type",
        "id_document_number",
        "id_issuing_country",
        "id_valid_until",
    ] {
        assert!(answers[key].is_null(), "{key}: {fresh}");
    }
    let missing = fresh["missing_for_submit"].as_array().unwrap();
    for key in ["date_of_birth", "citizenships", "street", "country"] {
        assert!(!missing.contains(&json!(key)), "{key}: {fresh}");
    }
    assert!(missing.contains(&json!("birth_place")), "{fresh}");

    // The payer answers, uploads the identity document and sends.
    consent(&app, &token, &session).await;
    let (status, body) = patch(&app, &token, &session, person_answers()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let document: Uuid = body["identity_documents"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let (status, body) = as_payer(
        &app,
        "POST",
        SUBMIT,
        &headers,
        Some(json!({ "declared_correct": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "submitted");
    let first_submitted_at = body["submitted_at"].clone();
    assert!(first_submitted_at.is_string(), "{body}");
    let link_path = format!("/api/v1/leads/{lead_id}/payer-link");
    let (_, before) = with_login(&app, "GET", &link_path, &app.manager(), None).await;
    assert_eq!(
        before["previous_questionnaires"],
        json!([]),
        "the current statement is never a previous one: {before}"
    );

    // Staff change the payer's address: the same payer, another e-mail.
    let declaration_path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let (_, stored) = with_login(&app, "GET", &declaration_path, &app.manager(), None).await;
    let current = &stored["declaration"];
    assert_eq!(current["payment_method"], "bank_transfer", "{stored}");
    let adopted_at = current["identity_adopted_at"].clone();
    assert!(adopted_at.is_string(), "the adoption is recorded: {stored}");
    let saved = staff_save(&app, lead_id, |form| {
        form.insert("email".into(), json!("viktor.neu@example.com"));
    })
    .await;
    let saved = &saved;
    assert_eq!(saved["email"], "viktor.neu@example.com", "{saved}");
    assert_eq!(
        saved["identity_adopted_at"], adopted_at,
        "a staff save for the same payer keeps the record: {saved}"
    );
    for key in [
        "payment_method",
        "account_country",
        "account_holder",
        "bank_name",
        "via_third_party",
    ] {
        assert!(saved[key].is_null(), "section 8 goes: {key}: {saved}");
    }
    let reason: Option<String> = sqlx::query_scalar(
        "SELECT revoked_reason FROM lead_payer_links WHERE lead_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(reason.as_deref(), Some("email_changed"));
    let row: (
        Option<String>,
        Option<String>,
        bool,
        Option<String>,
        Option<String>,
        bool,
    ) = sqlx::query_as(
        r#"SELECT s.id_document_number, s.occupation,
                      s.privacy_ack_at IS NULL AND s.submitted_at IS NULL
                          AND s.declared_correct_at IS NULL AND s.adopted_at IS NULL,
                      s.confirmed_email, s.estimated_total_eur::text,
                      (SELECT u.withdrawn_at IS NOT NULL FROM lead_portal_uploads u
                       WHERE u.document_id = $2)
               FROM lead_payer_statements s WHERE s.lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(document)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (None, None, true, None, Some("500.00".to_string()), true),
        "only staff's expected total stays"
    );
    let resets = audit_contexts(pool, "payer_questionnaire_reset", lead_id).await;
    assert_eq!(resets.len(), 1, "{resets:?}");
    let context = &resets[0].1;
    assert_eq!(context["reason"], "email_changed", "{context}");
    assert_eq!(context["withdrawn_uploads"], 1, "{context}");
    assert!(
        context["payment_route_cleared"]
            .as_array()
            .unwrap()
            .contains(&json!("bank_name")),
        "{context}"
    );
    for value in OLD_ANSWERS {
        assert!(!context.to_string().contains(value), "{value}: {context}");
    }
    // The sent statement of before stays readable for staff (QA 2026-10-25,
    // map item 95): who sent it, when, when it was superseded and its
    // archived identity document — names and dates only, no answers.
    let archived_statement = context["archived_statement"].clone();
    assert!(archived_statement.is_string(), "{context}");
    let (status, after) = with_login(&app, "GET", &link_path, &app.manager(), None).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    let previous = after["previous_questionnaires"].as_array().unwrap();
    assert_eq!(previous.len(), 1, "{after}");
    let first_previous = &previous[0];
    assert_eq!(
        first_previous["statement_id"], archived_statement,
        "{after}"
    );
    assert_eq!(first_previous["payer_name"], "Viktor Zahler", "{after}");
    assert_eq!(first_previous["payer_kind"], "third_party", "{after}");
    assert_eq!(first_previous["payer_type"], "person", "{after}");
    assert_eq!(
        first_previous["submitted_at"], first_submitted_at,
        "{after}"
    );
    assert_eq!(
        first_previous["archived_reason"], "email_changed",
        "{after}"
    );
    assert!(first_previous["archived_at"].is_string(), "{after}");
    assert_eq!(first_previous["document_id"], json!(document), "{after}");
    for value in OLD_ANSWERS {
        assert!(
            !first_previous.to_string().contains(value),
            "{value}: {after}"
        );
    }
    assert!(after["questionnaire"]["submitted_at"].is_null(), "{after}");
    let (archived_name, archived_answers): (Option<String>, Value) = sqlx::query_as(
        "SELECT payer_name, statement -> 'answers' FROM lead_payer_statement_archive WHERE id = $1",
    )
    .bind(
        archived_statement
            .as_str()
            .unwrap()
            .parse::<Uuid>()
            .unwrap(),
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(archived_name.as_deref(), Some("Viktor Zahler"));
    assert_eq!(archived_answers["id_document_number"], "P1234567");
    assert_eq!(archived_answers["occupation"], "Kaufmann");
    // The statement is reset, but the declaration still holds the identity
    // the payer stated (QA retest R2-a): the lead's cabinet shows the name,
    // the type, the relationship and the own consent only, and does not
    // change the payer.
    let request_path = format!("/api/v1/me/lead-requests/{lead_id}");
    let (_, request) = with_login(&app, "GET", &request_path, &patient, None).await;
    let shown = &request["payer"];
    assert_eq!(shown["answered_by_payer"], true, "{request}");
    assert_eq!(shown["payer_type"], "person");
    assert_eq!(shown["first_name"], "Viktor");
    assert_eq!(shown["last_name"], "Zahler");
    assert_eq!(shown["relationship_kind"], "other");
    assert!(shown["contact_consent_at"].is_string(), "{request}");
    for hidden in [
        "date_of_birth",
        "street",
        "zip",
        "city",
        "country",
        "citizenships",
        "email",
        "phone",
    ] {
        assert!(shown[hidden].is_null(), "{hidden}: {request}");
    }
    for value in [
        "1970-05-01",
        "Ringstraße",
        "Wien",
        "Graz",
        "viktor.neu@example.com",
    ] {
        assert!(!request.to_string().contains(value), "{value}: {request}");
    }
    let mut renamed_by_lead = viktor();
    renamed_by_lead["street"] = json!("Leadweg 5");
    let (status, refused) = with_login(
        &app,
        "POST",
        &format!("{request_path}/payer"),
        &patient,
        Some(renamed_by_lead),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "payer_answered_by_payer");
    // Another staff save for the same payer keeps the record.
    let saved = staff_save(&app, lead_id, |form| {
        form.insert("phone".into(), json!("+43 1 5550199"));
    })
    .await;
    assert_eq!(saved["phone"], "+43 1 5550199", "{saved}");
    assert_eq!(saved["identity_adopted_at"], adopted_at, "{saved}");
    let (_, request) = with_login(&app, "GET", &request_path, &patient, None).await;
    assert_eq!(request["payer"]["answered_by_payer"], true, "{request}");
    assert!(request["payer"]["phone"].is_null(), "{request}");

    // The new address opens a new link: nothing of the old answers.
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    {
        let received = app.fake.received.lock().unwrap();
        assert_eq!(received.last().unwrap()["to"], "viktor.neu@example.com");
    }
    let session = open_session(&app, &token).await;
    let headers = [
        ("X-Payer-Link", token.as_str()),
        ("X-Payer-Session", session.as_str()),
    ];
    let (status, opened) = as_payer(&app, "GET", OPEN, &headers, None).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["state"], "active", "{opened}");
    let (status, shown) = as_payer(&app, "GET", QUESTIONNAIRE, &headers, None).await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert_eq!(shown["state"], "draft", "{shown}");
    assert_eq!(shown["email"], "viktor.neu@example.com");
    assert!(shown["privacy"]["acknowledged_at"].is_null(), "{shown}");
    assert!(shown["submitted_at"].is_null());
    assert!(shown["declared_correct_at"].is_null());
    assert_eq!(shown["identity_documents"], json!([]), "{shown}");
    assert_eq!(shown["funds_proof_documents"], json!([]), "{shown}");
    for key in [
        "payment_method",
        "account_country",
        "account_holder",
        "bank_name",
        "via_third_party",
    ] {
        assert!(shown["payment_route"][key].is_null(), "{key}: {shown}");
    }
    let answers = &shown["answers"];
    assert_eq!(answers["first_name"], "Viktor", "{shown}");
    assert_eq!(answers["last_name"], "Zahler");
    for key in [
        "salutation",
        "date_of_birth",
        "birth_place",
        "birth_country",
        "street",
        "zip",
        "city",
        "country",
        "phone",
        "id_document_type",
        "id_document_number",
        "id_issuing_authority",
        "id_issuing_country",
        "id_valid_until",
        "occupation",
        "pep_self",
        "pep_related",
        "high_risk_country",
        "sanctions_links",
    ] {
        assert!(answers[key].is_null(), "{key}: {shown}");
    }
    assert_eq!(answers["citizenships"], json!([]), "{shown}");
    assert_eq!(answers["funds_sources"], json!([]), "{shown}");
    for value in OLD_ANSWERS.iter().chain(["1970-05-01", "Leadweg"].iter()) {
        assert!(!shown.to_string().contains(value), "{value}: {shown}");
    }
    assert_eq!(shown["missing_for_submit"][0], "privacy_ack", "{shown}");
    let (status, refused) = patch(&app, &token, &session, json!({ "occupation": "Händler" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["code"], "payer_consent_required");

    // Staff name another payer (another last name): the record goes, the
    // lead's cabinet may name the payer again.
    let saved = staff_save(&app, lead_id, |form| {
        form.insert("last_name".into(), json!("Zahler-Neu"));
    })
    .await;
    assert_eq!(saved["last_name"], "Zahler-Neu", "{saved}");
    assert!(saved["identity_adopted_at"].is_null(), "{saved}");
    let adopted: (Option<String>, Option<Value>) = sqlx::query_as(
        "SELECT identity_adopted_at::text, identity_adopted_key FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(adopted, (None, None));
    let (_, request) = with_login(&app, "GET", &request_path, &patient, None).await;
    assert_eq!(request["payer"]["answered_by_payer"], false, "{request}");
    assert_eq!(request["payer"]["last_name"], "Zahler-Neu", "{request}");
    // The draft of the new address was never sent: nothing to keep of it.
    let (_, after_rename) = with_login(&app, "GET", &link_path, &app.manager(), None).await;
    assert_eq!(
        after_rename["previous_questionnaires"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "a draft is not archived: {after_rename}"
    );
    name_payer(&app, lead_id, &patient, viktor()).await;

    // The payer answers once more and sends; then staff change the surname
    // (another person): that statement is listed first, the older one after
    // it (QA 2026-10-25, map item 95).
    submit_request(&app, lead_id).await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    let headers = [
        ("X-Payer-Link", token.as_str()),
        ("X-Payer-Session", session.as_str()),
    ];
    consent(&app, &token, &session).await;
    let (status, body) = patch(&app, &token, &session, person_answers()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass-2.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let second_document: Uuid = body["identity_documents"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let (status, body) = as_payer(
        &app,
        "POST",
        SUBMIT,
        &headers,
        Some(json!({ "declared_correct": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let second_submitted_at = body["submitted_at"].clone();
    let saved = staff_save(&app, lead_id, |form| {
        form.insert("last_name".into(), json!("Anders"));
    })
    .await;
    assert_eq!(saved["last_name"], "Anders", "{saved}");
    let (status, listed) = with_login(&app, "GET", &link_path, &app.manager(), None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let previous = listed["previous_questionnaires"].as_array().unwrap();
    assert_eq!(previous.len(), 2, "{listed}");
    assert_eq!(previous[0]["payer_name"], "Viktor Zahler", "{listed}");
    assert_eq!(previous[0]["submitted_at"], second_submitted_at, "{listed}");
    assert_eq!(previous[0]["archived_reason"], "payer_changed", "{listed}");
    assert_eq!(
        previous[0]["document_id"],
        json!(second_document),
        "{listed}"
    );
    assert_eq!(previous[1]["submitted_at"], first_submitted_at, "{listed}");
    assert_eq!(previous[1]["document_id"], json!(document), "{listed}");
    assert!(
        listed["questionnaire"]["submitted_at"].is_null(),
        "the new payer's statement is current, not previous: {listed}"
    );
    let (archived_status, archived_name): (String, String) =
        sqlx::query_as("SELECT status, auto_name FROM documents WHERE id = $1")
            .bind(second_document)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(archived_status, "archived");
    assert!(
        archived_name.starts_with("Früherer Zahler – "),
        "{archived_name}"
    );
}

#[tokio::test]
async fn withdrawing_payer_contact_consent_revokes_the_existing_link() {
    let Some(app) = payer_app().await else {
        return;
    };
    let (lead_id, patient) = lead_with_payer(&app, "consent-withdrawn").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let mut payer = viktor();
    payer["contact_consent"] = json!(false);
    name_payer(&app, lead_id, &patient, payer).await;
    let (status, body) = as_payer(&app, "POST", CODE, &[("X-Payer-Link", &token)], None).await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["code"], "link_revoked", "{body}");
    let reason: Option<String> = sqlx::query_scalar("SELECT revoked_reason FROM lead_payer_links WHERE lead_id = $1 ORDER BY created_at DESC LIMIT 1")
        .bind(lead_id).fetch_one(app.pool()).await.unwrap();
    assert_eq!(reason.as_deref(), Some("consent_withdrawn"));
}

#[tokio::test]
async fn issuing_a_paying_parent_cabinet_login_revokes_an_older_payer_link() {
    let Some(app) = payer_app().await else {
        return;
    };
    let (lead_id, patient) = lead_with_payer(&app, "parent-access").await;
    let contact_id = Uuid::new_v4();
    let email = format!("payer-parent-{}@example.com", contact_id.simple());
    let mut payer = viktor();
    payer["email"] = json!(email);
    payer["relationship_kind"] = json!("parent");
    // Named again before the send (the sent form is read-only, owner 2026-10-26).
    sqlx::query("UPDATE leads SET portal_submitted_at = NULL WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    name_payer(&app, lead_id, &patient, payer).await;
    submit_request(&app, lead_id).await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    // Correcting the lead's age and giving the named parent cabinet access
    // changes how that same payer answers; the old independent link must close.
    sqlx::query("UPDATE leads SET date_of_birth = (CURRENT_DATE - INTERVAL '10 years')::date, trusted_contacts = $2 WHERE id = $1")
        .bind(lead_id)
        .bind(json!([{ "id": contact_id, "name": "Viktor Zahler", "relation": "father", "email": email }]))
        .execute(app.pool()).await.unwrap();
    let (status, issued) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/portal-guardians"),
        &app.manager(),
        Some(json!({ "trusted_contact_id": contact_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let reason: Option<String> = sqlx::query_scalar("SELECT revoked_reason FROM lead_payer_links WHERE lead_id = $1 ORDER BY created_at DESC LIMIT 1")
        .bind(lead_id).fetch_one(app.pool()).await.unwrap();
    assert_eq!(reason.as_deref(), Some("payer_has_cabinet_login"));
    let (status, rejected) = as_payer(&app, "POST", CODE, &[("X-Payer-Link", &token)], None).await;
    assert_eq!(status, StatusCode::GONE, "{rejected}");
    assert_eq!(rejected["code"], "link_revoked", "{rejected}");
}

/// The payer's invitation and code are followed like the sign-in e-mails
/// (owner request 2026-10-24): a bounce is stored and told once to the staff
/// member who sent the link, also for the code the payer asked for, without
/// the payer's address or name.
#[tokio::test]
async fn an_undelivered_payer_e_mail_is_told_once_to_who_sent_the_link() {
    let Some(app) = payer_app().await else { return };
    let (lead_id, _) = lead_with_payer(&app, "bounce").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let (status, body) = as_payer(&app, "POST", CODE, &[("X-Payer-Link", &token)], None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let message = |kind: &'static str| {
        let pool = app.pool().clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT provider_message_id FROM lead_payer_link_emails
                 WHERE lead_id = $1 AND kind = $2 AND status = 'sent'",
            )
            .bind(lead_id)
            .bind(kind)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let invitation = message("invitation").await;
    let code = message("code").await;
    {
        let mut statuses = app.fake.statuses.lock().unwrap();
        statuses.insert(
            invitation.clone(),
            json!({ "id": invitation, "status": "delivered" }),
        );
        statuses.insert(
            code.clone(),
            json!({ "id": code, "status": "bounced", "smtp_code": "550" }),
        );
    }
    // Other tests of this binary send e-mails too: sync until ours settled.
    for _ in 0..20 {
        gmed_server::mail::delivery::sync_due(&app.state).await;
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM lead_payer_link_emails
             WHERE lead_id = $1 AND status = 'sent' AND NOT delivery_final",
        )
        .bind(lead_id)
        .fetch_one(app.pool())
        .await
        .unwrap();
        if open == 0 {
            break;
        }
    }
    let stored: Vec<(String, Option<String>, bool)> = sqlx::query_as(
        "SELECT kind, delivery_status, delivery_final FROM lead_payer_link_emails
         WHERE lead_id = $1 AND status = 'sent' ORDER BY kind",
    )
    .bind(lead_id)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(
        stored,
        vec![
            ("code".to_string(), Some("bounced".to_string()), true),
            (
                "invitation".to_string(),
                Some("delivered".to_string()),
                true
            ),
        ]
    );
    let manager_id = app
        .users
        .iter()
        .find(|(role, _)| *role == "patient_manager")
        .unwrap()
        .1;
    let notices: Vec<(Uuid, String, Option<String>, Option<Value>)> = sqlx::query_as(
        "SELECT user_id, title, body, params FROM user_notifications
         WHERE kind = 'payer_link_email_undelivered' AND entity_type = 'lead' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].0, manager_id);
    assert_eq!(
        notices[0].3,
        Some(json!({ "email": "code", "delivery_status": "bounced" }))
    );
    // The wizard's payer panel shows both e-mails with their delivery.
    let (status, panel) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{panel}");
    let emails = panel["link"]["emails"].as_array().unwrap();
    assert_eq!(emails.len(), 2, "{panel}");
    assert_eq!(emails[0]["kind"], "invitation");
    assert_eq!(emails[0]["delivery_status"], "delivered");
    assert!(emails[0]["delivery_updated_at"].is_string(), "{panel}");
    assert_eq!(emails[1]["kind"], "code");
    assert_eq!(emails[1]["delivery_status"], "bounced");
    let shown = format!("{} {:?}", notices[0].1, notices[0].2);
    assert!(
        !shown.contains("viktor") && !shown.contains("Zahler"),
        "{shown}"
    );

    // A later problem word of the same message adds no second notice.
    sqlx::query(
        "UPDATE lead_payer_link_emails SET delivery_final = false, delivery_checked_at = NULL
         WHERE lead_id = $1 AND kind = 'code'",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    app.fake
        .statuses
        .lock()
        .unwrap()
        .insert(code.clone(), json!({ "id": code, "status": "complained" }));
    for _ in 0..20 {
        gmed_server::mail::delivery::sync_due(&app.state).await;
        let status: Option<String> = sqlx::query_scalar(
            "SELECT delivery_status FROM lead_payer_link_emails
             WHERE lead_id = $1 AND kind = 'code' AND status = 'sent'",
        )
        .bind(lead_id)
        .fetch_one(app.pool())
        .await
        .unwrap();
        if status.as_deref() == Some("complained") {
            break;
        }
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications
         WHERE kind = 'payer_link_email_undelivered' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(count, 1);
}

async fn patient_consents(
    pool: &PgPool,
    lead_id: Uuid,
) -> (
    Option<chrono::DateTime<chrono::Utc>>,
    Option<chrono::DateTime<chrono::Utc>>,
) {
    sqlx::query_as(
        r#"SELECT contact_consent_at, cost_estimate_consent_at
           FROM lead_payer_declarations WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// QA 2026-10-25, F-G2 (S1): the lead names the payer in the cabinet without
/// a date of birth (optional there) and gives both consents; staff complete
/// the date of birth in the wizard. That completes the same payer: both
/// consents, the payer's link and the record that the payer was informed
/// stay. Only a date of birth already set and changed names another payer.
#[tokio::test]
async fn staff_completing_the_payers_date_of_birth_keep_consents_and_link() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, patient) = lead(&app, "dob-completed").await;
    let mut without_birth = viktor();
    without_birth
        .as_object_mut()
        .unwrap()
        .remove("date_of_birth");
    name_payer(&app, lead_id, &patient, without_birth).await;
    let (status, consented) = with_login(
        &app,
        "POST",
        &format!("/api/v1/me/lead-requests/{lead_id}/payer/cost-estimate-consent"),
        &patient,
        Some(json!({ "consent": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consented}");
    submit_request(&app, lead_id).await;
    let consents = patient_consents(pool, lead_id).await;
    assert!(consents.0.is_some() && consents.1.is_some(), "{consents:?}");
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let informed: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT payer_informed_at FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(informed.is_some(), "the invitation informs the payer");

    // Staff add the date of birth: the same payer.
    let saved = staff_save(&app, lead_id, |form| {
        form.insert("date_of_birth".into(), json!("1958-03-14"));
    })
    .await;
    assert_eq!(saved["date_of_birth"], "1958-03-14", "{saved}");
    assert_eq!(patient_consents(pool, lead_id).await, consents);
    assert_eq!(active_links(pool, lead_id).await, 1);
    let (status, opened) =
        as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    let still_informed: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT payer_informed_at FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(still_informed, informed);
    let (_, request) = with_login(
        &app,
        "GET",
        &format!("/api/v1/me/lead-requests/{lead_id}"),
        &patient,
        None,
    )
    .await;
    let missing = request["progress"]["missing_for_submit"].to_string();
    assert!(
        !missing.contains("payer_contact_consent") && !missing.contains("payer_cost_estimate"),
        "{request}"
    );
    let saves = audit_contexts(pool, "update_lead_payer_declaration", lead_id).await;
    assert_eq!(
        saves.last().unwrap().1["identity_changed"],
        false,
        "{saves:?}"
    );

    // Staff change the date of birth already set: another person.
    staff_save(&app, lead_id, |form| {
        form.insert("date_of_birth".into(), json!("1959-03-14"));
    })
    .await;
    assert_eq!(patient_consents(pool, lead_id).await, (None, None));
    assert_eq!(active_links(pool, lead_id).await, 0);
    let reason: Option<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM lead_payer_links WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("payer_changed"));
    let (status, body) =
        as_payer(&app, "GET", OPEN, &[("X-Payer-Link", token.as_str())], None).await;
    assert_eq!(status, StatusCode::GONE, "{body}");
}

/// The payer's stored triggers (key, active) of `keys`.
async fn stored_payer_triggers(pool: &PgPool, lead_id: Uuid, keys: &[&str]) -> Vec<(String, bool)> {
    let triggers: Option<Value> =
        sqlx::query_scalar("SELECT triggers FROM lead_risk_assessments WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_optional(pool)
            .await
            .unwrap();
    triggers
        .and_then(|triggers| triggers.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter(|trigger| {
            trigger["subject"] == "payer"
                && keys.contains(&trigger["key"].as_str().unwrap_or_default())
        })
        .map(|trigger| {
            (
                trigger["key"].as_str().unwrap().to_string(),
                trigger["active"].as_bool().unwrap_or(false),
            )
        })
        .collect()
}

async fn assessment_started(pool: &PgPool, lead_id: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT started_at IS NOT NULL FROM lead_risk_assessments WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_optional(pool)
    .await
    .unwrap()
    .unwrap_or(false)
}

/// Owner decision 2026-10-25 «Рахувати лише відправлене» for the payer link:
/// the payer's draft «Ja» (PEP, a black-list citizenship) fires no stored
/// trigger — staff's enhanced check and the risk assessment do not see it —
/// yet the payer's form asks the proof of funds by the draft; corrected to
/// «Nein» before the submit, nothing is left.
#[tokio::test]
async fn a_payer_draft_counts_only_once_submitted() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "draft").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    assert!(assessment_started(pool, lead_id).await);
    let check_path = format!("/api/v1/leads/{lead_id}/enhanced-check");
    let (status, body) = patch(&app, &token, &session, person_answers()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["funds_proof_required"], false, "{body}");

    // A draft PEP «Ja» and a black-list citizenship: the form asks the proof
    // of funds at once …
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({
            "citizenships": ["AT", "IR"],
            "pep_self": true,
            "pep_self_details": "Gemeinderat 2015–2020"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["funds_proof_required"], true, "{body}");
    assert!(
        body["missing_for_submit"]
            .as_array()
            .unwrap()
            .contains(&json!("funds_proof_upload")),
        "{body}"
    );
    // … and staff's view of the questionnaire shows the level it asks by …
    let (_, info) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        None,
    )
    .await;
    assert!(
        info["questionnaire"]["check_level"].as_u64().unwrap() >= 2,
        "{info}"
    );
    // … but nothing is stored: no trigger, no hold, no enhanced check.
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T6", "T14", "T15"]).await,
        vec![]
    );
    assert!(info["risk_hold"].is_null(), "{info}");
    let (_, check) = with_login(&app, "GET", &check_path, &app.manager(), None).await;
    assert_eq!(check["required"], false, "{check}");

    // Corrected to «Nein» before the submit: the form no longer asks for it.
    let (status, body) = patch(
        &app,
        &token,
        &session,
        json!({ "citizenships": ["AT"], "pep_self": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["funds_proof_required"], false, "{body}");
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["missing_for_submit"], json!([]), "{body}");
    let (status, body) = as_payer(
        &app,
        "POST",
        SUBMIT,
        &[
            ("X-Payer-Link", token.as_str()),
            ("X-Payer-Session", session.as_str()),
        ],
        Some(json!({ "declared_correct": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // Nothing of the corrected draft is left — not even an inactive row.
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T6", "T14", "T15"]).await,
        vec![]
    );
    let raised: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM lead_risk_events
           WHERE lead_id = $1
             AND triggers @> '[{"key": "T14", "subject": "payer"}]'::jsonb"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(raised, 0);
    let (_, check) = with_login(&app, "GET", &check_path, &app.manager(), None).await;
    assert_eq!(check["required"], false, "{check}");
}

/// A sent «Ja» counts at once and stays (the ratchet): the PEP knock-out
/// holds the link for the review; reopened for corrections, the draft
/// «Nein» keeps the stored trigger as it was (pending), and the submitted
/// «Nein» leaves it sticky, no longer active.
#[tokio::test]
async fn a_submitted_payer_yes_is_sticky() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "sticky").await;
    let path = format!("/api/v1/leads/{lead_id}/payer-link");
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let mut answers = person_answers();
    answers["pep_self"] = json!(true);
    answers["pep_self_details"] = json!("Gemeinderat 2015–2020");
    let (status, body) = patch(&app, &token, &session, answers).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["funds_proof_required"], true, "{body}");
    assert_eq!(stored_payer_triggers(pool, lead_id, &["T14"]).await, vec![]);
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = payer_upload(&app, FUNDS, &token, &session, "konto.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["missing_for_submit"], json!([]), "{body}");
    let (status, body) = as_payer(
        &app,
        "POST",
        SUBMIT,
        &[
            ("X-Payer-Link", token.as_str()),
            ("X-Payer-Session", session.as_str()),
        ],
        Some(json!({ "declared_correct": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T14"]).await,
        vec![("T14".to_string(), true)]
    );
    let (_, info) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(info["risk_hold"], "review", "{info}");
    let (_, check) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/enhanced-check"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(check["required"], true, "{check}");

    // Reopened (block D requested): the draft «Nein» withdraws nothing yet.
    let (status, requested) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/risk-assessment/decisions"),
        &app.staff("ceo"),
        Some(json!({
            "decision": "request_more",
            "reason": "The payer states the public office",
            "blocks": ["D"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{requested}");
    let (token, _) = send_link(&app, lead_id, json!({ "reopen": true })).await;
    let session = open_session(&app, &token).await;
    let (status, body) = patch(&app, &token, &session, json!({ "pep_self": false })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T14"]).await,
        vec![("T14".to_string(), true)]
    );
    // The form asks by the stored level, which the sent «Ja» keeps.
    assert_eq!(body["funds_proof_required"], true, "{body}");
    assert_eq!(body["missing_for_submit"], json!([]), "{body}");
    let (status, body) = as_payer(
        &app,
        "POST",
        SUBMIT,
        &[
            ("X-Payer-Link", token.as_str()),
            ("X-Payer-Session", session.as_str()),
        ],
        Some(json!({ "declared_correct": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T14"]).await,
        vec![("T14".to_string(), false)]
    );
}

/// Sends the payer's answers (`declared_correct`).
async fn submit_answers(app: &PayerApp, token: &str, session: &str) -> (StatusCode, Value) {
    as_payer(
        app,
        "POST",
        SUBMIT,
        &[("X-Payer-Link", token), ("X-Payer-Session", session)],
        Some(json!({ "declared_correct": true })),
    )
    .await
}

/// Raised events of the payer's `key`.
async fn payer_trigger_events(pool: &PgPool, lead_id: Uuid, key: &str) -> i64 {
    sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM lead_risk_events
           WHERE lead_id = $1
             AND triggers @> jsonb_build_array(jsonb_build_object('key', $2::text, 'subject', 'payer'))"#,
    )
    .bind(lead_id)
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Owner decision 2026-10-26, extending «Рахувати лише відправлене» to the
/// payment route of section 8: the payer's draft «cash» is kept on the
/// declaration (the payer's form asks by it: the proof of funds) but fires no
/// stored T9; changed to a bank transfer before the submit, nothing is left.
#[tokio::test]
async fn a_payer_draft_payment_route_counts_only_once_submitted() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "route-draft").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    assert!(assessment_started(pool, lead_id).await);
    let mut answers = person_answers();
    answers["payment_method"] = json!("cash");
    let (status, body) = patch(&app, &token, &session, answers).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["payment_route"]["payment_method"], "cash", "{body}");
    // The form asks by the draft: cash raises the level (T4 + T5 + T9) …
    assert_eq!(body["funds_proof_required"], true, "{body}");
    // … but nothing is stored.
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T8", "T9"]).await,
        vec![]
    );
    let (_, info) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        None,
    )
    .await;
    assert!(
        info["questionnaire"]["check_level"].as_u64().unwrap() >= 2,
        "{info}"
    );

    // Changed to a bank transfer and sent: nothing of the cash is left.
    let (status, body) = patch(&app, &token, &session, bank_transfer()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["funds_proof_required"], false, "{body}");
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["missing_for_submit"], json!([]), "{body}");
    let (status, body) = submit_answers(&app, &token, &session).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T8", "T9"]).await,
        vec![]
    );
    assert_eq!(payer_trigger_events(pool, lead_id, "T9").await, 0);
}

/// A sent «cash» counts at once and stays (the ratchet): reopened for
/// corrections, a draft bank transfer withdraws nothing; sent, T9 stays,
/// no longer active.
#[tokio::test]
async fn a_submitted_payer_cash_is_sticky() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "route-sticky").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let mut answers = person_answers();
    answers["payment_method"] = json!("cash");
    let (status, body) = patch(&app, &token, &session, answers).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_payer_triggers(pool, lead_id, &["T9"]).await, vec![]);
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = payer_upload(&app, FUNDS, &token, &session, "konto.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["missing_for_submit"], json!([]), "{body}");
    let (status, body) = submit_answers(&app, &token, &session).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), true)]
    );

    // Reopened: the draft bank transfer withdraws nothing yet.
    let (token, _) = send_link(&app, lead_id, json!({ "reopen": true })).await;
    let session = open_session(&app, &token).await;
    let (status, body) = patch(&app, &token, &session, bank_transfer()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), true)]
    );
    // Sent: T9 stays (sticky), no longer active.
    let (status, body) = submit_answers(&app, &token, &session).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), false)]
    );
}

/// A payment route the link did not write counts at once, also while the
/// payer's statement is a draft: staff's own route (set directly here, as a
/// migration would; the wizard's endpoint is tested in
/// `a_staff_payment_route_counts_at_once_while_the_payer_drafts`) fires T9 on
/// the next evaluation; a route the payer wrote
/// and staff changed afterwards is staff's.
#[tokio::test]
async fn a_payment_route_not_written_by_the_link_counts_at_once() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "route-staff").await;
    // Before any link: staff's cash fires at once.
    sqlx::query("UPDATE lead_payer_declarations SET payment_method = 'cash' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), true)],
        "staff's cash counts although the payer's statement is a draft"
    );

    // The payer drafts a bank transfer: the draft withdraws nothing …
    let (status, body) = patch(&app, &token, &session, person_answers()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), true)]
    );
    // … and staff changing that route (to a card) make it theirs: it counts
    // on the next evaluation, the statement still unsent.
    sqlx::query("UPDATE lead_payer_declarations SET payment_method = 'card' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let (status, body) = patch(&app, &token, &session, json!({ "occupation": "Händler" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), false)],
        "staff's card counts at once: T9 stays sticky, no longer active"
    );
}

/// Section 8 changed to a bank transfer (cash cleared the account fields).
fn bank_transfer() -> Value {
    json!({
        "payment_method": "bank_transfer",
        "account_country": "AT",
        "account_holder": "Viktor Zahler",
        "bank_name": "Beispielbank"
    })
}

/// `POST /leads/{id}/payer-declaration/payment-route` as `bearer`.
async fn staff_route(
    app: &PayerApp,
    lead_id: Uuid,
    bearer: &str,
    body: Value,
) -> (StatusCode, Value) {
    with_login(
        app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-declaration/payment-route"),
        bearer,
        Some(body),
    )
    .await
}

/// Staff's payment route in the wizard (owner 2026-10-26) counts at once,
/// also while the payer's own statement is a draft; the payer's later answer
/// on the link replaces it (last writer wins) and waits for the submit again.
#[tokio::test]
async fn a_staff_payment_route_counts_at_once_while_the_payer_drafts() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "route-wizard").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    assert!(assessment_started(pool, lead_id).await);
    // The payer drafts a bank transfer.
    let (status, body) = patch(&app, &token, &session, person_answers()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_payer_triggers(pool, lead_id, &["T9"]).await, vec![]);
    let declaration_path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let (_, read) = with_login(&app, "GET", &declaration_path, &app.manager(), None).await;
    assert_eq!(
        read["declaration"]["payment_route_source"], "payer",
        "{read}"
    );

    // Read-only roles see it, write nothing.
    for role in ["ceo_assistant", "billing"] {
        let (status, body) = staff_route(
            &app,
            lead_id,
            &app.staff(role),
            json!({ "payment_method": "card" }),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}: {body}");
    }
    let (status, _) = with_login(
        &app,
        "GET",
        &declaration_path,
        &app.staff("ceo_assistant"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Staff set cash: the route is staff's, T9 fires at once, the payer's
    // statement still a draft.
    let (status, saved) = staff_route(
        &app,
        lead_id,
        &app.manager(),
        json!({ "payment_method": "cash" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(saved["declaration"]["bank_name"].is_null(), "{saved}");
    assert_eq!(
        saved["declaration"]["payment_route_source"], "staff",
        "{saved}"
    );
    let marker: Option<String> = sqlx::query_scalar(
        "SELECT payment_route_marker FROM lead_payer_statements WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(marker, None, "the route is no longer the link's");
    let submitted: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT submitted_at FROM lead_payer_statements WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(
        submitted.is_none(),
        "the payer's statement is still a draft"
    );
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), true)]
    );

    // Staff change it to a bank transfer: T9 at once inactive.
    let (status, saved) = staff_route(
        &app,
        lead_id,
        &app.manager(),
        json!({
            "payment_method": "bank_transfer",
            "account_country": "AT",
            "account_holder": "Viktor Zahler",
            "bank_name": "Beispielbank"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), false)]
    );

    // The payer answers section 8 again: the payer's route wins and is the
    // payer's draft again — its cash waits for the submit.
    let (status, body) = patch(&app, &token, &session, json!({ "payment_method": "cash" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["payment_route"]["payment_method"], "cash", "{body}");
    let (_, read) = with_login(&app, "GET", &declaration_path, &app.manager(), None).await;
    assert_eq!(read["declaration"]["payment_method"], "cash", "{read}");
    assert_eq!(
        read["declaration"]["payment_route_source"], "payer",
        "{read}"
    );
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), false)],
        "the payer's draft cash is pending"
    );
}

const PAPER: &str = "/payer-questionnaire";

/// A staff upload of the paper path's questionnaire (multipart with a bearer).
async fn staff_paper_upload(
    app: &PayerApp,
    lead_id: Uuid,
    kind: &str,
    bearer: &str,
) -> (StatusCode, Value) {
    let boundary = format!("----gmed-boundary-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"ausweis.pdf\"\r\nContent-Type: application/pdf\r\n\r\n",
    );
    body.extend_from_slice(PDF);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/leads/{lead_id}{PAPER}/{kind}"))
        .header("Authorization", bearer)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let (status, _, body) = call(app, request).await;
    (status, body)
}

/// The paper path of a paying organisation (owner rule 2026-10-29, DEV QA
/// 2026-10-30): staff enter the signed paper Selbstauskunft into the payer's
/// own questionnaire — representative, identity document, beneficial owners,
/// PEP, sanctions links, payment route — with the link's validation; the
/// sent answers are staff's, end a link still out, identify the payer and
/// complete the organisation's GwG sheet, all before any risk decision.
#[tokio::test]
async fn staff_enter_an_organisations_paper_answers_like_the_link() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, patient) = lead(&app, "paper-org").await;
    name_payer(
        &app,
        lead_id,
        &patient,
        json!({
            "payer_kind": "third_party",
            "payer_type": "company",
            "organisation_name": "Beispiel Logistik GmbH",
            "country": "DE",
            "relationship_kind": "employer",
            "email": "kasse@example.com",
            "contact_consent": true
        }),
    )
    .await;
    submit_request(&app, lead_id).await;
    // A link went out first; the organisation answers on paper instead.
    send_link(&app, lead_id, json!({})).await;
    assert_eq!(active_links(pool, lead_id).await, 1);
    let path = format!("/api/v1/leads/{lead_id}{PAPER}");
    let manager = app.manager();

    let (status, read) = with_login(&app, "GET", &path, &manager, None).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["state"], "draft", "{read}");
    assert_eq!(read["payer_type"], "company", "{read}");
    assert_eq!(read["entered_by_staff"], false, "{read}");
    assert_eq!(
        read["answers"]["organisation_name"], "Beispiel Logistik GmbH",
        "{read}"
    );
    // Read-only roles look, write nothing.
    let (status, body) = with_login(
        &app,
        "POST",
        &format!("{path}/consent"),
        &app.staff("ceo_assistant"),
        Some(json!({ "acknowledged": true })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    // Staff transcribe in any order: the privacy notice the payer signed on
    // paper stays missing until recorded.
    let (status, body) = with_login(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "representative_first_name": "Vera" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["answers"]["representative_first_name"], "Vera");
    assert_eq!(body["missing_for_submit"][0], "privacy_ack", "{body}");
    let (status, body) = with_login(
        &app,
        "POST",
        &format!("{path}/consent"),
        &manager,
        Some(json!({ "acknowledged": true, "contact_channels": ["phone"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["privacy"]["acknowledged_at"].is_string(), "{body}");
    // The notice read on paper informs the payer: «Кто платит» needs no
    // separate tick (DEV QA 2026-10-30).
    let informed: bool = sqlx::query_scalar(
        "SELECT payer_informed_at IS NOT NULL FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(informed);

    // The link's validation: a person's key is refused for a company.
    let (status, body) = with_login(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "first_name": "Vera" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["field"], "first_name", "{body}");
    let (status, body) = with_login(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({
            "street": "Hafenstraße 1",
            "zip": "20457",
            "city": "Hamburg",
            "country": "DE",
            "legal_form": "GmbH",
            "payment_reason": "Der Arbeitgeber übernimmt die Behandlung",
            "register_court": "Amtsgericht Hamburg",
            "register_number": "HRB 12345",
            "representative_first_name": "Vera",
            "representative_last_name": "Vertreter",
            "representative_role": "Geschäftsführerin",
            "id_document_type": "id_card",
            "id_document_number": "L01X00T47",
            "id_issuing_authority": "Stadt Hamburg",
            "id_issuing_country": "DE",
            "id_valid_until": "2099-12-31",
            "beneficial_owners_none": true,
            "pep_self": false,
            "pep_related": false,
            "sanctions_links": false,
            "payment_method": "bank_transfer",
            "account_country": "DE",
            "account_holder": "Beispiel Logistik GmbH",
            "bank_name": "Hafenbank",
            "via_third_party": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["missing_for_submit"],
        json!(["id_document_upload"]),
        "{body}"
    );
    // The route staff transcribe is staff's and counts at once.
    let (route_by, marker): (Option<String>, Option<String>) = sqlx::query_as(
        r#"SELECT d.payment_route_entered_by, s.payment_route_marker
           FROM lead_payer_declarations d JOIN lead_payer_statements s USING (lead_id)
           WHERE d.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(route_by.as_deref(), Some("staff"));
    assert_eq!(marker, None);

    // The representative's identity document the organisation handed over.
    let (status, body) = staff_paper_upload(&app, lead_id, "identity-document", &manager).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["missing_for_submit"], json!([]), "{body}");
    let (access_kind, uploaded_by): (String, Option<Uuid>) = sqlx::query_as(
        "SELECT access_kind, uploaded_by FROM lead_portal_uploads WHERE lead_id = $1 AND kind = 'payer_identity'",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(access_kind, "staff");
    assert!(uploaded_by.is_some());

    // Staff confirm the paper form; without it nothing is sent.
    let (status, body) = with_login(&app, "POST", &format!("{path}/submit"), &manager, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "declaration_required", "{body}");
    let (status, body) = with_login(
        &app,
        "POST",
        &format!("{path}/submit"),
        &manager,
        Some(json!({ "declared_correct": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "submitted", "{body}");
    assert_eq!(body["entered_by_staff"], true, "{body}");
    let (source, answered_by): (String, Option<Uuid>) = sqlx::query_as(
        "SELECT source, answered_by_user FROM lead_payer_statements WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(source, "staff");
    assert!(answered_by.is_some());
    // The link still out is over: the organisation answered on paper.
    assert_eq!(active_links(pool, lead_id).await, 0);
    let reason: Option<String> = sqlx::query_scalar(
        "SELECT revoked_reason FROM lead_payer_links WHERE lead_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(reason.as_deref(), Some("paper_answers"));
    let submitted = audit_contexts(pool, "payer_questionnaire_submitted", lead_id).await;
    let (actor, context) = submitted.last().expect("a submit audit row");
    assert!(actor.is_some());
    assert_eq!(context["access_kind"], "staff", "{context}");
    assert_eq!(context["recorded_how"], "paper", "{context}");

    // The payer counts as answered: identified with the document, and the
    // wizard knows staff entered it.
    let (_, declaration) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &manager,
        None,
    )
    .await;
    let identification = &declaration["status"]["identification"];
    assert_eq!(identification["statement_sent"], true, "{declaration}");
    assert_eq!(identification["statement_by_staff"], true, "{declaration}");
    assert_eq!(identification["identity_document"], true, "{declaration}");

    // The organisation's GwG sheet made now has everything the organisation
    // states: its signature can be confirmed.
    let (status, sheet) = with_login(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &app.staff("ceo"),
        Some(json!({
            "template_id": "gwg_identification",
            "lead_id": lead_id,
            "language": "de",
            "status": "active",
            "bindings": { "gwg_identification": { "subject": "payer" } }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sheet}");
    let sheet_id = sheet["id"].as_str().unwrap();
    let (status, signed) = with_login(
        &app,
        "POST",
        &format!("/api/v1/documents/{sheet_id}/mark-signed"),
        &app.staff("ceo"),
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert_ne!(
        signed["code"], "payer_details_incomplete",
        "{status} {signed}"
    );

    // Sent answers change only after a reopen.
    let (status, body) = with_login(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "representative_role": "Prokuristin" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = with_login(&app, "POST", &format!("{path}/reopen"), &manager, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "draft", "{body}");
    let (status, body) = with_login(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "representative_role": "Prokuristin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["answers"]["representative_role"], "Prokuristin");
}

/// Without a third party there is no paper questionnaire.
#[tokio::test]
async fn the_paper_questionnaire_is_only_for_a_third_party() {
    let Some(app) = payer_app().await else { return };
    let (lead_id, _) = lead(&app, "paper-none").await;
    let (status, body) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}{PAPER}"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "no_third_party", "{body}");
}

/// Owner decision 2026-11-10: a paying organisation uploads its commercial
/// register extract on its own link; the extract is then on file (it lifts
/// the representative's ID). A person payer has no register extract.
#[tokio::test]
async fn an_organisation_uploads_its_register_extract_on_the_link() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, patient) = lead(&app, "register-extract").await;
    name_payer(
        &app,
        lead_id,
        &patient,
        json!({
            "payer_kind": "third_party",
            "payer_type": "company",
            "organisation_name": "Beispiel Register GmbH",
            "country": "DE",
            "relationship_kind": "employer",
            "email": "register@example.com",
            "contact_consent": true
        }),
    )
    .await;
    submit_request(&app, lead_id).await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    // Nothing is uploaded before the privacy notice.
    let (status, body) =
        payer_upload(&app, REGISTER_EXTRACT, &token, &session, "hr-auszug.pdf").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    consent(&app, &token, &session).await;
    let (status, body) =
        payer_upload(&app, REGISTER_EXTRACT, &token, &session, "hr-auszug.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["register_extract_on_file"], true, "{body}");
    // QA 2026-11-10: the page listed the extract as a scan of the
    // representative's ID and offered to read a passport from it. The file is
    // named as the extract, and no identity document is read from it.
    assert_eq!(
        body["identity_documents"][0]["register_extract"], true,
        "{body}"
    );
    let extract = body["identity_documents"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, read) = as_payer(
        &app,
        "POST",
        &format!("/api/v1/public/payer-link/documents/{extract}/identity-recognition"),
        &[
            ("X-Payer-Link", token.as_str()),
            ("X-Payer-Session", session.as_str()),
        ],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{read}");
    let (name, notes): (String, Option<String>) = sqlx::query_as(
        "SELECT auto_name, notes FROM documents WHERE lead_id = $1 AND notes LIKE 'Handelsregisterauszug%'",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .expect("the extract is filed with the lead");
    assert!(name.starts_with("Handelsregisterauszug"), "{name}");
    assert!(notes.unwrap_or_default().contains("über den Link"));
    // qa-fix-117: the person payer's document-data gate leaves an
    // organisation to its GwG sheet, also once its answers are sent.
    sqlx::query("UPDATE lead_payer_statements SET submitted_at = now() WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let (_, lead) = with_login(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(
        readiness_check(&lead, "payer_document_data_entered")["passed"],
        true,
        "{lead}"
    );
    assert!(!blocks_with(
        &lead,
        "Payer identity document data are not entered"
    ));

    // A person payer is refused.
    let (person_lead, _) = lead_with_payer(&app, "register-extract-person").await;
    let (token, _) = send_link(&app, person_lead, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let (status, body) = payer_upload(&app, REGISTER_EXTRACT, &token, &session, "hr.pdf").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "register_extract_organisation_only", "{body}");
}

/// Owner decision 2026-11-13 (release QA F-x3): a link handed over without
/// e-mail informs the payer once the payer accepts the privacy notice in it.
/// The declaration records the time and the link as the source (no staff
/// member), «payer_not_informed» leaves the gate, and a staff save — with or
/// without the tick — keeps that record.
#[tokio::test]
async fn the_payers_notice_accepted_in_a_manual_link_counts_as_informed() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "informed-by-link").await;
    let declaration_path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let (status, prepared) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-link"),
        &app.manager(),
        Some(json!({ "delivery": "manual" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prepared}");
    let token = prepared["token"]
        .as_str()
        .expect("a prepared token")
        .to_string();
    let (_, before) = with_login(&app, "GET", &declaration_path, &app.manager(), None).await;
    assert!(
        before["declaration"]["payer_informed_at"].is_null(),
        "{before}"
    );
    assert!(
        before["status"]["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("payer_not_informed")),
        "{before}"
    );

    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let (_, after) = with_login(&app, "GET", &declaration_path, &app.manager(), None).await;
    let informed_at = after["declaration"]["payer_informed_at"].clone();
    assert!(informed_at.is_string(), "{after}");
    assert!(
        after["declaration"]["payer_informed_by"].is_null(),
        "{after}"
    );
    assert_eq!(
        after["declaration"]["payer_informed_via"], "link",
        "{after}"
    );
    assert!(
        !after["status"]["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("payer_not_informed")),
        "{after}"
    );
    let consents = audit_contexts(pool, "payer_questionnaire_consent", lead_id).await;
    let (actor, context) = consents.last().expect("the consent is audited");
    assert!(actor.is_none(), "{context}");
    assert_eq!(context["payer_informed_recorded"], true, "{context}");

    // The second acknowledgement keeps the first record.
    consent(&app, &token, &session).await;
    let (_, again) = with_login(&app, "GET", &declaration_path, &app.manager(), None).await;
    assert_eq!(again["declaration"]["payer_informed_at"], informed_at);
    let consents = audit_contexts(pool, "payer_questionnaire_consent", lead_id).await;
    assert_eq!(consents.last().unwrap().1["payer_informed_recorded"], false);

    // Staff save the same payer without the tick, then with it: the link's
    // record stays, with its time and without an author.
    let saved = staff_save(&app, lead_id, |form| {
        form.insert("payer_informed".into(), json!(false));
    })
    .await;
    assert_eq!(saved["payer_informed_at"], informed_at, "{saved}");
    assert_eq!(saved["payer_informed_via"], "link", "{saved}");
    let saved = staff_save(&app, lead_id, |_| {}).await;
    assert_eq!(saved["payer_informed_at"], informed_at, "{saved}");
    assert!(saved["payer_informed_by"].is_null(), "{saved}");
    assert_eq!(saved["payer_informed_via"], "link", "{saved}");
}

/// The CEO's manual code (owner decision 2026-11-16) as a raw call: the
/// status, the headers and the body.
async fn issue_manual_code(
    app: &PayerApp,
    lead_id: Uuid,
    bearer: &str,
) -> (StatusCode, HeaderMap, Value) {
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/leads/{lead_id}/payer-link/manual-code"))
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(Body::empty())
        .unwrap();
    call(app, request).await
}

#[tokio::test]
async fn only_the_ceo_issues_a_code_by_hand_and_the_payer_verifies_with_it() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, patient) = lead_with_payer(&app, "manual-code").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let link = [("X-Payer-Link", token.as_str())];
    let ceo_id = app
        .users
        .iter()
        .find(|(role, _)| *role == "ceo")
        .map(|(_, id)| *id)
        .unwrap();

    // The payer asked for an e-mail code (it may never arrive) and mistyped once.
    let (status, sent) = as_payer(&app, "POST", CODE, &link, None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{sent}");
    let mailed = app.last_code();
    let wrong = if mailed == "000000" {
        "111111"
    } else {
        "000000"
    };
    let (_, body) = as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": wrong }))).await;
    assert_eq!(body["attempts_left"], 4, "{body}");

    // Everyone but the CEO is refused, the CEO's assistant too.
    for role in [
        "patient_manager",
        "sales",
        "ceo_assistant",
        "billing",
        "concierge",
    ] {
        let (status, _, body) = issue_manual_code(&app, lead_id, &app.staff(role)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}: {body}");
    }
    let (status, _, _) = issue_manual_code(&app, lead_id, &patient).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let issued: i64 =
        sqlx::query_scalar("SELECT count(*) FROM lead_payer_link_manual_codes WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(issued, 0);

    // Within the minute of the e-mail code: the CEO is not held back by it.
    let (status, headers, body) = issue_manual_code(&app, lead_id, &app.staff("ceo")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers.get("cache-control").unwrap(), "no-store");
    let code = body["code"].as_str().unwrap().to_string();
    assert!(
        code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit()),
        "{code}"
    );
    let expires_at: chrono::DateTime<chrono::Utc> =
        body["expires_at"].as_str().unwrap().parse().unwrap();
    let minutes = (expires_at - chrono::Utc::now()).num_minutes();
    assert!((13..=15).contains(&minutes), "{minutes}");
    let link_id: Uuid = body["link_id"].as_str().unwrap().parse().unwrap();

    // Not stored in plain text: the link holds a hash, attempts start over.
    let (stored, attempts): (String, i32) =
        sqlx::query_as("SELECT code_hash, code_attempts FROM lead_payer_links WHERE id = $1")
            .bind(link_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_ne!(stored, code);
    assert_eq!(attempts, 0);

    // A second one within the minute waits.
    let (status, _, limited) = issue_manual_code(&app, lead_id, &app.staff("ceo")).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{limited}");
    assert_eq!(limited["code"], "code_rate_limited");

    // The audit row names the link and the expiry, never the code.
    let audited = audit_contexts(pool, "payer_link_manual_code_issued", lead_id).await;
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].0, Some(ceo_id));
    let context = audited[0].1.as_object().unwrap();
    let mut keys: Vec<&str> = context.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["expires_at", "link_id"], "{context:?}");
    assert_eq!(context["link_id"], json!(link_id));
    let quoted = format!("\"{code}\"");
    let leaked: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM audit_log
           WHERE (entity_id = $1 OR context->>'lead_id' = $1::text) AND context::text LIKE $2"#,
    )
    .bind(lead_id)
    .bind(format!("%{quoted}%"))
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(leaked, 0);

    // Staff see the history line, the CEO the button; the code is not there.
    let path = format!("/api/v1/leads/{lead_id}/payer-link");
    let (status, state) = with_login(&app, "GET", &path, &app.staff("ceo"), None).await;
    assert_eq!(status, StatusCode::OK, "{state}");
    assert!(!state.to_string().contains(&quoted), "{state}");
    let manual = state["link"]["manual_codes"].as_array().unwrap();
    assert_eq!(manual.len(), 1, "{state}");
    assert_eq!(manual[0]["issued_by_name"], "ceo payer link");
    assert!(manual[0]["issued_at"].is_string());
    assert_eq!(state["link"]["can_issue_manual_code"], true, "{state}");
    let (_, state) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(state["link"]["manual_codes"].as_array().unwrap().len(), 1);
    assert_eq!(state["link"]["can_issue_manual_code"], false, "{state}");

    // The payer page shows the code field; the mailed code no longer works,
    // the wrong try before the manual code is forgotten.
    let (_, opened) = as_payer(&app, "GET", OPEN, &link, None).await;
    assert_eq!(opened["code_pending"], true, "{opened}");
    if mailed != code {
        let (status, body) =
            as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": mailed }))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["code"], "code_invalid");
        assert_eq!(body["attempts_left"], 4, "{body}");
    }
    let (status, verified) =
        as_payer(&app, "POST", VERIFY, &link, Some(json!({ "code": code }))).await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    assert!(verified["session"].is_string());

    // A revoked link takes no code.
    let (status, _) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-link/revoke"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, body) = issue_manual_code(&app, lead_id, &app.staff("ceo")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "payer_link_inactive");
    let (_, state) = with_login(&app, "GET", &path, &app.staff("ceo"), None).await;
    assert_eq!(state["link"]["can_issue_manual_code"], false, "{state}");
}

#[tokio::test]
async fn no_manual_code_without_an_active_link() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();

    // No link yet.
    let (lead_id, _) = lead_with_payer(&app, "manual-none").await;
    let (status, _, body) = issue_manual_code(&app, lead_id, &app.staff("ceo")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["reason"], "none");

    // An expired link.
    send_link(&app, lead_id, json!({})).await;
    sqlx::query(
        "UPDATE lead_payer_links SET expires_at = now() - interval '1 minute' WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, _, body) = issue_manual_code(&app, lead_id, &app.staff("ceo")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["reason"], "expired");

    // A locked link.
    let (other, _) = lead_with_payer(&app, "manual-locked").await;
    send_link(&app, other, json!({})).await;
    sqlx::query("UPDATE lead_payer_links SET locked_at = now() WHERE lead_id = $1")
        .bind(other)
        .execute(pool)
        .await
        .unwrap();
    let (status, _, body) = issue_manual_code(&app, other, &app.staff("ceo")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["reason"], "locked");

    // An unknown lead.
    let (status, _, _) = issue_manual_code(&app, Uuid::new_v4(), &app.staff("ceo")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let issued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM lead_payer_link_manual_codes WHERE lead_id = ANY($1)",
    )
    .bind(vec![lead_id, other])
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(issued, 0);
}

const CODE_STATUS: &str = "/api/v1/public/payer-link/code-status";

/// The page's poll whether a code waits (fix-86): a code the CEO issues by
/// hand turns it true; it reads only — no `last_seen_at`, no audit — and
/// refuses a revoked link like every other call.
#[tokio::test]
async fn the_code_status_poll_sees_a_manual_code_and_changes_nothing() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "code-status").await;
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let link = [("X-Payer-Link", token.as_str())];

    let (status, opened) = as_payer(&app, "GET", OPEN, &link, None).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    let seen_before: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT last_seen_at FROM lead_payer_links WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    let audit_rows = |pool: &PgPool| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM audit_log WHERE user_id IS NULL AND (entity_id = $1 OR context->>'lead_id' = $1::text)",
            )
            .bind(lead_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let audited_before = audit_rows(pool).await;

    let request = Request::builder()
        .method("GET")
        .uri(CODE_STATUS)
        .header("X-Payer-Link", token.as_str())
        .body(Body::empty())
        .unwrap();
    let (status, headers, body) = call(&app, request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers.get("cache-control").unwrap(), "no-store");
    assert_eq!(body, json!({ "code_pending": false, "code_sent_at": null }));

    // No query string, as on the other payer routes.
    let (status, _) = as_payer(&app, "GET", &format!("{CODE_STATUS}?x=1"), &link, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Without the link: refused.
    let (status, body) = as_payer(&app, "GET", CODE_STATUS, &[], None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "link_invalid");

    let (status, _, issued) = issue_manual_code(&app, lead_id, &app.staff("ceo")).await;
    assert_eq!(status, StatusCode::OK, "{issued}");
    let (status, body) = as_payer(&app, "GET", CODE_STATUS, &link, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["code_pending"], true, "{body}");
    assert!(body["code_sent_at"].is_string(), "{body}");
    assert_eq!(body.as_object().unwrap().len(), 2, "{body}");

    // Read only: the visit and the payer's audit trail stay as they were
    // (the manual code is the CEO's row).
    let seen_after: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT last_seen_at FROM lead_payer_links WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(seen_before, seen_after);
    assert_eq!(audit_rows(pool).await, audited_before);

    let (status, _) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-link/revoke"),
        &app.manager(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = as_payer(&app, "GET", CODE_STATUS, &link, None).await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["code"], "link_revoked");
}

/// Owner 2026-11-21: the payer's own link asks for the copy of the identity
/// document only; type, number, authority, country and dates are staff's,
/// entered from the copy — also after the payer sent the questionnaire.
#[tokio::test]
async fn the_payer_uploads_the_identity_copy_only_and_staff_enter_its_data() {
    let Some(app) = payer_app().await else { return };
    let pool = app.pool();
    let (lead_id, _) = lead_with_payer(&app, "iddata").await;
    let data_path = format!("/api/v1/leads/{lead_id}/payer-questionnaire/identity-document-data");
    // Staff never start a statement here: the payer answers first.
    let (status, body) = with_login(
        &app,
        "PUT",
        &data_path,
        &app.manager(),
        Some(json!({ "id_document_number": "P1234567" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "payer_statement_missing", "{body}");
    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let id_keys = [
        "id_document_type",
        "id_document_number",
        "id_issuing_authority",
        "id_issuing_country",
        "id_valid_until",
    ];
    let mut answers = person_answers();
    for key in id_keys {
        answers.as_object_mut().unwrap().remove(key);
    }
    let (status, body) = patch(&app, &token, &session, answers).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The payer is asked for the copy only.
    assert_eq!(
        body["missing_for_submit"],
        json!(["id_document_upload"]),
        "{body}"
    );
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["missing_for_submit"], json!([]), "{body}");
    let (status, body) = submit_answers(&app, &token, &session).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Staff's view keeps requiring the document's data.
    let path = format!("/api/v1/leads/{lead_id}/payer-link");
    let (_, staff) = with_login(&app, "GET", &path, &app.manager(), None).await;
    let missing = staff["questionnaire"]["missing_for_submit"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for key in id_keys {
        assert!(missing.contains(&json!(key)), "{key}: {staff}");
    }
    assert!(!missing.contains(&json!("id_document_upload")), "{staff}");

    // A read-only role and another answer are refused (an expired document
    // is stored since qa-fix-117: see the next test).
    let (status, body) = with_login(
        &app,
        "PUT",
        &data_path,
        &app.staff("ceo_assistant"),
        Some(json!({ "id_document_number": "P1234567" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = with_login(
        &app,
        "PUT",
        &data_path,
        &app.manager(),
        Some(json!({ "occupation": "Kaufmann" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["field"], "occupation", "{body}");

    // Staff enter the data after the send; the shared form's «unreadable» is ignored.
    let (status, body) = with_login(
        &app,
        "PUT",
        &data_path,
        &app.manager(),
        Some(json!({
            "id_document_type": "passport",
            "id_document_number": "p1234567",
            "id_issuing_authority": "BH Wien",
            "id_issuing_country": "at",
            "id_issued_on": "2019-01-02",
            "id_valid_until": "2099-12-31",
            "id_document_unreadable": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["answers"]["id_document_number"], "P1234567", "{body}");
    assert_eq!(body["answers"]["id_issuing_country"], "AT", "{body}");
    assert!(body["submitted_at"].is_string(), "still sent: {body}");
    // The statement stays the payer's: staff added the document's data only.
    assert_eq!(body["entered_by_staff"], false, "{body}");
    let (source, answered_by): (Option<String>, Option<Uuid>) = sqlx::query_as(
        "SELECT source, answered_by_user FROM lead_payer_statements WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(source.as_deref(), Some("link"));
    assert_eq!(answered_by, None);
    let (_, staff) = with_login(&app, "GET", &path, &app.manager(), None).await;
    assert_eq!(
        staff["questionnaire"]["missing_for_submit"],
        json!([]),
        "{staff}"
    );
    let events = audit_contexts(pool, "payer_identity_document_data_updated", lead_id).await;
    assert_eq!(events.len(), 1, "{events:?}");
    let (user, context) = &events[0];
    assert!(user.is_some());
    assert_eq!(context["fields"].as_array().unwrap().len(), 6, "{context}");
    assert!(!context.to_string().contains("P1234567"), "{context}");
    // The same values again change nothing.
    let (status, _) = with_login(
        &app,
        "PUT",
        &data_path,
        &app.manager(),
        Some(json!({ "id_document_number": "P1234567" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        audit_contexts(pool, "payer_identity_document_data_updated", lead_id)
            .await
            .len(),
        1
    );
    // Every other answer stays the payer's.
    let (status, body) = with_login(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-questionnaire"),
        &app.manager(),
        Some(json!({ "occupation": "Lehrer" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

fn readiness_check<'a>(lead: &'a Value, key: &str) -> &'a Value {
    lead["readiness"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|check| check["key"] == key))
        .unwrap_or_else(|| panic!("readiness check {key} missing: {lead}"))
}

fn blocks_with(lead: &Value, reason: &str) -> bool {
    lead["readiness"]["blocking_reasons"]
        .as_array()
        .is_some_and(|reasons| reasons.iter().any(|value| value == reason))
}

/// `POST /leads/{id}/convert` as the CEO; a risk hold is released first, so
/// the answer names what else holds the conversion.
async fn convert_refusal(app: &PayerApp, lead_id: Uuid) -> (StatusCode, Value) {
    let convert = format!("/api/v1/leads/{lead_id}/convert");
    let ceo = app.staff("ceo");
    let (status, body) = with_login(app, "POST", &convert, &ceo, None).await;
    if body["error"] != "risk_review_required" {
        return (status, body);
    }
    let (status, released) = with_login(
        app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/risk-assessment/decisions"),
        &ceo,
        Some(json!({ "decision": "release", "reason": "Payer checked in the video call" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{released}");
    with_login(app, "POST", &convert, &ceo, None).await
}

/// qa-fix-117 (owner «дай валідатор»): a person who pays sent the copy of the
/// ID only; until staff enter the document's data in «Документ плательщика»
/// the conversion and the payer's GwG sheet are held. An expired document is
/// stored (as the patient's) and holds them as expired.
#[tokio::test]
async fn a_person_payers_copy_without_document_data_holds_conversion_and_sheet() {
    let Some(app) = payer_app().await else { return };
    let (lead_id, _) = lead_with_payer(&app, "iddata-gate").await;
    let lead_path = format!("/api/v1/leads/{lead_id}");
    let data_path = format!("/api/v1/leads/{lead_id}/payer-questionnaire/identity-document-data");
    let missing_reason = "Payer identity document data are not entered";
    let expired_reason = "Payer identity document has expired";

    // Before the payer answers nothing is asked of staff here.
    let (status, lead) = with_login(&app, "GET", &lead_path, &app.manager(), None).await;
    assert_eq!(status, StatusCode::OK, "{lead}");
    assert_eq!(
        readiness_check(&lead, "payer_document_data_entered")["passed"],
        true,
        "{lead}"
    );

    let (token, _) = send_link(&app, lead_id, json!({})).await;
    let session = open_session(&app, &token).await;
    consent(&app, &token, &session).await;
    let mut answers = person_answers();
    for key in [
        "id_document_type",
        "id_document_number",
        "id_issuing_authority",
        "id_issuing_country",
        "id_valid_until",
    ] {
        answers.as_object_mut().unwrap().remove(key);
    }
    let (status, body) = patch(&app, &token, &session, answers).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = payer_upload(&app, IDENTITY, &token, &session, "pass.pdf").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = submit_answers(&app, &token, &session).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The copy alone: blocked, named, compliance stage.
    let (_, lead) = with_login(&app, "GET", &lead_path, &app.manager(), None).await;
    let check = readiness_check(&lead, "payer_document_data_entered");
    assert_eq!(check["passed"], false, "{check}");
    assert_eq!(check["blocking_for"], "conversion", "{check}");
    assert_eq!(check["stage"], "compliance", "{check}");
    assert!(blocks_with(&lead, missing_reason), "{lead}");
    assert_eq!(lead["readiness"]["conversion_ready"], false, "{lead}");
    let (status, refused) = convert_refusal(&app, lead_id).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "payer_document_data_missing", "{refused}");

    // The payer's GwG sheet is made, but its signature waits for the data.
    let (status, sheet) = with_login(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &app.staff("ceo"),
        Some(json!({
            "template_id": "gwg_identification",
            "lead_id": lead_id,
            "language": "de",
            "status": "active",
            "bindings": { "gwg_identification": { "subject": "payer" } }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sheet}");
    assert_eq!(
        sheet["signature_details"]["scope"], "payer_person",
        "{sheet}"
    );
    let sheet_id = sheet["id"].as_str().unwrap().to_string();
    // The unsigned payer sheet keeps «Комплаенс завершен» open.
    let (_, lead) = with_login(&app, "GET", &lead_path, &app.manager(), None).await;
    assert!(
        blocks_with(&lead, "Payer GwG sheet is not signed"),
        "{lead}"
    );
    assert_eq!(
        readiness_check(&lead, "compliance_completed")["passed"],
        false,
        "{lead}"
    );
    let mark_signed = format!("/api/v1/documents/{sheet_id}/mark-signed");
    let (status, refused) = with_login(
        &app,
        "POST",
        &mark_signed,
        &app.staff("ceo"),
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "payer_details_incomplete", "{refused}");
    assert_eq!(refused["scope"], "payer_person", "{refused}");
    let missing = refused["missing"].as_array().cloned().unwrap_or_default();
    for key in [
        "payer_id_document_type",
        "payer_id_document_number",
        "payer_id_issuing_authority",
        "payer_id_issuing_country",
        "payer_id_valid_until",
    ] {
        assert!(missing.contains(&json!(key)), "{key}: {refused}");
    }

    // An expired document is stored and named as expired.
    let (status, body) = with_login(
        &app,
        "PUT",
        &data_path,
        &app.manager(),
        Some(json!({
            "id_document_type": "passport",
            "id_document_number": "P1234567",
            "id_issuing_authority": "BH Wien",
            "id_issuing_country": "AT",
            "id_issued_on": "2010-01-02",
            "id_valid_until": "2020-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["answers"]["id_valid_until"], "2020-01-01", "{body}");
    let (_, lead) = with_login(&app, "GET", &lead_path, &app.manager(), None).await;
    assert_eq!(
        readiness_check(&lead, "payer_document_data_entered")["passed"],
        false,
        "{lead}"
    );
    assert!(blocks_with(&lead, expired_reason), "{lead}");
    assert!(!blocks_with(&lead, missing_reason), "{lead}");
    let (status, refused) = convert_refusal(&app, lead_id).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "payer_document_expired", "{refused}");
    let (status, refused) = with_login(
        &app,
        "POST",
        &mark_signed,
        &app.staff("ceo"),
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(
        refused["missing"],
        json!(["payer_id_document_expired"]),
        "{refused}"
    );

    // A valid document: the payer's part is released.
    let (status, body) = with_login(
        &app,
        "PUT",
        &data_path,
        &app.manager(),
        Some(json!({ "id_valid_until": "2099-12-31" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, lead) = with_login(&app, "GET", &lead_path, &app.manager(), None).await;
    assert_eq!(
        readiness_check(&lead, "payer_document_data_entered")["passed"],
        true,
        "{lead}"
    );
    assert!(!blocks_with(&lead, missing_reason), "{lead}");
    assert!(!blocks_with(&lead, expired_reason), "{lead}");
    let (status, refused) = convert_refusal(&app, lead_id).await;
    assert!(
        refused["code"] != "payer_document_data_missing"
            && refused["code"] != "payer_document_expired",
        "{status} {refused}"
    );
    let (status, signed) = with_login(
        &app,
        "POST",
        &mark_signed,
        &app.staff("ceo"),
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert_ne!(
        signed["code"], "payer_details_incomplete",
        "{status} {signed}"
    );
}
