//! Video calls (owner 2026-12-13, docs/superpowers/specs/2026-12-13-video-calls-design.md):
//! the feature stays off until all three `GMED_LIVEKIT_*` values are set; a
//! call exists only between two people who may chat with each other, and
//! every token is issued only after that rule was checked again.

use crate::support;

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, Request, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Extension, Router};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
use gmed_server::config::{MailConfig, VideoConfig};
use gmed_server::state::AppState;
use gmed_server::video::lifecycle::{self, LeaveOutcome};
use gmed_server::video::notify;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const LIVEKIT_KEY: &str = "test-key";
const LIVEKIT_SECRET: &str = "fake-livekit-secret-for-integration-tests-0000";

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

fn synthetic_video_config() -> VideoConfig {
    VideoConfig {
        livekit_url: "http://127.0.0.1:9".into(),
        api_key: LIVEKIT_KEY.into(),
        api_secret: SecretString::from(LIVEKIT_SECRET.to_string()),
    }
}

async fn get_me(app: &Router, bearer: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("GET")
        .uri("/api/v1/me")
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
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn me_reports_video_calls_off_without_livekit() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    assert!(suite.state.video.is_none());
    let (status, body) = get_me(&suite.app, &bearer(suite.admin_id, "ceo")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["video_calls_enabled"], json!(false), "{body}");
}

#[tokio::test]
async fn me_reports_video_calls_on_with_livekit() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let state = suite
        .state
        .clone()
        .with_video(Some(synthetic_video_config()));
    assert!(state.video.is_some());
    let app = gmed_server::build_app(state).layer(Extension(ConnectInfo(SocketAddr::from((
        [127, 0, 0, 1],
        41_200,
    )))));
    let (status, body) = get_me(&app, &bearer(suite.admin_id, "ceo")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["video_calls_enabled"], json!(true), "{body}");

    // `with_video(None)` keeps the feature off.
    assert!(suite.state.clone().with_video(None).video.is_none());
}

// ---------------------------------------------------------------------------
// Calls API
// ---------------------------------------------------------------------------

/// A stand-in LiveKit room service: answers every Twirp call with `{}` and
/// records the method and body.
#[derive(Clone, Default)]
struct FakeLiveKit {
    seen: Arc<Mutex<Vec<(String, Value)>>>,
}

impl FakeLiveKit {
    fn calls(&self, method: &str) -> Vec<Value> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == method)
            .map(|(_, body)| body.clone())
            .collect()
    }
}

async fn fake_livekit(
    State(fake): State<FakeLiveKit>,
    uri: Uri,
    body: Bytes,
) -> axum::response::Response {
    let method = uri
        .path()
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string();
    fake.seen
        .lock()
        .unwrap()
        .push((method, serde_json::from_slice(&body).unwrap_or(Value::Null)));
    (StatusCode::OK, "{}").into_response()
}

struct VideoTest {
    app: Router,
    state: AppState,
    pool: PgPool,
    admin_id: Uuid,
    livekit: FakeLiveKit,
    _suite: support::TestSuiteContext,
}

async fn video_test() -> Option<VideoTest> {
    video_test_with_mail(None).await
}

const CONSOLE_URL: &str = "https://console.gmed-health.test";

/// [`video_test`] with e-mail sent to the stand-in mail API at `mail_api_url`.
async fn video_test_with_mail(mail_api_url: Option<String>) -> Option<VideoTest> {
    let suite = support::suite_context(TEST_SECRET).await?;
    let livekit = FakeLiveKit::default();
    let router = Router::new()
        .fallback(fake_livekit)
        .with_state(livekit.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let mut state = suite.state.clone().with_video(Some(VideoConfig {
        livekit_url: format!("http://{address}"),
        ..synthetic_video_config()
    }));
    if let Some(api_url) = mail_api_url {
        state = state.with_mailer(MailConfig {
            api_key: Some(SecretString::from("eu_test_video_calls")),
            api_url: Some(api_url),
            from: Some("zugang@gmed-health.test".into()),
            reply_to: None,
            console_url: Some(CONSOLE_URL.into()),
        });
    }
    let app = gmed_server::build_app(state.clone()).layer(Extension(ConnectInfo(
        SocketAddr::from(([127, 0, 0, 1], 41_201)),
    )));
    Some(VideoTest {
        app,
        state,
        pool: suite.pool.clone(),
        admin_id: suite.admin_id,
        livekit,
        _suite: suite,
    })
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

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    let patient_id = sqlx::query_scalar(
        r#"INSERT INTO patients (
                patient_id, first_name, last_name, birth_date, gender, created_by
           ) VALUES (
                $1, $2, $3, '1990-01-01', 'diverse', $4
           ) RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("First {tag}"))
    .bind(format!("Last {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap();
    support::seed_active_portal_subscription(pool, patient_id, created_by).await;
    patient_id
}

async fn seed_patient_assignment(
    pool: &PgPool,
    patient_id: Uuid,
    user_id: Uuid,
    assigned_by: Uuid,
) {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)
           ON CONFLICT (patient_id, user_id)
           DO UPDATE SET revoked_at = NULL, assigned_by = $3, assigned_at = now()"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(assigned_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn revoke_assignment(pool: &PgPool, patient_id: Uuid, user_id: Uuid) {
    sqlx::query(
        "UPDATE patient_assignments SET revoked_at = now() WHERE patient_id = $1 AND user_id = $2",
    )
    .bind(patient_id)
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
}

/// A bearer of a real, unrevoked session: the join rule needs one.
async fn sign_in(pool: &PgPool, user_id: Uuid, role: &str) -> String {
    let family: Uuid =
        sqlx::query_scalar("INSERT INTO token_families (user_id) VALUES ($1) RETURNING id")
            .bind(user_id)
            .fetch_one(pool)
            .await
            .unwrap();
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, family).unwrap();
    format!("Bearer {token}")
}

async fn call_api(
    app: &Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
    selected_patient: Option<Uuid>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("/api/v1/video-calls{path}"))
        .header("Authorization", bearer)
        .header("Content-Type", "application/json");
    if let Some(patient) = selected_patient {
        request = request.header("X-Patient-Id", patient.to_string());
    }
    let body = match body {
        Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn create(
    app: &Router,
    bearer: &str,
    peer: Uuid,
    patient_id: Option<Uuid>,
) -> (StatusCode, Value) {
    let mut body = json!({ "peer_user_id": peer });
    if let Some(patient_id) = patient_id {
        body["patient_id"] = json!(patient_id);
    }
    call_api(app, "POST", "", bearer, Some(body), None).await
}

fn call_id_of(body: &Value) -> Uuid {
    Uuid::parse_str(body["id"].as_str().expect("call id")).unwrap()
}

async fn room_name(pool: &PgPool, call_id: Uuid) -> String {
    sqlx::query_scalar("SELECT room_name FROM video_calls WHERE id = $1")
        .bind(call_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn end_state(pool: &PgPool, call_id: Uuid) -> (bool, Option<String>) {
    sqlx::query_as("SELECT ended_at IS NOT NULL, end_reason FROM video_calls WHERE id = $1")
        .bind(call_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn call_count(pool: &PgPool, user_id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM video_calls c
         JOIN video_call_participants p ON p.call_id = c.id
         WHERE p.user_id = $1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The claims of a join token, checked with the LiveKit secret.
fn token_claims(token: &str) -> Value {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_required_spec_claims(&["iss", "sub", "nbf", "exp"]);
    validation.set_issuer(&[LIVEKIT_KEY]);
    jsonwebtoken::decode::<Value>(
        token,
        &DecodingKey::from_secret(LIVEKIT_SECRET.as_bytes()).unwrap(),
        &validation,
    )
    .unwrap()
    .claims
}

fn participant_state(view: &Value, user_id: Uuid) -> String {
    view["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|participant| participant["user_id"] == json!(user_id))
        .map(|participant| participant["state"].as_str().unwrap().to_string())
        .expect("participant")
}

/// A patient manager, a portal login and its patient record, all assigned.
struct PatientCase {
    manager: Uuid,
    manager_bearer: String,
    portal: Uuid,
    portal_bearer: String,
    patient: Uuid,
}

async fn patient_case(test: &VideoTest, prefix: &str) -> PatientCase {
    let tag = unique_tag(prefix);
    let manager = seed_user(&test.pool, &tag, "patient_manager").await;
    let portal = seed_user(&test.pool, &tag, "patient").await;
    let patient = seed_patient(&test.pool, test.admin_id, &tag).await;
    seed_patient_assignment(&test.pool, patient, manager, test.admin_id).await;
    seed_patient_assignment(&test.pool, patient, portal, test.admin_id).await;
    PatientCase {
        manager,
        manager_bearer: sign_in(&test.pool, manager, "patient_manager").await,
        portal,
        portal_bearer: sign_in(&test.pool, portal, "patient").await,
        patient,
    }
}

#[tokio::test]
async fn routes_answer_503_when_video_is_not_configured() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    assert!(suite.state.video.is_none());
    let ceo = bearer(suite.admin_id, "ceo");
    let call = Uuid::new_v4();
    for (method, path, body) in [
        (
            "POST",
            String::new(),
            Some(json!({ "peer_user_id": Uuid::new_v4() })),
        ),
        ("GET", "/active".to_string(), None),
        ("GET", format!("/{call}"), None),
        ("POST", format!("/{call}/join"), None),
        ("POST", format!("/{call}/leave"), None),
        ("POST", format!("/{call}/decline"), None),
        ("POST", format!("/{call}/end"), None),
    ] {
        let (status, body) = call_api(&suite.app, method, &path, &ceo, body, None).await;
        assert_eq!(
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{method} {path} {body}"
        );
        assert_eq!(
            body["code"], "video_not_configured",
            "{method} {path} {body}"
        );
    }
    let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM video_calls")
        .fetch_one(&suite.pool)
        .await
        .unwrap();
    assert_eq!(calls, 0);
}

#[tokio::test]
async fn a_manager_calls_an_assigned_patient_and_both_get_tokens() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-call").await;

    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    assert_eq!(created["kind"], "direct");
    assert_eq!(created["state"], "ringing");
    assert_eq!(created["patient_id"], json!(case.patient));
    assert_eq!(created["initiator_user_id"], json!(case.manager));
    assert_eq!(created["staff_joined_at"], Value::Null);
    assert_eq!(created["can_end"], true);
    assert_eq!(participant_state(&created, case.manager), "invited");
    assert_eq!(participant_state(&created, case.portal), "invited");
    let portal_view = created["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|participant| participant["user_id"] == json!(case.portal))
        .unwrap()
        .clone();
    assert_eq!(portal_view["role"], "patient");
    assert_eq!(portal_view["is_staff"], false);
    let room = room_name(&test.pool, call_id).await;
    assert!(room.starts_with("gmed-") && room.len() == 37, "{room}");
    assert!(!created.to_string().contains(&room));
    let participants: i64 =
        sqlx::query_scalar("SELECT count(*) FROM video_call_participants WHERE call_id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(participants, 2);

    // Before a staff member joined, the patient is not rung and cannot enter.
    let (status, active) =
        call_api(&test.app, "GET", "/active", &case.portal_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"], json!([]));
    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "video_call_waiting_for_staff");
    assert!(refused.get("token").is_none());

    let (status, manager_join) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{manager_join}");
    let manager_claims = token_claims(manager_join["token"].as_str().unwrap());
    assert_eq!(manager_claims["sub"], json!(case.manager.to_string()));
    assert_eq!(manager_claims["video"]["room"], json!(room));
    assert!(manager_join["call"]["staff_joined_at"].is_string());
    let staff_joined: bool =
        sqlx::query_scalar("SELECT staff_joined_at IS NOT NULL FROM video_calls WHERE id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert!(staff_joined);

    let (status, active) =
        call_api(&test.app, "GET", "/active", &case.portal_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"].as_array().unwrap().len(), 1, "{active}");
    assert_eq!(active["calls"][0]["id"], json!(call_id));
    assert_eq!(active["calls"][0]["can_end"], false);

    let (status, portal_join) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{portal_join}");
    let portal_claims = token_claims(portal_join["token"].as_str().unwrap());
    assert_eq!(portal_claims["sub"], json!(case.portal.to_string()));
    assert_eq!(portal_claims["video"]["room"], json!(room));
    assert_eq!(portal_join["call"]["can_end"], false);
    assert!(!portal_join["call"].to_string().contains(&room));

    // Presence comes from LiveKit; once both were in, the call is active.
    let now = Utc::now();
    assert!(
        lifecycle::record_join(&test.state, call_id, case.manager, "PA_manager0001", now)
            .await
            .unwrap()
    );
    assert!(
        lifecycle::record_join(&test.state, call_id, case.portal, "PA_portal00001", now)
            .await
            .unwrap()
    );
    let (status, view) = call_api(
        &test.app,
        "GET",
        &format!("/{call_id}"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["state"], "active");
    assert_eq!(participant_state(&view, case.manager), "present");
    assert_eq!(participant_state(&view, case.portal), "present");
}

#[tokio::test]
async fn a_patient_cannot_create_or_end_a_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-patient").await;

    let (status, refused) = create(&test.app, &case.portal_bearer, case.manager, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(call_count(&test.pool, case.portal).await, 0);

    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/end"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert!(test.livekit.calls("DeleteRoom").is_empty());
}

#[tokio::test]
async fn staff_without_a_shared_patient_cannot_call_the_patient() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-unshared").await;
    let tag = unique_tag("video-other-manager");
    let other = seed_user(&test.pool, &tag, "patient_manager").await;
    let other_bearer = sign_in(&test.pool, other, "patient_manager").await;

    let (status, refused) = create(&test.app, &other_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = create(&test.app, &other_bearer, case.portal, Some(case.patient)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(call_count(&test.pool, case.portal).await, 0);
}

#[tokio::test]
async fn it_admin_may_call_the_ceo_but_not_an_interpreter() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("video-it");
    let it_admin = seed_user(&test.pool, &tag, "it_admin").await;
    let ceo = seed_user(&test.pool, &tag, "ceo").await;
    let interpreter = seed_user(&test.pool, &tag, "interpreter").await;
    let it_bearer = sign_in(&test.pool, it_admin, "it_admin").await;

    let (status, created) = create(&test.app, &it_bearer, ceo, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["patient_id"], Value::Null);
    let (status, refused) = create(&test.app, &it_bearer, interpreter, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(call_count(&test.pool, interpreter).await, 0);
    assert_eq!(call_count(&test.pool, it_admin).await, 1);
}

#[tokio::test]
async fn a_closed_cabinet_refuses_the_call_unless_the_chat_with_the_caller_is_kept() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-closed").await;
    sqlx::query("INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)")
        .bind(case.patient)
        .bind(test.admin_id)
        .execute(&test.pool)
        .await
        .unwrap();

    let (status, refused) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(call_count(&test.pool, case.portal).await, 0);

    sqlx::query(
        "INSERT INTO patient_portal_closure_exceptions (patient_id, item_kind, item_ref)
         VALUES ($1, 'chat', $2)",
    )
    .bind(case.patient)
    .bind(case.manager.to_string())
    .execute(&test.pool)
    .await
    .unwrap();
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let (status, joined) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{joined}");

    // Staff stop keeping the conversation: no further token for either side.
    sqlx::query("DELETE FROM patient_portal_closure_exceptions WHERE patient_id = $1")
        .bind(case.patient)
        .execute(&test.pool)
        .await
        .unwrap();
    for bearer in [&case.manager_bearer, &case.portal_bearer] {
        let (status, refused) = call_api(
            &test.app,
            "POST",
            &format!("/{call_id}/join"),
            bearer,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
        assert!(refused.get("token").is_none());
    }
}

#[tokio::test]
async fn a_restricted_patient_record_refuses_the_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-restricted").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);

    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb) || '{"processing_restricted": true}'::jsonb
           WHERE id = $1"#,
    )
    .bind(case.patient)
    .execute(&test.pool)
    .await
    .unwrap();

    // The chat's own answer for an Art. 18 restriction passes through.
    let tag = unique_tag("video-restricted-second");
    let second_manager = seed_user(&test.pool, &tag, "patient_manager").await;
    seed_patient_assignment(&test.pool, case.patient, second_manager, test.admin_id).await;
    let second_bearer = sign_in(&test.pool, second_manager, "patient_manager").await;
    let (status, refused) = create(&test.app, &second_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::LOCKED, "{refused}");
    assert_eq!(call_count(&test.pool, second_manager).await, 0);

    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert!(refused.get("token").is_none());
}

#[tokio::test]
async fn a_second_call_to_the_same_person_returns_the_open_one() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-second").await;
    let (status, first) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let (status, again) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], first["id"]);

    // A double click: two requests at once still make one call.
    let tag = unique_tag("video-double");
    let ceo = seed_user(&test.pool, &tag, "ceo").await;
    let (left, right) = tokio::join!(
        create(&test.app, &case.manager_bearer, ceo, None),
        create(&test.app, &case.manager_bearer, ceo, None),
    );
    let mut statuses = [left.0, right.0];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CREATED],
        "{} {}",
        left.1,
        right.1
    );
    assert_eq!(left.1["id"], right.1["id"]);
    // The colleague calling back gets the same open call too.
    let ceo_bearer = sign_in(&test.pool, ceo, "ceo").await;
    let (status, back) = create(&test.app, &ceo_bearer, case.manager, None).await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["id"], left.1["id"]);
    assert_eq!(call_count(&test.pool, ceo).await, 1);

    // Once ended, the next call is a new one.
    let first_id = call_id_of(&first);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{first_id}/end"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, next) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{next}");
    assert_ne!(next["id"], first["id"]);
    assert_eq!(call_count(&test.pool, case.portal).await, 2);
}

#[tokio::test]
async fn a_stranger_gets_404_and_no_token() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-stranger").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let tag = unique_tag("video-stranger-ceo");
    let stranger = seed_user(&test.pool, &tag, "ceo").await;
    let stranger_bearer = sign_in(&test.pool, stranger, "ceo").await;

    for target in [call_id, Uuid::new_v4()] {
        for (method, suffix) in [
            ("GET", ""),
            ("POST", "/join"),
            ("POST", "/leave"),
            ("POST", "/decline"),
            ("POST", "/end"),
        ] {
            let (status, body) = call_api(
                &test.app,
                method,
                &format!("/{target}{suffix}"),
                &stranger_bearer,
                None,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} {suffix} {body}");
            assert_eq!(body["code"], "not_found", "{body}");
            assert!(body.get("token").is_none());
        }
    }
    let (status, active) =
        call_api(&test.app, "GET", "/active", &stranger_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"], json!([]));
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    let declined: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM video_call_participants WHERE call_id = $1 AND declined_at IS NOT NULL",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(declined, 0);
}

#[tokio::test]
async fn a_parent_of_two_children_joins_the_call_about_the_child_not_selected() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("video-family");
    let parent = seed_user(&test.pool, &tag, "patient").await;
    let manager = seed_user(&test.pool, &tag, "patient_manager").await;
    let child_a = seed_patient(&test.pool, test.admin_id, &format!("{tag}-a")).await;
    let child_b = seed_patient(&test.pool, test.admin_id, &format!("{tag}-b")).await;
    for child in [child_a, child_b] {
        seed_patient_assignment(&test.pool, child, parent, test.admin_id).await;
        seed_patient_assignment(&test.pool, child, manager, test.admin_id).await;
    }
    let manager_bearer = sign_in(&test.pool, manager, "patient_manager").await;
    let parent_bearer = sign_in(&test.pool, parent, "patient").await;

    // Two shared children: the call has to name one.
    let (status, refused) = create(&test.app, &manager_bearer, parent, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "patient_context_required");

    let (status, about_b) = create(&test.app, &manager_bearer, parent, Some(child_b)).await;
    assert_eq!(status, StatusCode::CREATED, "{about_b}");
    assert_eq!(about_b["patient_id"], json!(child_b));
    let call_b = call_id_of(&about_b);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_b}/join"),
        &manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Child A is selected in the portal; the call about child B still works.
    let (status, active) = call_api(
        &test.app,
        "GET",
        "/active",
        &parent_bearer,
        None,
        Some(child_a),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"][0]["id"], json!(call_b), "{active}");
    let (status, joined) = call_api(
        &test.app,
        "POST",
        &format!("/{call_b}/join"),
        &parent_bearer,
        None,
        Some(child_a),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(
        token_claims(joined["token"].as_str().unwrap())["sub"],
        json!(parent.to_string())
    );

    // A call about child A is its own call; once the parent's assignment to
    // child A is revoked, it gives the parent no token.
    let (status, about_a) = create(&test.app, &manager_bearer, parent, Some(child_a)).await;
    assert_eq!(status, StatusCode::CREATED, "{about_a}");
    let call_a = call_id_of(&about_a);
    assert_ne!(call_a, call_b);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_a}/join"),
        &manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    revoke_assignment(&test.pool, child_a, parent).await;
    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_a}/join"),
        &parent_bearer,
        None,
        Some(child_b),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert!(refused.get("token").is_none());
}

#[tokio::test]
async fn join_is_refused_after_the_assignment_is_revoked() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-revoked").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let join = format!("/{call_id}/join");
    let (status, _) = call_api(&test.app, "POST", &join, &case.manager_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK);

    revoke_assignment(&test.pool, case.patient, case.manager).await;
    for bearer in [&case.manager_bearer, &case.portal_bearer] {
        let (status, refused) = call_api(&test.app, "POST", &join, bearer, None, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
        assert_eq!(refused["code"], "video_call_not_allowed");
        assert!(refused.get("token").is_none());
    }
    let joins: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'video_call_joined' AND entity_id = $1",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(joins, 1);
}

#[tokio::test]
async fn decline_closes_a_ringing_call_as_declined() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-decline").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;

    // The caller cannot decline their own call.
    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/decline"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/decline"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("declined".to_string()))
    );
    let declined: bool = sqlx::query_scalar(
        "SELECT declined_at IS NOT NULL FROM video_call_participants WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(case.portal)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert!(declined);
    let room = room_name(&test.pool, call_id).await;
    assert_eq!(
        test.livekit.calls("DeleteRoom"),
        vec![json!({ "room": room })]
    );
    // A declined call takes its invitation back and leaves no missed notice.
    assert!(call_notices(&test.pool, call_id).await.is_empty());
    let events = call_events(&test.pool, call_id).await;
    let ended = events_of(&events, "video_call.ended");
    assert_eq!(ended.len(), 1, "{events:?}");
    assert_eq!(ended[0].targets, users(&[case.manager, case.portal]));

    let (status, view) = call_api(
        &test.app,
        "GET",
        &format!("/{call_id}"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["state"], "ended");
    assert_eq!(view["end_reason"], "declined");
    assert_eq!(view["can_end"], false);
    assert_eq!(participant_state(&view, case.portal), "declined");

    // A second decline changes nothing; joining an ended call is refused.
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/decline"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "video_call_ended");
    let (ended, declined_rows): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE action = 'video_call_ended'),
                count(*) FILTER (WHERE action = 'video_call_declined')
         FROM audit_log WHERE entity_type = 'video_call' AND entity_id = $1",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!((ended, declined_rows), (1, 0));
    assert_eq!(test.livekit.calls("DeleteRoom").len(), 1);
}

#[tokio::test]
async fn leaving_a_call_nobody_answered_closes_it_as_missed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-missed").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    lifecycle::record_join(
        &test.state,
        call_id,
        case.manager,
        "PA_caller00001",
        Utc::now(),
    )
    .await
    .unwrap();

    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/leave"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    let open_presence: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM video_call_presence WHERE call_id = $1 AND left_at IS NULL",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(open_presence, 0);
    let room = room_name(&test.pool, call_id).await;
    assert_eq!(
        test.livekit.calls("DeleteRoom"),
        vec![json!({ "room": room })]
    );

    // An answered call: LiveKit's leaves never close it, even when nobody is
    // left; the person's own leave does, as completed.
    let (status, answered) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{answered}");
    let answered_id = call_id_of(&answered);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{answered_id}/join"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let now = Utc::now();
    lifecycle::record_join(
        &test.state,
        answered_id,
        case.manager,
        "PA_caller00002",
        now,
    )
    .await
    .unwrap();
    lifecycle::record_join(&test.state, answered_id, case.portal, "PA_callee00002", now)
        .await
        .unwrap();
    assert_eq!(
        lifecycle::record_leave(
            &test.state,
            answered_id,
            case.portal,
            Some("PA_callee00002"),
            now
        )
        .await
        .unwrap(),
        LeaveOutcome::StillOpen
    );
    assert_eq!(
        lifecycle::record_leave(
            &test.state,
            answered_id,
            case.manager,
            Some("PA_caller00002"),
            now
        )
        .await
        .unwrap(),
        LeaveOutcome::StillOpen
    );
    assert_eq!(end_state(&test.pool, answered_id).await, (false, None));
    let (status, view) = call_api(
        &test.app,
        "GET",
        &format!("/{answered_id}"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["state"], "active");
    assert_eq!(participant_state(&view, case.portal), "left");
    assert_eq!(
        lifecycle::record_leave(&test.state, answered_id, case.manager, None, Utc::now())
            .await
            .unwrap(),
        LeaveOutcome::Closed(lifecycle::EndReason::Completed)
    );
    assert_eq!(
        end_state(&test.pool, answered_id).await,
        (true, Some("completed".to_string()))
    );
    assert_eq!(
        lifecycle::record_leave(&test.state, answered_id, case.manager, None, Utc::now())
            .await
            .unwrap(),
        LeaveOutcome::NotOpen
    );
    assert_eq!(test.livekit.calls("DeleteRoom").len(), 2);
}

#[tokio::test]
async fn staff_end_closes_the_call_and_deletes_the_room() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-end").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    for bearer in [&case.manager_bearer, &case.portal_bearer] {
        let (status, _) = call_api(
            &test.app,
            "POST",
            &format!("/{call_id}/join"),
            bearer,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let now = Utc::now();
    lifecycle::record_join(&test.state, call_id, case.manager, "PA_endmanager1", now)
        .await
        .unwrap();
    lifecycle::record_join(&test.state, call_id, case.portal, "PA_endportal01", now)
        .await
        .unwrap();

    let end = format!("/{call_id}/end");
    let (status, _) = call_api(&test.app, "POST", &end, &case.manager_bearer, None, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("ended_by_staff".to_string()))
    );
    let open_presence: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM video_call_presence WHERE call_id = $1 AND left_at IS NULL",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(open_presence, 0);
    let room = room_name(&test.pool, call_id).await;
    assert_eq!(
        test.livekit.calls("DeleteRoom"),
        vec![json!({ "room": room })]
    );

    // Ending again changes nothing and deletes nothing twice.
    let (status, _) = call_api(&test.app, "POST", &end, &case.manager_bearer, None, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(test.livekit.calls("DeleteRoom").len(), 1);
    let ended_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'video_call_ended' AND entity_id = $1",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(ended_rows, 1);
    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/join"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "video_call_ended");
    let (status, active) = call_api(
        &test.app,
        "GET",
        "/active",
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"], json!([]));
}

#[tokio::test]
async fn each_state_change_writes_one_audit_row_and_none_holds_the_token_or_room() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-audit").await;

    async fn domain_rows(pool: &PgPool, call_id: Uuid) -> Vec<(String, Option<Uuid>, Value)> {
        sqlx::query_as(
            "SELECT action, user_id, context FROM audit_log
             WHERE entity_type = 'video_call' AND entity_id = $1
             ORDER BY created_at, id",
        )
        .bind(call_id)
        .fetch_all(pool)
        .await
        .unwrap()
    }

    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let rows = domain_rows(&test.pool, call_id).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].0, "video_call_created");
    assert_eq!(rows[0].1, Some(case.manager));

    let mut tokens = Vec::new();
    for (bearer, user) in [
        (&case.manager_bearer, case.manager),
        (&case.portal_bearer, case.portal),
    ] {
        let (status, joined) = call_api(
            &test.app,
            "POST",
            &format!("/{call_id}/join"),
            bearer,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{joined}");
        tokens.push(joined["token"].as_str().unwrap().to_string());
        let rows = domain_rows(&test.pool, call_id).await;
        let last = rows.last().unwrap();
        assert_eq!((last.0.as_str(), last.1), ("video_call_joined", Some(user)));
    }
    assert_eq!(domain_rows(&test.pool, call_id).await.len(), 3);

    // Leaving while the manager is still present only closes presence: the
    // request's own HTTP row is its one row, no domain row.
    lifecycle::record_join(
        &test.state,
        call_id,
        case.manager,
        "PA_auditmanage",
        Utc::now(),
    )
    .await
    .unwrap();
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/leave"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(domain_rows(&test.pool, call_id).await.len(), 3);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/end"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let rows = domain_rows(&test.pool, call_id).await;
    let actions: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(
        actions,
        [
            "video_call_created",
            "video_call_joined",
            "video_call_joined",
            "video_call_ended"
        ]
    );
    assert_eq!(rows[3].1, Some(case.manager));
    assert_eq!(rows[3].2["reason"], "ended_by_staff");
    let allowed_keys = ["call_id", "peer_user_id", "patient_id", "reason"];
    for (_, _, context) in &rows {
        for key in context.as_object().unwrap().keys() {
            assert!(allowed_keys.contains(&key.as_str()), "{key} in {context}");
        }
    }

    // The middleware's HTTP rows are written asynchronously: wait for the
    // five state-changing requests, then search every audit row.
    let pool = test.pool.clone();
    support::wait_until("http audit rows of the video call requests", || {
        let pool = pool.clone();
        async move {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM audit_log
                 WHERE action = 'http_request' AND context->>'method' = 'POST'
                   AND context->>'route' LIKE '%video-calls%'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            count >= 5
        }
    })
    .await;
    let room = room_name(&test.pool, call_id).await;
    let mut secrets = tokens.clone();
    secrets.push(room);
    for secret in &secrets {
        let leaks: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log a WHERE strpos(row_to_json(a)::text, $1) > 0",
        )
        .bind(secret)
        .fetch_one(&test.pool)
        .await
        .unwrap();
        assert_eq!(leaks, 0);
    }
}

// ---------------------------------------------------------------------------
// Ring: events, notifications, invitation e-mail
// ---------------------------------------------------------------------------

/// One stored `video_call.*` realtime event of a call.
#[derive(Debug)]
struct StoredEvent {
    event_type: String,
    targets: BTreeSet<Uuid>,
    payload: Value,
    patient_id: Option<Uuid>,
}

/// `event_type, entity_type, target_user_ids, payload, patient_id`.
type EventRow = (String, String, Vec<Uuid>, Value, Option<Uuid>);

async fn call_events(pool: &PgPool, call_id: Uuid) -> Vec<StoredEvent> {
    let rows: Vec<EventRow> = sqlx::query_as(
        "SELECT event_type, entity_type, target_user_ids, payload, patient_id
         FROM realtime_events
         WHERE entity_id = $1 AND event_type LIKE 'video_call.%'
         ORDER BY seq",
    )
    .bind(call_id)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(event_type, entity_type, targets, payload, patient_id)| {
            assert_eq!(entity_type, "video_call", "{event_type}");
            StoredEvent {
                event_type,
                targets: targets.into_iter().collect(),
                payload,
                patient_id,
            }
        })
        .collect()
}

fn events_of<'a>(events: &'a [StoredEvent], event_type: &str) -> Vec<&'a StoredEvent> {
    events
        .iter()
        .filter(|event| event.event_type == event_type)
        .collect()
}

/// The payload is exactly `{ kind, initiator_user_id }`.
fn assert_call_payload(event: &StoredEvent, initiator: Uuid) {
    assert_eq!(
        event.payload,
        json!({ "kind": "direct", "initiator_user_id": initiator }),
        "{event:?}"
    );
    assert_eq!(event.patient_id, None, "{event:?}");
}

/// The notices of a join run detached from the request: wait until the call
/// has `count` events of `event_type`. `video_call.updated` follows the ring
/// in the same task, so waiting for it waits for the ring's rows too.
async fn wait_for_events(pool: &PgPool, call_id: Uuid, event_type: &str, count: usize) {
    support::wait_until(&format!("{count} × {event_type}"), || async move {
        events_of(&call_events(pool, call_id).await, event_type).len() >= count
    })
    .await;
}

fn users(ids: &[Uuid]) -> BTreeSet<Uuid> {
    ids.iter().copied().collect()
}

/// One `user_notifications` row of a call.
#[derive(Debug)]
struct StoredNotice {
    user_id: Uuid,
    kind: String,
    patient_id: Option<Uuid>,
    params: Value,
}

async fn call_notices(pool: &PgPool, call_id: Uuid) -> Vec<StoredNotice> {
    let rows: Vec<(Uuid, String, Option<Uuid>, Option<Value>)> = sqlx::query_as(
        "SELECT user_id, kind, patient_id, params FROM user_notifications
         WHERE entity_type = 'video_call' AND entity_id = $1
         ORDER BY created_at, id",
    )
    .bind(call_id)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(user_id, kind, patient_id, params)| StoredNotice {
            user_id,
            kind,
            patient_id,
            params: params.unwrap_or(Value::Null),
        })
        .collect()
}

async fn user_name(pool: &PgPool, user_id: Uuid) -> String {
    sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn invite_email_sent(pool: &PgPool, call_id: Uuid, user_id: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT invite_email_sent_at IS NOT NULL FROM video_call_participants
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn join(app: &Router, bearer: &str, call_id: Uuid) -> (StatusCode, Value) {
    call_api(app, "POST", &format!("/{call_id}/join"), bearer, None, None).await
}

/// `GET /api/v1/notifications` as the bell lists it.
async fn bell(app: &Router, bearer: &str, selected_patient: Option<Uuid>) -> Vec<Value> {
    let mut request = Request::builder()
        .method("GET")
        .uri("/api/v1/notifications")
        .header("Authorization", bearer);
    if let Some(patient) = selected_patient {
        request = request.header("X-Patient-Id", patient.to_string());
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array().cloned().unwrap_or_default()
}

/// What the stand-in mail API received. With `hold`, every request waits for
/// a notification and is then refused.
#[derive(Clone, Default)]
struct FakeMailApi {
    received: Arc<Mutex<Vec<(HeaderMap, Value)>>>,
    hold: Option<Arc<tokio::sync::Notify>>,
}

impl FakeMailApi {
    fn received(&self) -> Vec<(HeaderMap, Value)> {
        self.received.lock().unwrap().clone()
    }
}

async fn fake_mail_send(
    State(fake): State<FakeMailApi>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    let count = {
        let mut received = fake.received.lock().unwrap();
        received.push((headers, serde_json::from_slice(&body).unwrap()));
        received.len()
    };
    if let Some(hold) = &fake.hold {
        hold.notified().await;
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            axum::Json(json!({ "message": "rejected" })),
        )
            .into_response();
    }
    (
        StatusCode::CREATED,
        axum::Json(json!({ "id": format!("email_{count}") })),
    )
        .into_response()
}

async fn start_fake_mail_api(fake: FakeMailApi) -> String {
    let router = Router::new()
        .route("/emails", post(fake_mail_send))
        .with_state(fake);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{address}")
}

#[tokio::test]
async fn the_ring_goes_out_when_staff_joins_not_when_the_call_is_created() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-ring").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    assert!(call_events(&test.pool, call_id).await.is_empty());
    assert!(call_notices(&test.pool, call_id).await.is_empty());

    let (status, joined) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;
    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), 1, "{events:?}");
    assert_eq!(ringing[0].targets, users(&[case.portal]));
    assert_call_payload(ringing[0], case.manager);
    let updated = events_of(&events, "video_call.updated");
    assert_eq!(updated.len(), 1, "{events:?}");
    assert_eq!(updated[0].targets, users(&[case.manager, case.portal]));
    assert_call_payload(updated[0], case.manager);

    let notices = call_notices(&test.pool, call_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].user_id, case.portal);
    assert_eq!(notices[0].kind, "video_call_invite");
    assert_eq!(notices[0].patient_id, Some(case.patient));
    assert_eq!(
        notices[0].params,
        json!({ "caller_name": user_name(&test.pool, case.manager).await })
    );
    let bell_event: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM realtime_events
         WHERE event_type = 'notification.created' AND entity_type = 'notification'
           AND $1 = ANY(target_user_ids)
           AND payload = jsonb_build_object('entity_type', 'video_call', 'entity_id', $2::text)",
    )
    .bind(case.portal)
    .bind(call_id.to_string())
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(bell_event, 1);

    // Joining again rings nobody twice.
    let (status, _) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK);
    wait_for_events(&test.pool, call_id, "video_call.updated", 2).await;
    let events = call_events(&test.pool, call_id).await;
    assert_eq!(events_of(&events, "video_call.ringing").len(), 1);
    assert_eq!(events_of(&events, "video_call.updated").len(), 2);
    assert_eq!(call_notices(&test.pool, call_id).await.len(), 1);
}

#[tokio::test]
async fn no_event_or_notification_holds_a_token_or_room_name() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-ring-leak").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let mut secrets = vec![room_name(&test.pool, call_id).await];
    for bearer in [&case.manager_bearer, &case.portal_bearer] {
        let (status, joined) = join(&test.app, bearer, call_id).await;
        assert_eq!(status, StatusCode::OK, "{joined}");
        secrets.push(joined["token"].as_str().unwrap().to_string());
    }
    wait_for_events(&test.pool, call_id, "video_call.updated", 2).await;
    let now = Utc::now();
    lifecycle::record_join(&test.state, call_id, case.manager, "PA_leakmanage1", now)
        .await
        .unwrap();
    lifecycle::record_join(&test.state, call_id, case.portal, "PA_leakportal1", now)
        .await
        .unwrap();
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/leave"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/end"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(call_notices(&test.pool, call_id).await.is_empty());

    let events = call_events(&test.pool, call_id).await;
    for event_type in [
        "video_call.ringing",
        "video_call.updated",
        "video_call.ended",
    ] {
        assert!(
            !events_of(&events, event_type).is_empty(),
            "{event_type}: {events:?}"
        );
    }
    for event in &events {
        assert_call_payload(event, case.manager);
    }
    assert_eq!(
        events_of(&events, "video_call.ended")[0].targets,
        users(&[case.manager, case.portal])
    );

    let participants = vec![case.manager, case.portal];
    for secret in &secrets {
        let (event_rows, notice_rows): (i64, i64) = sqlx::query_as(
            "SELECT
                 (SELECT count(*) FROM realtime_events e
                  WHERE (e.entity_id = $2 OR e.target_user_ids && $3::uuid[])
                    AND strpos(row_to_json(e)::text, $1) > 0),
                 (SELECT count(*) FROM user_notifications n
                  WHERE (n.entity_id = $2 OR n.user_id = ANY($3::uuid[]))
                    AND strpos(row_to_json(n)::text, $1) > 0)",
        )
        .bind(secret)
        .bind(call_id)
        .bind(&participants)
        .fetch_one(&test.pool)
        .await
        .unwrap();
        assert_eq!((event_rows, notice_rows), (0, 0));
    }
    // The rows searched exist: the call's events and the bell's own events.
    let scanned: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM realtime_events e
         WHERE e.entity_type = 'notification' AND e.target_user_ids && $1::uuid[]",
    )
    .bind(&participants)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert!(scanned >= 2, "{scanned}");
}

#[tokio::test]
async fn the_parents_notification_is_listed_under_the_calls_child_only() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("video-ring-family");
    let parent = seed_user(&test.pool, &tag, "patient").await;
    let manager = seed_user(&test.pool, &tag, "patient_manager").await;
    let child_a = seed_patient(&test.pool, test.admin_id, &format!("{tag}-a")).await;
    let child_b = seed_patient(&test.pool, test.admin_id, &format!("{tag}-b")).await;
    for child in [child_a, child_b] {
        seed_patient_assignment(&test.pool, child, parent, test.admin_id).await;
        seed_patient_assignment(&test.pool, child, manager, test.admin_id).await;
    }
    let manager_bearer = sign_in(&test.pool, manager, "patient_manager").await;
    let parent_bearer = sign_in(&test.pool, parent, "patient").await;

    let (status, about_b) = create(&test.app, &manager_bearer, parent, Some(child_b)).await;
    assert_eq!(status, StatusCode::CREATED, "{about_b}");
    let call_b = call_id_of(&about_b);
    let (status, _) = join(&test.app, &manager_bearer, call_b).await;
    assert_eq!(status, StatusCode::OK);
    wait_for_events(&test.pool, call_b, "video_call.updated", 1).await;

    let of_call = |list: &[Value]| {
        list.iter()
            .filter(|notice| notice["entity_id"] == json!(call_b))
            .cloned()
            .collect::<Vec<_>>()
    };
    let under_b = of_call(&bell(&test.app, &parent_bearer, Some(child_b)).await);
    assert_eq!(under_b.len(), 1, "{under_b:?}");
    assert_eq!(under_b[0]["kind"], "video_call_invite");
    assert_eq!(under_b[0]["entity_type"], "video_call");
    assert_eq!(
        under_b[0]["params"],
        json!({ "caller_name": user_name(&test.pool, manager).await })
    );
    let under_a = of_call(&bell(&test.app, &parent_bearer, Some(child_a)).await);
    assert!(under_a.is_empty(), "{under_a:?}");
}

#[tokio::test]
async fn a_closed_cabinet_with_the_kept_chat_still_gets_the_ring_event() {
    let fake = FakeMailApi::default();
    let api_url = start_fake_mail_api(fake.clone()).await;
    let Some(test) = video_test_with_mail(Some(api_url)).await else {
        return;
    };
    let case = patient_case(&test, "video-ring-closed").await;
    sqlx::query("INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)")
        .bind(case.patient)
        .bind(test.admin_id)
        .execute(&test.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO patient_portal_closure_exceptions (patient_id, item_kind, item_ref)
         VALUES ($1, 'chat', $2)",
    )
    .bind(case.patient)
    .bind(case.manager.to_string())
    .execute(&test.pool)
    .await
    .unwrap();
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);

    // A cursor before the ring that a client could hold (`last_seq` > 0).
    gmed_server::realtime::publish_user_profile_event(&test.state, None, case.manager, json!({}))
        .await;
    let after_seq: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(seq), 0) FROM realtime_events")
        .fetch_one(&test.pool)
        .await
        .unwrap();
    let (status, joined) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;
    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), 1, "{events:?}");
    assert_eq!(ringing[0].targets, users(&[case.portal]));
    // The e-mail goes out; the bell, which the closed cabinet cannot list,
    // gets no row.
    support::wait_until("the invitation e-mail reaches the mail API", || async {
        !fake.received().is_empty()
    })
    .await;
    assert!(invite_email_sent(&test.pool, call_id, case.portal).await);
    let notices = call_notices(&test.pool, call_id).await;
    assert!(notices.is_empty(), "{notices:?}");
    let portal_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications WHERE user_id = $1 AND entity_type = 'video_call'",
    )
    .bind(case.portal)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(portal_rows, 0);
    // The call's own end is the marker that closes the replay.
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/end"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // The real delivery filter: the portal login's realtime socket replays
    // what it may hear since the cursor.
    let app = Router::new()
        .merge(gmed_server::routes::realtime::public_router())
        .with_state(test.state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (mut client, _) = connect_async(format!("ws://{address}/events/ws?last_seq={after_seq}"))
        .await
        .unwrap();
    let token = case.portal_bearer.trim_start_matches("Bearer ").to_string();
    client
        .send(Message::Text(
            json!({ "type": "auth", "token": token }).to_string().into(),
        ))
        .await
        .unwrap();
    let mut received = Vec::new();
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), client.next())
            .await
            .expect("replayed realtime events up to the end of the call")
            .unwrap()
            .unwrap();
        let Message::Text(text) = frame else {
            continue;
        };
        let event: Value = serde_json::from_str(text.as_str()).unwrap();
        if event["entity_id"] != json!(call_id) {
            continue;
        }
        let done = event["type"] == "video_call.ended";
        received.push(event);
        if done {
            break;
        }
    }
    client.close(None).await.unwrap();
    server.abort();
    let types: Vec<&str> = received
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        [
            "video_call.ringing",
            "video_call.updated",
            "video_call.ended"
        ],
        "{received:?}"
    );
    assert_eq!(received[0]["entity_type"], "video_call");
    assert_eq!(
        received[0]["payload"],
        json!({ "kind": "direct", "initiator_user_id": case.manager })
    );
}

#[tokio::test]
async fn the_invitation_email_is_sent_once_per_call() {
    let fake = FakeMailApi::default();
    let api_url = start_fake_mail_api(fake.clone()).await;
    let Some(test) = video_test_with_mail(Some(api_url)).await else {
        return;
    };
    let case = patient_case(&test, "video-ring-mail").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    assert!(!invite_email_sent(&test.pool, call_id, case.portal).await);

    let (status, joined) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    support::wait_until("the invitation e-mail reaches the mail API", || async {
        !fake.received().is_empty()
    })
    .await;
    assert!(invite_email_sent(&test.pool, call_id, case.portal).await);
    // Rung again, also twice at once: still the one e-mail.
    tokio::join!(
        notify::ring(&test.state, call_id, case.manager),
        notify::ring(&test.state, call_id, case.manager),
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    let received = fake.received();
    assert_eq!(received.len(), 1, "{:?}", received);

    let (headers, body) = &received[0];
    let (portal_email, first_name, last_name): (String, String, String) = sqlx::query_as(
        "SELECT u.email, p.first_name, p.last_name FROM users u, patients p
         WHERE u.id = $1 AND p.id = $2",
    )
    .bind(case.portal)
    .bind(case.patient)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(body["to"], json!(portal_email));
    assert_eq!(
        headers.get("idempotency-key").unwrap().to_str().unwrap(),
        format!("video-call-invite:{call_id}:{}", case.portal)
    );
    // No stored language: German.
    assert_eq!(body["subject"], "Einladung zum Videoanruf");
    let call_url = format!("{CONSOLE_URL}/call/{call_id}");
    let manager_name = user_name(&test.pool, case.manager).await;
    let portal_name = user_name(&test.pool, case.portal).await;
    for part in ["text", "html"] {
        let content = body[part].as_str().unwrap();
        assert!(content.contains(&call_url), "{part}: {content}");
        assert!(content.contains(&manager_name), "{part}");
        assert!(content.contains(&portal_name), "{part}");
        assert!(!content.contains(&first_name), "{part}: patient name");
        assert!(!content.contains(&last_name), "{part}: patient name");
        assert!(!content.contains(&room_name(&test.pool, call_id).await));
        assert!(!content.contains(joined["token"].as_str().unwrap()));
    }

    // Two first rings of a new call at the same moment: one e-mail.
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/end"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, next) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{next}");
    let next_id = call_id_of(&next);
    tokio::join!(
        notify::ring(&test.state, next_id, case.manager),
        notify::ring(&test.state, next_id, case.manager),
    );
    let next_key = format!("video-call-invite:{next_id}:{}", case.portal);
    let sent_for_next = || {
        fake.received()
            .iter()
            .filter(|(headers, _)| {
                headers
                    .get("idempotency-key")
                    .and_then(|value| value.to_str().ok())
                    == Some(next_key.as_str())
            })
            .count()
    };
    support::wait_until("the new call's invitation e-mail", || async {
        sent_for_next() > 0
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(sent_for_next(), 1);
    assert_eq!(fake.received().len(), 2);
    assert!(invite_email_sent(&test.pool, next_id, case.portal).await);
}

#[tokio::test]
async fn a_failing_mail_api_does_not_fail_the_join() {
    let hold = Arc::new(tokio::sync::Notify::new());
    let fake = FakeMailApi {
        hold: Some(hold.clone()),
        ..FakeMailApi::default()
    };
    let api_url = start_fake_mail_api(fake.clone()).await;
    let Some(test) = video_test_with_mail(Some(api_url)).await else {
        return;
    };
    let case = patient_case(&test, "video-ring-mail-fail").await;
    sqlx::query("UPDATE users SET preferred_language = 'ru' WHERE id = $1")
        .bind(case.portal)
        .execute(&test.pool)
        .await
        .unwrap();
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);

    // The mail API answers only when the test lets it: the join must not
    // wait for it.
    let (status, joined) = tokio::time::timeout(
        Duration::from_secs(5),
        join(&test.app, &case.manager_bearer, call_id),
    )
    .await
    .expect("the join answers while the mail API still holds the e-mail");
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert!(joined["token"].is_string());
    support::wait_until("the invitation e-mail reaches the mail API", || async {
        !fake.received().is_empty()
    })
    .await;
    assert_eq!(
        fake.received()[0].1["subject"],
        "Приглашение на видеозвонок"
    );
    hold.notify_one();
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    let events = call_events(&test.pool, call_id).await;
    assert_eq!(events_of(&events, "video_call.ringing").len(), 1);
    assert_eq!(call_notices(&test.pool, call_id).await.len(), 1);
    // The patient still gets in.
    let (status, portal_join) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{portal_join}");
    assert_eq!(fake.received().len(), 1);
}

#[tokio::test]
async fn a_colleague_gets_the_ring_and_no_email() {
    let fake = FakeMailApi::default();
    let api_url = start_fake_mail_api(fake.clone()).await;
    let Some(test) = video_test_with_mail(Some(api_url)).await else {
        return;
    };
    let tag = unique_tag("video-ring-colleague");
    let it_admin = seed_user(&test.pool, &tag, "it_admin").await;
    let ceo = seed_user(&test.pool, &tag, "ceo").await;
    let it_bearer = sign_in(&test.pool, it_admin, "it_admin").await;
    let (status, created) = create(&test.app, &it_bearer, ceo, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let (status, joined) = join(&test.app, &it_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;

    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), 1, "{events:?}");
    assert_eq!(ringing[0].targets, users(&[ceo]));
    assert_call_payload(ringing[0], it_admin);
    let notices = call_notices(&test.pool, call_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].user_id, ceo);
    assert_eq!(notices[0].kind, "video_call_invite");
    assert_eq!(notices[0].patient_id, None);
    assert_eq!(
        notices[0].params,
        json!({ "caller_name": user_name(&test.pool, it_admin).await })
    );
    let ceo_bearer = sign_in(&test.pool, ceo, "ceo").await;
    let listed = bell(&test.app, &ceo_bearer, None).await;
    assert!(
        listed
            .iter()
            .any(|notice| notice["entity_id"] == json!(call_id)),
        "{listed:?}"
    );

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(fake.received().is_empty());
    assert!(!invite_email_sent(&test.pool, call_id, ceo).await);
}

#[tokio::test]
async fn an_unanswered_call_leaves_one_missed_notification_and_no_invitation() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-ring-missed").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let (status, _) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK);
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;
    lifecycle::record_join(
        &test.state,
        call_id,
        case.manager,
        "PA_missedcall1",
        Utc::now(),
    )
    .await
    .unwrap();
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/leave"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );

    let notices = call_notices(&test.pool, call_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].user_id, case.portal);
    assert_eq!(notices[0].kind, "video_call_missed");
    assert_eq!(notices[0].patient_id, Some(case.patient));
    assert_eq!(
        notices[0].params,
        json!({ "caller_name": user_name(&test.pool, case.manager).await })
    );
    let events = call_events(&test.pool, call_id).await;
    let ended = events_of(&events, "video_call.ended");
    assert_eq!(ended.len(), 1, "{events:?}");
    assert_eq!(ended[0].targets, users(&[case.manager, case.portal]));
    assert_call_payload(ended[0], case.manager);
    let listed = bell(&test.app, &case.portal_bearer, Some(case.patient)).await;
    let of_call: Vec<&Value> = listed
        .iter()
        .filter(|notice| notice["entity_id"] == json!(call_id))
        .collect();
    assert_eq!(of_call.len(), 1, "{listed:?}");
    assert_eq!(of_call[0]["kind"], "video_call_missed");

    // A call that never rang leaves nothing when it closes as missed.
    let (status, quiet) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{quiet}");
    let quiet_id = call_id_of(&quiet);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{quiet_id}/leave"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        end_state(&test.pool, quiet_id).await,
        (true, Some("missed".to_string()))
    );
    assert!(call_notices(&test.pool, quiet_id).await.is_empty());
    let events = call_events(&test.pool, quiet_id).await;
    assert!(events_of(&events, "video_call.ringing").is_empty());
    assert_eq!(events_of(&events, "video_call.ended").len(), 1);
}
