//! Video calls (owner 2026-12-13, docs/superpowers/specs/2026-12-13-video-calls-design.md):
//! the feature stays off until all three `GMED_LIVEKIT_*` values are set; a
//! call exists only between two people who may chat with each other, and
//! every token is issued only after that rule was checked again.

use crate::support;

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, Request, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Extension, Router};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use secrecy::SecretString;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
use gmed_server::config::{MailConfig, VideoConfig};
use gmed_server::state::AppState;
use gmed_server::video::lifecycle::{self, LeaveOutcome};
use gmed_server::video::notify;
use gmed_server::video::reconcile::{self, ReconcileOutcome};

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

/// Room name → `(identity, sid)` of each connection.
pub(crate) type FakeRooms = BTreeMap<String, Vec<(Uuid, String)>>;

/// A stand-in LiveKit room service: records the method and body of every
/// Twirp call; keeps the rooms (and who is connected to each) the test set;
/// answers `{}` to anything else. While `down`, every call gets a 503.
#[derive(Clone, Default)]
pub(crate) struct FakeLiveKit {
    pub(crate) seen: Arc<Mutex<Vec<(String, Value)>>>,
    pub(crate) rooms: Arc<Mutex<FakeRooms>>,
    pub(crate) down: Arc<AtomicBool>,
    /// Rooms whose `ListParticipants` fails.
    pub(crate) broken: Arc<Mutex<BTreeSet<String>>>,
    /// Identities whose `RemoveParticipant` fails.
    pub(crate) unremovable: Arc<Mutex<BTreeSet<String>>>,
}

impl FakeLiveKit {
    pub(crate) fn calls(&self, method: &str) -> Vec<Value> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == method)
            .map(|(_, body)| body.clone())
            .collect()
    }

    /// The room `room` exists with these `(identity, sid)` connections.
    pub(crate) fn set_room(&self, room: &str, people: &[(Uuid, &str)]) {
        self.rooms.lock().unwrap().insert(
            room.to_string(),
            people
                .iter()
                .map(|(user, sid)| (*user, (*sid).to_string()))
                .collect(),
        );
    }

    pub(crate) fn remove_room(&self, room: &str) {
        self.rooms.lock().unwrap().remove(room);
    }

    pub(crate) fn break_room(&self, room: &str) {
        self.broken.lock().unwrap().insert(room.to_string());
    }

    pub(crate) fn mend_room(&self, room: &str) {
        self.broken.lock().unwrap().remove(room);
    }

    pub(crate) fn refuse_removal_of(&self, user: Uuid) {
        self.unremovable.lock().unwrap().insert(user.to_string());
    }

    pub(crate) fn rooms(&self) -> Vec<String> {
        self.rooms.lock().unwrap().keys().cloned().collect()
    }

    pub(crate) fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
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
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    fake.seen
        .lock()
        .unwrap()
        .push((method.clone(), body.clone()));
    if fake.down.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, "{}").into_response();
    }
    let room = body["room"].as_str().unwrap_or_default().to_string();
    if method == "ListParticipants" && fake.broken.lock().unwrap().contains(&room) {
        return (StatusCode::INTERNAL_SERVER_ERROR, "{}").into_response();
    }
    if method == "RemoveParticipant"
        && fake
            .unremovable
            .lock()
            .unwrap()
            .contains(body["identity"].as_str().unwrap_or_default())
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, "{}").into_response();
    }
    let mut rooms = fake.rooms.lock().unwrap();
    let answer = match method.as_str() {
        "CreateRoom" => {
            let name = body["name"].as_str().unwrap_or_default().to_string();
            if !name.is_empty() {
                rooms.entry(name.clone()).or_default();
            }
            json!({ "name": name })
        }
        "ListRooms" => json!({
            "rooms": rooms.keys().map(|name| json!({ "name": name })).collect::<Vec<_>>()
        }),
        "ListParticipants" => match rooms.get(&room) {
            Some(people) => json!({
                "participants": people
                    .iter()
                    .map(|(user, sid)| json!({ "identity": user.to_string(), "sid": sid }))
                    .collect::<Vec<_>>()
            }),
            None => {
                return (
                    StatusCode::NOT_FOUND,
                    axum::Json(
                        json!({ "code": "not_found", "msg": "requested room does not exist" }),
                    ),
                )
                    .into_response();
            }
        },
        "RemoveParticipant" => {
            let identity = body["identity"].as_str().unwrap_or_default().to_string();
            if let Some(people) = rooms.get_mut(&room) {
                people.retain(|(user, _)| user.to_string() != identity);
            }
            json!({})
        }
        "DeleteRoom" => {
            rooms.remove(&room);
            json!({})
        }
        _ => json!({}),
    };
    (StatusCode::OK, axum::Json(answer)).into_response()
}

pub(crate) struct VideoTest {
    pub(crate) app: Router,
    pub(crate) state: AppState,
    pub(crate) pool: PgPool,
    pub(crate) admin_id: Uuid,
    pub(crate) livekit: FakeLiveKit,
    pub(crate) _suite: support::TestSuiteContext,
}

pub(crate) async fn video_test() -> Option<VideoTest> {
    video_test_with_mail(None).await
}

const CONSOLE_URL: &str = "https://console.gmed-health.test";

/// [`video_test`] with e-mail sent to the stand-in mail API at `mail_api_url`.
pub(crate) async fn video_test_with_mail(mail_api_url: Option<String>) -> Option<VideoTest> {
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

pub(crate) fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

pub(crate) async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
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

pub(crate) async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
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

pub(crate) async fn seed_patient_assignment(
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

pub(crate) async fn revoke_assignment(pool: &PgPool, patient_id: Uuid, user_id: Uuid) {
    sqlx::query(
        "UPDATE patient_assignments SET revoked_at = now() WHERE patient_id = $1 AND user_id = $2",
    )
    .bind(patient_id)
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
}

/// A bearer of a real, live session (an unrevoked family holding an unused,
/// unexpired refresh token): the join rule needs one.
pub(crate) async fn sign_in(pool: &PgPool, user_id: Uuid, role: &str) -> String {
    let family: Uuid =
        sqlx::query_scalar("INSERT INTO token_families (user_id) VALUES ($1) RETURNING id")
            .bind(user_id)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO refresh_tokens (family_id, token_hash, expires_at)
         VALUES ($1, $2, now() + interval '30 days')",
    )
    .bind(family)
    .bind(format!("test-refresh-{}", Uuid::new_v4().simple()))
    .execute(pool)
    .await
    .unwrap();
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, family).unwrap();
    format!("Bearer {token}")
}

pub(crate) async fn call_api(
    app: &Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
    selected_patient: Option<Uuid>,
) -> (StatusCode, Value) {
    let path = format!("/video-calls{path}");
    api_request(app, method, &path, bearer, body, selected_patient).await
}

/// Like [`call_api`] for any path below `/api/v1`.
pub(crate) async fn api_request(
    app: &Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
    selected_patient: Option<Uuid>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("/api/v1{path}"))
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

pub(crate) fn call_id_of(body: &Value) -> Uuid {
    Uuid::parse_str(body["id"].as_str().expect("call id")).unwrap()
}

pub(crate) async fn room_name(pool: &PgPool, call_id: Uuid) -> String {
    sqlx::query_scalar("SELECT room_name FROM video_calls WHERE id = $1")
        .bind(call_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(crate) async fn end_state(pool: &PgPool, call_id: Uuid) -> (bool, Option<String>) {
    sqlx::query_as("SELECT ended_at IS NOT NULL, end_reason FROM video_calls WHERE id = $1")
        .bind(call_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(crate) async fn call_count(pool: &PgPool, user_id: Uuid) -> i64 {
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
pub(crate) fn token_claims(token: &str) -> Value {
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

pub(crate) fn participant_state(view: &Value, user_id: Uuid) -> String {
    view["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|participant| participant["user_id"] == json!(user_id))
        .map(|participant| participant["state"].as_str().unwrap().to_string())
        .expect("participant")
}

/// A patient manager, a portal login and its patient record, all assigned.
pub(crate) struct PatientCase {
    pub(crate) manager: Uuid,
    pub(crate) manager_bearer: String,
    pub(crate) portal: Uuid,
    pub(crate) portal_bearer: String,
    pub(crate) patient: Uuid,
}

pub(crate) async fn patient_case(test: &VideoTest, prefix: &str) -> PatientCase {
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
        ("GET", "/recent".to_string(), None),
        ("GET", "/callable".to_string(), None),
        ("GET", format!("/{call}"), None),
        ("POST", format!("/{call}/join"), None),
        ("POST", format!("/{call}/leave"), None),
        ("POST", format!("/{call}/decline"), None),
        ("POST", format!("/{call}/end"), None),
        (
            "POST",
            format!("/{call}/participants"),
            Some(json!({ "user_id": Uuid::new_v4() })),
        ),
        (
            "POST",
            format!("/{call}/participants/{}/ring", Uuid::new_v4()),
            None,
        ),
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
async fn it_admin_may_call_the_ceo_and_an_interpreter() {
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
    // Colleagues call any colleague; the chat's role pairs do not apply to
    // calls (owner's decision of 14.12.2026).
    let (status, created) = create(&test.app, &it_bearer, interpreter, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["kind"], "direct");
    assert_eq!(call_count(&test.pool, interpreter).await, 1);
    assert_eq!(call_count(&test.pool, it_admin).await, 2);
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

    // The manager and parent must be free for the call about the other child.
    assert_eq!(
        call_api(
            &test.app,
            "POST",
            &format!("/{call_b}/end"),
            &manager_bearer,
            None,
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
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
async fn a_former_participant_cannot_decline_the_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-decline-former").await;
    let (call_id, _) = rung_call(&test, &case).await;
    let now = Utc::now();
    lifecycle::record_join(&test.state, call_id, case.manager, "PA_formerstaff", now)
        .await
        .unwrap();
    lifecycle::record_join(&test.state, call_id, case.portal, "PA_formerguest", now)
        .await
        .unwrap();
    lifecycle::record_leave(
        &test.state,
        call_id,
        case.portal,
        Some("PA_formerguest"),
        now,
    )
    .await
    .unwrap();
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    // The patient was in the call: leaving it is not a «no».
    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/decline"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "video_call_not_declinable", "{refused}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    let declined: bool = sqlx::query_scalar(
        "SELECT declined_at IS NOT NULL FROM video_call_participants WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(case.portal)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert!(!declined);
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
    // The manager reconnects (as LiveKit reports it) and then hangs up: an
    // own leave closes the call only for a person who was in it.
    lifecycle::record_join(
        &test.state,
        answered_id,
        case.manager,
        "PA_caller00003",
        Utc::now(),
    )
    .await
    .unwrap();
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
        // Requests here are sequential. The BIGSERIAL id preserves insertion order
        // even if the database clock is adjusted between two transactions.
        sqlx::query_as(
            "SELECT action, user_id, context FROM audit_log
             WHERE entity_type = 'video_call' AND entity_id = $1
             ORDER BY id",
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
        assert_eq!(rows.len(), 1 + tokens.len(), "{rows:?}");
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
    let allowed_keys = [
        "call_id",
        "peer_user_id",
        "invitee_user_ids",
        "patient_id",
        "lead_id",
        "reason",
    ];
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
pub(crate) struct StoredEvent {
    pub(crate) event_type: String,
    pub(crate) targets: BTreeSet<Uuid>,
    pub(crate) payload: Value,
    pub(crate) patient_id: Option<Uuid>,
}

/// `event_type, entity_type, target_user_ids, payload, patient_id`.
type EventRow = (String, String, Vec<Uuid>, Value, Option<Uuid>);

pub(crate) async fn call_events(pool: &PgPool, call_id: Uuid) -> Vec<StoredEvent> {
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

pub(crate) fn events_of<'a>(events: &'a [StoredEvent], event_type: &str) -> Vec<&'a StoredEvent> {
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
pub(crate) async fn wait_for_events(pool: &PgPool, call_id: Uuid, event_type: &str, count: usize) {
    support::wait_until(&format!("{count} × {event_type}"), || async move {
        events_of(&call_events(pool, call_id).await, event_type).len() >= count
    })
    .await;
}

pub(crate) fn users(ids: &[Uuid]) -> BTreeSet<Uuid> {
    ids.iter().copied().collect()
}

/// One `user_notifications` row of a call.
#[derive(Debug)]
pub(crate) struct StoredNotice {
    pub(crate) user_id: Uuid,
    pub(crate) kind: String,
    pub(crate) patient_id: Option<Uuid>,
    pub(crate) params: Value,
}

pub(crate) async fn call_notices(pool: &PgPool, call_id: Uuid) -> Vec<StoredNotice> {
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

pub(crate) async fn join(app: &Router, bearer: &str, call_id: Uuid) -> (StatusCode, Value) {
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
pub(crate) struct FakeMailApi {
    pub(crate) received: Arc<Mutex<Vec<(HeaderMap, Value)>>>,
    pub(crate) hold: Option<Arc<tokio::sync::Notify>>,
}

impl FakeMailApi {
    pub(crate) fn received(&self) -> Vec<(HeaderMap, Value)> {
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

pub(crate) async fn start_fake_mail_api(fake: FakeMailApi) -> String {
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

/// The events the login's realtime socket replays after `after_seq`
/// (through the real delivery filter), of `entities` only, up to the first
/// `until_type` event of `until_id`.
async fn replay_until(
    state: &AppState,
    bearer: &str,
    after_seq: i64,
    entities: &[Uuid],
    until_id: Uuid,
    until_type: &str,
) -> Vec<Value> {
    let app = Router::new()
        .merge(gmed_server::routes::realtime::public_router())
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (mut client, _) = connect_async(format!("ws://{address}/events/ws?last_seq={after_seq}"))
        .await
        .unwrap();
    let token = bearer.trim_start_matches("Bearer ").to_string();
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
            .expect("replayed realtime events")
            .unwrap()
            .unwrap();
        let Message::Text(text) = frame else {
            continue;
        };
        let event: Value = serde_json::from_str(text.as_str()).unwrap();
        let Some(entity) = event["entity_id"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
        else {
            continue;
        };
        // The socket's own frames (`realtime.connected`) name the login.
        let own_frame = event["type"]
            .as_str()
            .is_some_and(|kind| kind.starts_with("realtime."));
        if own_frame || !entities.contains(&entity) {
            continue;
        }
        let done = entity == until_id && event["type"] == until_type;
        received.push(event);
        if done {
            break;
        }
    }
    client.close(None).await.unwrap();
    server.abort();
    received
}

#[tokio::test]
async fn the_ring_reaches_a_closed_cabinet_through_the_delivery_filter() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-filter-closed").await;
    let call_id = Uuid::new_v4();
    // A cursor a client could hold (`last_seq` > 0: a zero cursor replays
    // nothing).
    gmed_server::realtime::publish_user_profile_event(&test.state, None, case.manager, json!({}))
        .await;
    let after_seq: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(seq), 0) FROM realtime_events")
        .fetch_one(&test.pool)
        .await
        .unwrap();
    // A non-video event addressed to the login, then a ring addressed to it.
    gmed_server::realtime::publish_user_profile_event(&test.state, None, case.portal, json!({}))
        .await;
    gmed_server::realtime::publish_event(
        &test.state,
        gmed_server::realtime::RealtimeEvent::new("video_call.ringing", "video_call", call_id)
            .target_users(vec![case.portal])
            .payload(json!({ "kind": "direct", "initiator_user_id": case.manager })),
    )
    .await;
    let types = |events: &[Value]| -> Vec<String> {
        events
            .iter()
            .map(|event| event["type"].as_str().unwrap().to_string())
            .collect()
    };
    let entities = [case.portal, call_id];

    // An open cabinet hears both.
    let open = replay_until(
        &test.state,
        &case.portal_bearer,
        after_seq,
        &entities,
        call_id,
        "video_call.ringing",
    )
    .await;
    assert_eq!(types(&open), ["user.updated", "video_call.ringing"]);

    // A closed cabinet hears the ring only: the event before it in the
    // replay is filtered out.
    sqlx::query("INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)")
        .bind(case.patient)
        .bind(test.admin_id)
        .execute(&test.pool)
        .await
        .unwrap();
    let closed = replay_until(
        &test.state,
        &case.portal_bearer,
        after_seq,
        &entities,
        call_id,
        "video_call.ringing",
    )
    .await;
    assert_eq!(types(&closed), ["video_call.ringing"]);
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
    // The manager was in the room (as LiveKit reports it) and hangs up.
    lifecycle::record_join(
        &test.state,
        quiet_id,
        case.manager,
        "PA_quietcall01",
        Utc::now(),
    )
    .await
    .unwrap();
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

/// The patient's one `video_call_missed` notice of the call, and nothing else.
async fn assert_one_missed_notice(test: &VideoTest, case: &PatientCase, call_id: Uuid) {
    let notices = call_notices(&test.pool, call_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].user_id, case.portal);
    assert_eq!(notices[0].kind, "video_call_missed");
    assert_eq!(notices[0].patient_id, Some(case.patient));
    assert_eq!(
        notices[0].params,
        json!({ "caller_name": user_name(&test.pool, case.manager).await })
    );
}

#[tokio::test]
async fn ending_for_all_while_ringing_leaves_a_missed_notice() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-end-ringing").await;
    let (call_id, _) = rung_call(&test, &case).await;
    lifecycle::record_join(
        &test.state,
        call_id,
        case.manager,
        "PA_endring0001",
        Utc::now(),
    )
    .await
    .unwrap();
    let end = format!("/{call_id}/end");
    let (status, _) = call_api(&test.app, "POST", &end, &case.manager_bearer, None, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("ended_by_staff".to_string()))
    );
    assert_one_missed_notice(&test, &case, call_id).await;
    // Ending again writes no second notice.
    let (status, _) = call_api(&test.app, "POST", &end, &case.manager_bearer, None, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_one_missed_notice(&test, &case, call_id).await;

    // The patient was in the call: no missed notice, whatever the reason.
    let answered = patient_case(&test, "video-end-answered").await;
    let (answered_id, _) = connected_call(&test, &answered).await;
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{answered_id}/end"),
        &answered.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(call_notices(&test.pool, answered_id).await.is_empty());
}

#[tokio::test]
async fn a_ring_that_ends_as_staff_left_leaves_a_missed_notice() {
    let Some(test) = video_test().await else {
        return;
    };
    // The manager rang, was in the room and closed the tab; the room is
    // still there (empty) and the patient never answered.
    let case = patient_case(&test, "video-staff-left-ring").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let started = staff_joined_at(&test.pool, call_id).await;
    lifecycle::record_join(
        &test.state,
        call_id,
        case.manager,
        "PA_leftring001",
        started,
    )
    .await
    .unwrap();
    lifecycle::record_leave(
        &test.state,
        call_id,
        case.manager,
        Some("PA_leftring001"),
        started,
    )
    .await
    .unwrap();
    test.livekit.set_room(&room, &[]);

    // 60 s after the leave, still under the 2 minutes of the no-answer rule.
    let outcome =
        reconcile::reconcile_open_calls(&test.state, started + chrono::Duration::seconds(60)).await;
    assert_eq!(outcome.closed_staff_left, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("staff_left".to_string()))
    );
    assert_one_missed_notice(&test, &case, call_id).await;

    // A patient who was in the call gets none when it ends as staff_left.
    let answered = patient_case(&test, "video-staff-left-answered").await;
    let (answered_id, answered_room) = connected_call(&test, &answered).await;
    let left_at = Utc::now();
    lifecycle::record_leave(
        &test.state,
        answered_id,
        answered.manager,
        Some("PA_manager"),
        left_at,
    )
    .await
    .unwrap();
    test.livekit
        .set_room(&answered_room, &[(answered.portal, "PA_portal")]);
    let outcome =
        reconcile::reconcile_open_calls(&test.state, left_at + chrono::Duration::seconds(60)).await;
    assert_eq!(outcome.closed_staff_left, 1, "{outcome:?}");
    assert!(call_notices(&test.pool, answered_id).await.is_empty());
}

// ---------------------------------------------------------------------------
// LiveKit webhook and the reconciler
// ---------------------------------------------------------------------------

const WEBHOOK_PATH: &str = "/api/v1/public/livekit/webhook";

/// The captured bodies (Task 1) of one person's second connection: LiveKit
/// first reported the leave of the old connection, then the new join.
const FIXTURE_JOINED: &[u8] = include_bytes!("fixtures/livekit/participant_joined.json");
const FIXTURE_RECONNECT_LEFT: &[u8] = include_bytes!("fixtures/livekit/reconnect_left.json");
const FIXTURE_RECONNECT_JOINED: &[u8] = include_bytes!("fixtures/livekit/reconnect_joined.json");
const FIXTURE_IDENTITY: &str = "3f2b6c1e-8a4d-4f7b-9c2e-1d5a6b7c8e90";
const FIXTURE_ROOM: &str = "gmed-fdab4a4ea8864c48c90397cebb3f67a7";
const FIXTURE_OLD_SID: &str = "PA_FPEckQz8jta8";
const FIXTURE_NEW_SID: &str = "PA_LVDv7FTDx5xu";

/// The `Authorization` value LiveKit would send with `body`, signed for now.
fn sign_webhook(body: &[u8]) -> String {
    sign_webhook_with(body, LIVEKIT_SECRET)
}

fn sign_webhook_with(body: &[u8], secret: &str) -> String {
    let now = Utc::now().timestamp();
    let claims = json!({
        "iss": LIVEKIT_KEY,
        "iat": now,
        "nbf": now,
        "exp": now + 300,
        "sha256": STANDARD.encode(Sha256::digest(body)),
    });
    jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()).unwrap(),
    )
    .unwrap()
}

async fn post_webhook(app: &Router, body: &[u8], authorization: Option<&str>) -> StatusCode {
    let mut request = Request::builder()
        .method("POST")
        .uri(WEBHOOK_PATH)
        .header("Content-Type", "application/webhook+json");
    if let Some(authorization) = authorization {
        request = request.header("Authorization", authorization);
    }
    app.clone()
        .oneshot(request.body(Body::from(body.to_vec())).unwrap())
        .await
        .unwrap()
        .status()
}

/// `body` posted with a valid signature.
pub(crate) async fn send_webhook(app: &Router, body: &[u8]) -> StatusCode {
    post_webhook(app, body, Some(&sign_webhook(body))).await
}

pub(crate) fn participant_event(
    event: &str,
    room: &str,
    identity: &str,
    sid: &str,
    at: DateTime<Utc>,
) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "event": event,
        "room": { "sid": "RM_synthetic01", "name": room },
        "participant": { "sid": sid, "identity": identity, "state": "ACTIVE" },
        "id": format!("EV_{}", Uuid::new_v4().simple()),
        "createdAt": at.timestamp().to_string(),
    }))
    .unwrap()
}

fn room_event(event: &str, room: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "event": event,
        "room": { "sid": "RM_synthetic01", "name": room },
        "id": format!("EV_{}", Uuid::new_v4().simple()),
        "createdAt": Utc::now().timestamp().to_string(),
    }))
    .unwrap()
}

/// `(user_id, session_id, open)` of every presence row of the call.
async fn presence(pool: &PgPool, call_id: Uuid) -> Vec<(Uuid, String, bool)> {
    sqlx::query_as(
        "SELECT user_id, session_id, left_at IS NULL FROM video_call_presence
         WHERE call_id = $1 ORDER BY joined_at, session_id",
    )
    .bind(call_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn open_sessions(pool: &PgPool, call_id: Uuid, user_id: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT session_id FROM video_call_presence
         WHERE call_id = $1 AND user_id = $2 AND left_at IS NULL ORDER BY session_id",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

pub(crate) async fn audit_count(pool: &PgPool, call_id: Uuid, action: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_log
         WHERE entity_type = 'video_call' AND entity_id = $1 AND action = $2",
    )
    .bind(call_id)
    .bind(action)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// `(actor, context)` of the call's `video_call_participant_removed` rows.
async fn removal_audits(pool: &PgPool, call_id: Uuid) -> Vec<(Option<Uuid>, Value)> {
    sqlx::query_as(
        "SELECT user_id, context FROM audit_log
         WHERE entity_type = 'video_call' AND entity_id = $1
           AND action = 'video_call_participant_removed'
         ORDER BY created_at, id",
    )
    .bind(call_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn created_at(pool: &PgPool, call_id: Uuid) -> DateTime<Utc> {
    sqlx::query_scalar("SELECT created_at FROM video_calls WHERE id = $1")
        .bind(call_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The identities LiveKit was asked to remove.
pub(crate) fn removed_identities(livekit: &FakeLiveKit) -> BTreeSet<Uuid> {
    livekit
        .calls("RemoveParticipant")
        .iter()
        .map(|body| Uuid::parse_str(body["identity"].as_str().unwrap()).unwrap())
        .collect()
}

pub(crate) async fn view_of(app: &Router, bearer: &str, call_id: Uuid) -> Value {
    let (status, view) = call_api(app, "GET", &format!("/{call_id}"), bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    view
}

/// A call the manager started (joined through the API) and rang, with
/// both people connected to its room: presence rows and LiveKit's
/// participant list agree.
pub(crate) async fn connected_call(test: &VideoTest, case: &PatientCase) -> (Uuid, String) {
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let (status, joined) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;
    let room = room_name(&test.pool, call_id).await;
    let now = Utc::now();
    for (user, sid) in [(case.manager, "PA_manager"), (case.portal, "PA_portal")] {
        assert!(
            lifecycle::record_join(&test.state, call_id, user, sid, now)
                .await
                .unwrap()
        );
    }
    test.livekit.set_room(
        &room,
        &[(case.manager, "PA_manager"), (case.portal, "PA_portal")],
    );
    (call_id, room)
}

/// A call the manager started and rang; nobody is connected yet.
async fn rung_call(test: &VideoTest, case: &PatientCase) -> (Uuid, String) {
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let (status, joined) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;
    (call_id, room_name(&test.pool, call_id).await)
}

#[tokio::test]
async fn a_signed_webhook_records_presence_and_makes_the_call_active() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-hook").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let at = DateTime::from_timestamp(Utc::now().timestamp() - 5, 0).unwrap();

    for (user, sid) in [
        (case.manager, "PA_hookmanager"),
        (case.portal, "PA_hookportal"),
    ] {
        let body = participant_event("participant_joined", &room, &user.to_string(), sid, at);
        assert_eq!(send_webhook(&test.app, &body).await, StatusCode::OK);
    }
    assert_eq!(
        presence(&test.pool, call_id).await,
        vec![
            (case.manager, "PA_hookmanager".to_string(), true),
            (case.portal, "PA_hookportal".to_string(), true),
        ]
    );
    // The event's own time is the join time.
    let joined_at: Vec<DateTime<Utc>> =
        sqlx::query_scalar("SELECT joined_at FROM video_call_presence WHERE call_id = $1")
            .bind(call_id)
            .fetch_all(&test.pool)
            .await
            .unwrap();
    assert_eq!(joined_at, vec![at, at]);
    let view = view_of(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(view["state"], "active");
    assert_eq!(participant_state(&view, case.manager), "present");
    assert_eq!(participant_state(&view, case.portal), "present");
    wait_for_events(&test.pool, call_id, "video_call.updated", 3).await;

    // A replayed join changes nothing.
    let replay = participant_event(
        "participant_joined",
        &room,
        &case.portal.to_string(),
        "PA_hookportal",
        at,
    );
    assert_eq!(send_webhook(&test.app, &replay).await, StatusCode::OK);
    assert_eq!(presence(&test.pool, call_id).await.len(), 2);

    // A leave LiveKit reports closes that connection, never the call.
    let left = participant_event(
        "participant_left",
        &room,
        &case.portal.to_string(),
        "PA_hookportal",
        Utc::now(),
    );
    assert_eq!(send_webhook(&test.app, &left).await, StatusCode::OK);
    assert!(
        open_sessions(&test.pool, call_id, case.portal)
            .await
            .is_empty()
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    let view = view_of(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(participant_state(&view, case.portal), "left");
    assert_eq!(view["state"], "active");

    // The room finished: two people were in it, so the call was completed.
    test.livekit.remove_room(&room);
    let finished = room_event("room_finished", &room);
    assert_eq!(send_webhook(&test.app, &finished).await, StatusCode::OK);
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("completed".to_string()))
    );
    assert!(
        presence(&test.pool, call_id)
            .await
            .iter()
            .all(|(_, _, open)| !open)
    );
    assert_eq!(
        test.livekit.calls("DeleteRoom"),
        vec![json!({ "room": room })]
    );
    assert_eq!(send_webhook(&test.app, &finished).await, StatusCode::OK);
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        1
    );
    let events = call_events(&test.pool, call_id).await;
    assert_eq!(events_of(&events, "video_call.ended").len(), 1);
}

#[tokio::test]
async fn a_finished_room_with_one_person_closes_the_call_as_missed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-hook-missed").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let joined = participant_event(
        "participant_joined",
        &room,
        &case.manager.to_string(),
        "PA_alone000001",
        Utc::now(),
    );
    assert_eq!(send_webhook(&test.app, &joined).await, StatusCode::OK);
    let left = participant_event(
        "participant_left",
        &room,
        &case.manager.to_string(),
        "PA_alone000001",
        Utc::now(),
    );
    assert_eq!(send_webhook(&test.app, &left).await, StatusCode::OK);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    let finished = room_event("room_finished", &room);
    assert_eq!(send_webhook(&test.app, &finished).await, StatusCode::OK);
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    let notices = call_notices(&test.pool, call_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].user_id, case.portal);
    assert_eq!(notices[0].kind, "video_call_missed");
}

#[tokio::test]
async fn a_tampered_webhook_gets_401_and_changes_nothing() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-hook-tampered").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let body = participant_event(
        "participant_joined",
        &room,
        &case.manager.to_string(),
        "PA_tampered001",
        Utc::now(),
    );
    let authorization = sign_webhook(&body);
    let tampered = String::from_utf8(body.clone())
        .unwrap()
        .replace("PA_tampered001", "PA_tampered002")
        .into_bytes();

    assert_eq!(
        post_webhook(&test.app, &tampered, Some(&authorization)).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post_webhook(&test.app, &body, None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post_webhook(&test.app, &body, Some("Bearer not-a-token")).await,
        StatusCode::UNAUTHORIZED
    );
    let foreign = sign_webhook_with(&body, "another-livekit-secret-that-is-long-0000");
    assert_eq!(
        post_webhook(&test.app, &body, Some(&foreign)).await,
        StatusCode::UNAUTHORIZED
    );
    let finished = room_event("room_finished", &room);
    assert_eq!(
        post_webhook(&test.app, &finished, Some(&authorization)).await,
        StatusCode::UNAUTHORIZED
    );
    assert!(presence(&test.pool, call_id).await.is_empty());
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert!(test.livekit.calls("DeleteRoom").is_empty());

    // The same body with its own signature is taken.
    assert_eq!(
        post_webhook(&test.app, &body, Some(&authorization)).await,
        StatusCode::OK
    );
    assert_eq!(
        presence(&test.pool, call_id).await,
        vec![(case.manager, "PA_tampered001".to_string(), true)]
    );
}

#[tokio::test]
async fn an_unknown_room_answers_200() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-hook-unknown").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let manager = case.manager.to_string();
    let stranger = seed_user(&test.pool, &unique_tag("video-hook-stranger"), "ceo").await;
    let unknown_room = lifecycle::new_room_name();
    let now = Utc::now();

    let quiet_bodies: Vec<Vec<u8>> = vec![
        participant_event("participant_joined", &unknown_room, &manager, "PA_q1", now),
        room_event("room_finished", &unknown_room),
        b"not json at all".to_vec(),
        br#"{"room":{"name":"gmed-00000000000000000000000000000000"}}"#.to_vec(),
        participant_event("track_published", &room, &manager, "PA_q2", now),
        room_event("room_started", &room),
        participant_event(
            "participant_joined",
            &room,
            &stranger.to_string(),
            "PA_q3",
            now,
        ),
        participant_event("participant_joined", &room, "not-a-user-id", "PA_q4", now),
        participant_event("participant_joined", &room, &manager, "", now),
        serde_json::to_vec(&json!({
            "event": "participant_joined",
            "room": { "name": room },
            "participant": { "identity": manager },
        }))
        .unwrap(),
        participant_event(
            "participant_left",
            &room,
            &stranger.to_string(),
            "PA_q5",
            now,
        ),
    ];
    for body in &quiet_bodies {
        assert_eq!(
            send_webhook(&test.app, body).await,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(body)
        );
    }
    assert!(presence(&test.pool, call_id).await.is_empty());
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM video_call_presence")
        .fetch_one(&test.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    // A closed call takes no presence either.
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
    let late = participant_event("participant_joined", &room, &manager, "PA_q6", now);
    assert_eq!(send_webhook(&test.app, &late).await, StatusCode::OK);
    assert!(presence(&test.pool, call_id).await.is_empty());
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("ended_by_staff".to_string()))
    );
}

#[tokio::test]
async fn the_webhook_needs_no_login() {
    // Video off: 503, as every video route.
    {
        let Some(suite) = support::suite_context(TEST_SECRET).await else {
            return;
        };
        let body = room_event("room_finished", &lifecycle::new_room_name());
        assert_eq!(
            post_webhook(&suite.app, &body, Some(&sign_webhook(&body))).await,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-hook-public").await;
    let (call_id, room) = rung_call(&test, &case).await;
    // No session, no cookie: the LiveKit signature is the only credential.
    let body = participant_event(
        "participant_joined",
        &room,
        &case.manager.to_string(),
        "PA_public00001",
        Utc::now(),
    );
    assert_eq!(send_webhook(&test.app, &body).await, StatusCode::OK);
    assert_eq!(
        presence(&test.pool, call_id).await,
        vec![(case.manager, "PA_public00001".to_string(), true)]
    );
}

#[tokio::test]
async fn a_late_leave_of_a_replaced_connection_keeps_the_person_present_and_the_call_open() {
    let identity = Uuid::parse_str(FIXTURE_IDENTITY).unwrap();
    // The captured order (old leave, then new join) and the reverse.
    for (case_name, order) in [
        (
            "captured",
            [FIXTURE_RECONNECT_LEFT, FIXTURE_RECONNECT_JOINED],
        ),
        (
            "reverse",
            [FIXTURE_RECONNECT_JOINED, FIXTURE_RECONNECT_LEFT],
        ),
    ] {
        let Some(test) = video_test().await else {
            return;
        };
        let tag = unique_tag("video-reconnect");
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, name, role)
             VALUES ($1, $2, 'test-password-hash', $3, 'patient_manager')",
        )
        .bind(identity)
        .bind(format!("{tag}-manager@example.com"))
        .bind(format!("patient_manager {tag}"))
        .execute(&test.pool)
        .await
        .unwrap();
        let portal = seed_user(&test.pool, &tag, "patient").await;
        let patient = seed_patient(&test.pool, test.admin_id, &tag).await;
        seed_patient_assignment(&test.pool, patient, identity, test.admin_id).await;
        seed_patient_assignment(&test.pool, patient, portal, test.admin_id).await;
        let manager_bearer = sign_in(&test.pool, identity, "patient_manager").await;
        // A call that rings: the manager is in it, the patient not yet.
        let call_id: Uuid = sqlx::query_scalar(
            "INSERT INTO video_calls (room_name, kind, patient_id, created_by, staff_joined_at)
             VALUES ($1, 'direct', $2, $3, now()) RETURNING id",
        )
        .bind(FIXTURE_ROOM)
        .bind(patient)
        .bind(identity)
        .fetch_one(&test.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO video_call_participants (call_id, user_id, invited_by)
             VALUES ($1, $2, $2), ($1, $3, $2)",
        )
        .bind(call_id)
        .bind(identity)
        .bind(portal)
        .execute(&test.pool)
        .await
        .unwrap();

        assert_eq!(
            send_webhook(&test.app, FIXTURE_JOINED).await,
            StatusCode::OK,
            "{case_name}"
        );
        assert_eq!(
            open_sessions(&test.pool, call_id, identity).await,
            vec![FIXTURE_OLD_SID.to_string()],
            "{case_name}"
        );
        for body in order {
            assert_eq!(
                send_webhook(&test.app, body).await,
                StatusCode::OK,
                "{case_name}"
            );
        }

        assert_eq!(
            open_sessions(&test.pool, call_id, identity).await,
            vec![FIXTURE_NEW_SID.to_string()],
            "{case_name}"
        );
        assert_eq!(
            end_state(&test.pool, call_id).await,
            (false, None),
            "{case_name}"
        );
        assert_eq!(
            audit_count(&test.pool, call_id, "video_call_ended").await,
            0,
            "{case_name}"
        );
        let view = view_of(&test.app, &manager_bearer, call_id).await;
        assert_eq!(view["state"], "ringing", "{case_name}");
        assert_eq!(participant_state(&view, identity), "present", "{case_name}");
        assert!(
            call_notices(&test.pool, call_id).await.is_empty(),
            "{case_name}"
        );
    }
}

#[tokio::test]
async fn a_lost_join_webhook_is_filled_in_by_the_reconciler() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-lost-join").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let (status, joined) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 2).await;
    // Both are in the room; neither join webhook arrived.
    test.livekit.set_room(
        &room,
        &[
            (case.manager, "PA_lostmanager"),
            (case.portal, "PA_lostportal"),
        ],
    );
    assert!(presence(&test.pool, call_id).await.is_empty());
    let updates_before = events_of(
        &call_events(&test.pool, call_id).await,
        "video_call.updated",
    )
    .len();

    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.presence_added, 2, "{outcome:?}");
    assert!(!outcome.skipped, "{outcome:?}");
    assert_eq!(
        presence(&test.pool, call_id).await,
        vec![
            (case.manager, "PA_lostmanager".to_string(), true),
            (case.portal, "PA_lostportal".to_string(), true),
        ]
    );
    let view = view_of(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(view["state"], "active");
    assert_eq!(participant_state(&view, case.manager), "present");
    let updates_after = events_of(
        &call_events(&test.pool, call_id).await,
        "video_call.updated",
    )
    .len();
    assert_eq!(updates_after, updates_before + 1);

    // The next tick finds nothing to do.
    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert!(!outcome.changed(), "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
}

#[tokio::test]
async fn a_call_whose_room_is_gone_is_closed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-room-gone").await;
    let (call_id, room) = connected_call(&test, &case).await;
    // LiveKit restarted: the room and its people are gone, and no webhook
    // told GMED.
    test.livekit.remove_room(&room);
    let now = Utc::now();

    // Right after the staff join the room may still be coming up: the
    // presence follows LiveKit, the call stays.
    let outcome = reconcile::reconcile_open_calls(&test.state, now).await;
    assert_eq!(outcome.presence_closed, 2, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    let outcome =
        reconcile::reconcile_open_calls(&test.state, now + chrono::Duration::minutes(3)).await;
    assert_eq!(outcome.closed_completed, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("completed".to_string()))
    );
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .contains(&json!({ "room": room }))
    );
    // The patient is not left waiting: the call reads as ended.
    let view = view_of(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(view["state"], "ended");
    let events = call_events(&test.pool, call_id).await;
    assert_eq!(events_of(&events, "video_call.ended").len(), 1);
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        1
    );
}

/// Runs one tick and checks that `expected` were removed from the call,
/// each with one audit row of ids and a reason code only.
async fn assert_removed(test: &VideoTest, call_id: Uuid, expected: &[Uuid]) {
    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.participants_removed, expected.len(), "{outcome:?}");
    assert_eq!(removed_identities(&test.livekit), users(expected));
    for user in expected {
        assert!(open_sessions(&test.pool, call_id, *user).await.is_empty());
    }
    let audits = removal_audits(&test.pool, call_id).await;
    assert_eq!(audits.len(), expected.len(), "{audits:?}");
    let mut audited = BTreeSet::new();
    for (actor, context) in &audits {
        assert_eq!(*actor, None, "{context}");
        let keys: BTreeSet<&str> = context
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from(["call_id", "reason", "user_id"]),
            "{context}"
        );
        assert_eq!(context["call_id"], json!(call_id));
        assert_eq!(context["reason"], "access_lost");
        audited.insert(Uuid::parse_str(context["user_id"].as_str().unwrap()).unwrap());
    }
    assert_eq!(audited, users(expected));
    wait_for_events(&test.pool, call_id, "video_call.updated", 2).await;

    // The next tick removes nobody again.
    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.participants_removed, 0, "{outcome:?}");
    assert_eq!(
        removal_audits(&test.pool, call_id).await.len(),
        expected.len()
    );
}

#[tokio::test]
async fn a_participant_whose_assignment_was_revoked_is_removed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-remove-assignment").await;
    let (call_id, _) = connected_call(&test, &case).await;
    revoke_assignment(&test.pool, case.patient, case.manager).await;
    // Without the shared patient neither side may talk to the other.
    assert_removed(&test, call_id, &[case.manager, case.portal]).await;
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
}

#[tokio::test]
async fn a_participant_whose_cabinet_was_closed_is_removed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-remove-cabinet").await;
    let (call_id, _) = connected_call(&test, &case).await;
    sqlx::query("INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)")
        .bind(case.patient)
        .bind(test.admin_id)
        .execute(&test.pool)
        .await
        .unwrap();
    assert_removed(&test, call_id, &[case.manager, case.portal]).await;
}

#[tokio::test]
async fn a_participant_whose_account_was_disabled_is_removed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-remove-disabled").await;
    let (call_id, _) = connected_call(&test, &case).await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(case.portal)
        .execute(&test.pool)
        .await
        .unwrap();
    // The manager's chat partner is gone too, so the manager is removed as well.
    assert_removed(&test, call_id, &[case.manager, case.portal]).await;
}

#[tokio::test]
async fn a_participant_whose_sessions_all_expired_is_removed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-remove-expired").await;
    let (call_id, _) = connected_call(&test, &case).await;
    // The family stays unrevoked; only its refresh token ran out.
    sqlx::query(
        "UPDATE refresh_tokens SET expires_at = now() - interval '1 minute'
         WHERE family_id IN (SELECT id FROM token_families WHERE user_id = $1)",
    )
    .bind(case.portal)
    .execute(&test.pool)
    .await
    .unwrap();
    assert_removed(&test, call_id, &[case.portal]).await;
    assert_eq!(
        open_sessions(&test.pool, call_id, case.manager).await,
        vec!["PA_manager".to_string()]
    );
    let (status, refused) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
}

#[tokio::test]
async fn a_room_without_an_open_call_is_deleted() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-orphan").await;
    let (call_id, room) = connected_call(&test, &case).await;
    // A closed call whose room is still there (somebody reconnected with a
    // token issued before the close).
    let other = patient_case(&test, "video-orphan-closed").await;
    let (closed_id, closed_room) = rung_call(&test, &other).await;
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{closed_id}/end"),
        &other.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    test.livekit.set_room(&closed_room, &[]);
    let orphan = lifecycle::new_room_name();
    test.livekit.set_room(&orphan, &[]);
    test.livekit.set_room("another-app-room", &[]);
    let deletes_before = test.livekit.calls("DeleteRoom").len();

    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.rooms_deleted, 2, "{outcome:?}");
    let deleted: BTreeSet<String> = test.livekit.calls("DeleteRoom")[deletes_before..]
        .iter()
        .map(|body| body["room"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(deleted, BTreeSet::from([orphan, closed_room]));
    let mut expected = vec![room, "another-app-room".to_string()];
    expected.sort();
    assert_eq!(test.livekit.rooms(), expected);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
}

#[tokio::test]
async fn the_call_ends_60_seconds_after_the_last_staff_member_left() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-staff-left").await;
    let (call_id, room) = connected_call(&test, &case).await;
    let left_at = Utc::now();
    assert_eq!(
        lifecycle::record_leave(
            &test.state,
            call_id,
            case.manager,
            Some("PA_manager"),
            left_at
        )
        .await
        .unwrap(),
        LeaveOutcome::StillOpen
    );
    test.livekit.set_room(&room, &[(case.portal, "PA_portal")]);

    let outcome =
        reconcile::reconcile_open_calls(&test.state, left_at + chrono::Duration::seconds(59)).await;
    assert_eq!(outcome.closed_staff_left, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert_eq!(
        open_sessions(&test.pool, call_id, case.portal).await,
        vec!["PA_portal".to_string()]
    );

    let outcome =
        reconcile::reconcile_open_calls(&test.state, left_at + chrono::Duration::seconds(60)).await;
    assert_eq!(outcome.closed_staff_left, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("staff_left".to_string()))
    );
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .contains(&json!({ "room": room }))
    );
    let view = view_of(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(view["state"], "ended");
    assert_eq!(view["end_reason"], "staff_left");
}

#[tokio::test]
async fn a_call_older_than_4_hours_is_closed_as_timeout() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-timeout").await;
    let (call_id, room) = connected_call(&test, &case).await;
    let created = created_at(&test.pool, call_id).await;

    let outcome = reconcile::reconcile_open_calls(
        &test.state,
        created + chrono::Duration::hours(4) - chrono::Duration::minutes(1),
    )
    .await;
    assert!(!outcome.changed(), "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    let outcome = reconcile::reconcile_open_calls(
        &test.state,
        created + chrono::Duration::hours(4) + chrono::Duration::seconds(1),
    )
    .await;
    assert_eq!(outcome.closed_timeout, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("timeout".to_string()))
    );
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .contains(&json!({ "room": room }))
    );
    assert!(
        presence(&test.pool, call_id)
            .await
            .iter()
            .all(|(_, _, open)| !open)
    );
}

#[tokio::test]
async fn a_call_nobody_entered_is_closed_without_a_missed_notice() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-unentered").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let created = created_at(&test.pool, call_id).await;

    let outcome = reconcile::reconcile_open_calls(
        &test.state,
        created + chrono::Duration::minutes(5) - chrono::Duration::seconds(1),
    )
    .await;
    assert!(!outcome.changed(), "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    let outcome = reconcile::reconcile_open_calls(
        &test.state,
        created + chrono::Duration::minutes(5) + chrono::Duration::seconds(1),
    )
    .await;
    assert_eq!(outcome.closed_missed, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    assert!(call_notices(&test.pool, call_id).await.is_empty());
    let events = call_events(&test.pool, call_id).await;
    assert!(events_of(&events, "video_call.ringing").is_empty());
    assert_eq!(events_of(&events, "video_call.ended").len(), 1);
}

#[tokio::test]
async fn a_livekit_outage_leaves_the_call_open_for_the_next_tick() {
    let Some(test) = video_test().await else {
        return;
    };
    // A healthy young call: both people were in it, nothing is too old.
    let case = patient_case(&test, "video-outage").await;
    let (call_id, room) = connected_call(&test, &case).await;
    test.livekit.remove_room(&room);
    test.livekit.set_down(true);
    let later = Utc::now() + chrono::Duration::minutes(10);

    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert!(!outcome.skipped, "{outcome:?}");
    assert!(outcome.livekit_unreachable, "{outcome:?}");
    assert!(!outcome.changed(), "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert!(
        presence(&test.pool, call_id)
            .await
            .iter()
            .all(|(_, _, open)| *open)
    );
    assert_eq!(test.livekit.calls("ListRooms").len(), 1);
    assert!(test.livekit.calls("ListParticipants").is_empty());
    assert!(test.livekit.calls("DeleteRoom").is_empty());

    // Back up: the missing room is noticed and the call closes.
    test.livekit.set_down(false);
    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert!(!outcome.livekit_unreachable, "{outcome:?}");
    assert_eq!(outcome.closed_completed, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("completed".to_string()))
    );
}

#[tokio::test]
async fn the_age_rules_still_close_calls_while_livekit_is_down() {
    let Some(test) = video_test().await else {
        return;
    };
    // Both people were in it: only the 4 h limit can close it.
    let long = patient_case(&test, "video-outage-long").await;
    let (long_id, _) = connected_call(&test, &long).await;
    // The manager took a token and never connected; the patient is in.
    let never = patient_case(&test, "video-outage-staff-never").await;
    let (never_id, never_room) = rung_call(&test, &never).await;
    lifecycle::record_join(
        &test.state,
        never_id,
        never.portal,
        "PA_outagewait1",
        Utc::now(),
    )
    .await
    .unwrap();
    test.livekit
        .set_room(&never_room, &[(never.portal, "PA_outagewait1")]);
    // The manager rings alone; nobody answers.
    let ringing = patient_case(&test, "video-outage-ringing").await;
    let (ringing_id, ringing_room) = rung_call(&test, &ringing).await;
    lifecycle::record_join(
        &test.state,
        ringing_id,
        ringing.manager,
        "PA_outagering1",
        Utc::now(),
    )
    .await
    .unwrap();
    test.livekit
        .set_room(&ringing_room, &[(ringing.manager, "PA_outagering1")]);
    let rang = staff_joined_at(&test.pool, ringing_id).await;
    // Created, never entered.
    let quiet = patient_case(&test, "video-outage-unentered").await;
    let (status, created) = create(&test.app, &quiet.manager_bearer, quiet.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let quiet_id = call_id_of(&created);
    test.livekit.set_down(true);

    // (4a) and (4b) need the participant list: without it both calls stay
    // open, however long they have rung.
    let outcome =
        reconcile::reconcile_open_calls(&test.state, rang + chrono::Duration::minutes(3)).await;
    assert!(!outcome.skipped, "{outcome:?}");
    assert_eq!(
        outcome,
        ReconcileOutcome {
            livekit_unreachable: true,
            ..ReconcileOutcome::default()
        }
    );
    for call in [never_id, ringing_id, quiet_id, long_id] {
        assert_eq!(end_state(&test.pool, call).await, (false, None));
    }

    // (2) Never started and older than 5 minutes.
    let quiet_created = created_at(&test.pool, quiet_id).await;
    let outcome = reconcile::reconcile_open_calls(
        &test.state,
        quiet_created + chrono::Duration::minutes(5) + chrono::Duration::seconds(1),
    )
    .await;
    assert_eq!(
        outcome,
        ReconcileOutcome {
            livekit_unreachable: true,
            closed_missed: 1,
            ..ReconcileOutcome::default()
        }
    );
    assert_eq!(
        end_state(&test.pool, quiet_id).await,
        (true, Some("missed".to_string()))
    );
    // The normal close: the room deletion is tried (and fails), the
    // participants are told.
    let quiet_room = room_name(&test.pool, quiet_id).await;
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .contains(&json!({ "room": quiet_room }))
    );
    let events = call_events(&test.pool, quiet_id).await;
    assert_eq!(events_of(&events, "video_call.ended").len(), 1);
    for call in [never_id, ringing_id, long_id] {
        assert_eq!(end_state(&test.pool, call).await, (false, None));
    }
    assert!(test.livekit.calls("ListParticipants").is_empty());

    // The first tick that can ask LiveKit closes the two rung calls.
    test.livekit.set_down(false);
    let outcome = reconcile::reconcile_open_calls(
        &test.state,
        quiet_created + chrono::Duration::minutes(5) + chrono::Duration::seconds(1),
    )
    .await;
    assert!(!outcome.livekit_unreachable, "{outcome:?}");
    assert_eq!(outcome.closed_missed, 2, "{outcome:?}");
    for call in [never_id, ringing_id] {
        assert_eq!(
            end_state(&test.pool, call).await,
            (true, Some("missed".to_string()))
        );
    }
    assert_eq!(end_state(&test.pool, long_id).await, (false, None));
    test.livekit.set_down(true);

    // (1) Older than 4 hours.
    let long_created = created_at(&test.pool, long_id).await;
    let outcome = reconcile::reconcile_open_calls(
        &test.state,
        long_created + chrono::Duration::hours(4) + chrono::Duration::seconds(1),
    )
    .await;
    assert_eq!(
        outcome,
        ReconcileOutcome {
            livekit_unreachable: true,
            closed_timeout: 1,
            ..ReconcileOutcome::default()
        }
    );
    assert_eq!(
        end_state(&test.pool, long_id).await,
        (true, Some("timeout".to_string()))
    );
}

#[tokio::test]
async fn a_failed_participant_list_closes_nothing_by_the_presence_rules() {
    let Some(test) = video_test().await else {
        return;
    };
    // (4a) The manager never connected; the patient waits in the room.
    let never = patient_case(&test, "video-broken-staff-never").await;
    let (never_id, never_room) = rung_call(&test, &never).await;
    lifecycle::record_join(
        &test.state,
        never_id,
        never.portal,
        "PA_brokenwait1",
        Utc::now(),
    )
    .await
    .unwrap();
    test.livekit
        .set_room(&never_room, &[(never.portal, "PA_brokenwait1")]);
    // (4b) The manager rings alone.
    let ringing = patient_case(&test, "video-broken-ringing").await;
    let (ringing_id, ringing_room) = rung_call(&test, &ringing).await;
    lifecycle::record_join(
        &test.state,
        ringing_id,
        ringing.manager,
        "PA_brokenring1",
        Utc::now(),
    )
    .await
    .unwrap();
    test.livekit
        .set_room(&ringing_room, &[(ringing.manager, "PA_brokenring1")]);
    test.livekit.break_room(&never_room);
    test.livekit.break_room(&ringing_room);
    let later = staff_joined_at(&test.pool, ringing_id).await + chrono::Duration::minutes(3);

    // The rooms are listed, the participant lists fail: nothing closes.
    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert!(!outcome.livekit_unreachable, "{outcome:?}");
    assert_eq!(outcome.failed_calls, 2, "{outcome:?}");
    assert_eq!(outcome.closed_missed, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, never_id).await, (false, None));
    assert_eq!(end_state(&test.pool, ringing_id).await, (false, None));
    // The calls' rooms are not taken for orphans either.
    assert!(test.livekit.calls("DeleteRoom").is_empty());

    // Once the lists come back, both close.
    test.livekit.mend_room(&never_room);
    test.livekit.mend_room(&ringing_room);
    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert_eq!(outcome.closed_missed, 2, "{outcome:?}");
    assert_eq!(outcome.failed_calls, 0, "{outcome:?}");
}

#[tokio::test]
async fn one_failing_call_does_not_stop_the_others() {
    let Some(test) = video_test().await else {
        return;
    };
    let first = patient_case(&test, "video-isolated-a").await;
    let second = patient_case(&test, "video-isolated-b").await;
    let (broken_id, broken_room) = rung_call(&test, &first).await;
    let (healthy_id, healthy_room) = rung_call(&test, &second).await;
    test.livekit
        .set_room(&broken_room, &[(first.manager, "PA_brokenroom1")]);
    test.livekit.break_room(&broken_room);
    test.livekit
        .set_room(&healthy_room, &[(second.manager, "PA_healthyroom")]);

    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.failed_calls, 1, "{outcome:?}");
    assert_eq!(outcome.presence_added, 1, "{outcome:?}");
    assert!(presence(&test.pool, broken_id).await.is_empty());
    assert_eq!(
        presence(&test.pool, healthy_id).await,
        vec![(second.manager, "PA_healthyroom".to_string(), true)]
    );
    assert_eq!(end_state(&test.pool, broken_id).await, (false, None));
    // A room whose call could not be checked is not mistaken for an orphan.
    assert!(test.livekit.calls("DeleteRoom").is_empty());
}

#[tokio::test]
async fn a_tick_is_skipped_while_another_instance_holds_the_lock() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-tick-lock").await;
    let (status, created) = create(&test.app, &case.manager_bearer, case.portal, None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let later = Utc::now() + chrono::Duration::minutes(6);

    let mut other_instance = test.pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(reconcile::TICK_LOCK_KEY)
        .execute(&mut *other_instance)
        .await
        .unwrap();
    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert!(outcome.skipped, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert!(test.livekit.calls("ListRooms").is_empty());

    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(reconcile::TICK_LOCK_KEY)
        .execute(&mut *other_instance)
        .await
        .unwrap();
    drop(other_instance);
    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert_eq!(outcome.closed_missed, 1, "{outcome:?}");
    assert_eq!(
        outcome,
        ReconcileOutcome {
            closed_missed: 1,
            ..ReconcileOutcome::default()
        }
    );
}

#[tokio::test]
async fn a_failed_disconnect_keeps_the_rest_of_the_call_going_and_still_tells_the_participants() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-failed-removal").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let (status, joined) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 2).await;
    // Both joined without a webhook, then the cabinet closed: both lose the
    // call, but LiveKit refuses to disconnect the manager.
    test.livekit.set_room(
        &room,
        &[
            (case.manager, "PA_failmanager"),
            (case.portal, "PA_failportal"),
        ],
    );
    sqlx::query("INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)")
        .bind(case.patient)
        .bind(test.admin_id)
        .execute(&test.pool)
        .await
        .unwrap();
    test.livekit.refuse_removal_of(case.manager);
    let updates_before = events_of(
        &call_events(&test.pool, call_id).await,
        "video_call.updated",
    )
    .len();

    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.presence_added, 2, "{outcome:?}");
    assert_eq!(outcome.participants_removed, 1, "{outcome:?}");
    assert_eq!(outcome.failed_calls, 1, "{outcome:?}");
    assert!(
        open_sessions(&test.pool, call_id, case.portal)
            .await
            .is_empty()
    );
    // Not disconnected, so not marked as gone: the next tick tries again.
    assert_eq!(
        open_sessions(&test.pool, call_id, case.manager).await,
        vec!["PA_failmanager".to_string()]
    );
    let audits = removal_audits(&test.pool, call_id).await;
    assert_eq!(audits.len(), 1, "{audits:?}");
    assert_eq!(audits[0].1["user_id"], json!(case.portal));
    let updates_after = events_of(
        &call_events(&test.pool, call_id).await,
        "video_call.updated",
    )
    .len();
    assert_eq!(updates_after, updates_before + 1);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
}

async fn staff_joined_at(pool: &PgPool, call_id: Uuid) -> DateTime<Utc> {
    sqlx::query_scalar("SELECT staff_joined_at FROM video_calls WHERE id = $1")
        .bind(call_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_presence_row_closed_by_mistake_is_reopened_when_livekit_still_lists_the_session() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-reopen").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    // GMED closed the manager's connection although LiveKit still has it
    // (both are still listed in the room).
    let closed_at = Utc::now();
    lifecycle::record_leave(
        &test.state,
        call_id,
        case.manager,
        Some("PA_manager"),
        closed_at,
    )
    .await
    .unwrap();
    assert!(
        open_sessions(&test.pool, call_id, case.manager)
            .await
            .is_empty()
    );

    // Long past the staff grace: without the reopen this tick would close
    // the call as `staff_left`.
    let outcome =
        reconcile::reconcile_open_calls(&test.state, closed_at + chrono::Duration::seconds(90))
            .await;
    assert_eq!(outcome.presence_reopened, 1, "{outcome:?}");
    assert_eq!(outcome.closed_staff_left, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert_eq!(
        open_sessions(&test.pool, call_id, case.manager).await,
        vec!["PA_manager".to_string()]
    );
    assert_eq!(presence(&test.pool, call_id).await.len(), 2);
    let view = view_of(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(participant_state(&view, case.manager), "present");

    let outcome =
        reconcile::reconcile_open_calls(&test.state, closed_at + chrono::Duration::seconds(150))
            .await;
    assert!(!outcome.changed(), "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
}

#[tokio::test]
async fn a_call_whose_staff_never_connected_is_closed_after_two_minutes() {
    let Some(test) = video_test().await else {
        return;
    };
    // A call whose staff member did connect: untouched.
    let healthy = patient_case(&test, "video-staff-entered").await;
    let (healthy_id, _) = connected_call(&test, &healthy).await;
    // The manager took a token and never connected; the patient waits alone.
    let case = patient_case(&test, "video-staff-never").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let (status, joined) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    test.livekit
        .set_room(&room, &[(case.portal, "PA_waitingalone")]);
    let started = staff_joined_at(&test.pool, call_id).await;

    let outcome =
        reconcile::reconcile_open_calls(&test.state, started + chrono::Duration::seconds(119))
            .await;
    assert_eq!(outcome.closed_missed, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert_eq!(
        open_sessions(&test.pool, call_id, case.portal).await,
        vec!["PA_waitingalone".to_string()]
    );

    let outcome =
        reconcile::reconcile_open_calls(&test.state, started + chrono::Duration::seconds(120))
            .await;
    assert_eq!(outcome.closed_missed, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    // Deleting the room disconnects the patient.
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .contains(&json!({ "room": room }))
    );
    assert!(!test.livekit.rooms().contains(&room));
    let view = view_of(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(view["state"], "ended");
    assert_eq!(end_state(&test.pool, healthy_id).await, (false, None));
    assert_eq!(
        open_sessions(&test.pool, healthy_id, healthy.manager).await,
        vec!["PA_manager".to_string()]
    );
}

#[tokio::test]
async fn an_unanswered_ring_is_closed_as_missed_after_two_minutes() {
    let Some(test) = video_test().await else {
        return;
    };
    // The manager is in and rings; the patient never answers.
    let case = patient_case(&test, "video-no-answer").await;
    let (call_id, room) = rung_call(&test, &case).await;
    let started = staff_joined_at(&test.pool, call_id).await;
    assert!(
        lifecycle::record_join(
            &test.state,
            call_id,
            case.manager,
            "PA_ringing0001",
            started
        )
        .await
        .unwrap()
    );
    test.livekit
        .set_room(&room, &[(case.manager, "PA_ringing0001")]);
    let notices = call_notices(&test.pool, call_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].kind, "video_call_invite");

    let outcome =
        reconcile::reconcile_open_calls(&test.state, started + chrono::Duration::seconds(119))
            .await;
    assert_eq!(outcome.closed_missed, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    let outcome =
        reconcile::reconcile_open_calls(&test.state, started + chrono::Duration::seconds(120))
            .await;
    assert_eq!(outcome.closed_missed, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    // The normal close: the room is deleted, the caller's browser is told,
    // the invitation becomes a missed notice.
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .contains(&json!({ "room": room }))
    );
    let events = call_events(&test.pool, call_id).await;
    let ended = events_of(&events, "video_call.ended");
    assert_eq!(ended.len(), 1, "{events:?}");
    assert_eq!(ended[0].targets, users(&[case.manager, case.portal]));
    let notices = call_notices(&test.pool, call_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].user_id, case.portal);
    assert_eq!(notices[0].kind, "video_call_missed");

    // While LiveKit is down nobody repairs the presence rows (a second
    // person may be talking with a lost webhook): the ring stays open and
    // closes in the first tick that could ask LiveKit.
    let other = patient_case(&test, "video-no-answer-outage").await;
    let (other_id, other_room) = rung_call(&test, &other).await;
    let other_started = staff_joined_at(&test.pool, other_id).await;
    lifecycle::record_join(
        &test.state,
        other_id,
        other.manager,
        "PA_ringing0002",
        other_started,
    )
    .await
    .unwrap();
    test.livekit
        .set_room(&other_room, &[(other.manager, "PA_ringing0002")]);
    test.livekit.set_down(true);
    let later = other_started + chrono::Duration::minutes(3);
    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert_eq!(
        outcome,
        ReconcileOutcome {
            livekit_unreachable: true,
            ..ReconcileOutcome::default()
        }
    );
    assert_eq!(end_state(&test.pool, other_id).await, (false, None));
    test.livekit.set_down(false);
    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert!(!outcome.livekit_unreachable, "{outcome:?}");
    assert_eq!(outcome.closed_missed, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, other_id).await,
        (true, Some("missed".to_string()))
    );
}

#[tokio::test]
async fn a_ring_that_was_answered_is_not_closed_by_the_no_answer_rule() {
    let Some(test) = video_test().await else {
        return;
    };
    // Both are in the call.
    let talking = patient_case(&test, "video-answered").await;
    let (talking_id, _) = connected_call(&test, &talking).await;
    let talking_started = staff_joined_at(&test.pool, talking_id).await;
    // The patient answered and left again; the manager is still in.
    let left = patient_case(&test, "video-answered-left").await;
    let (left_id, left_room) = connected_call(&test, &left).await;
    let left_started = staff_joined_at(&test.pool, left_id).await;
    lifecycle::record_leave(
        &test.state,
        left_id,
        left.portal,
        Some("PA_portal"),
        Utc::now(),
    )
    .await
    .unwrap();
    test.livekit
        .set_room(&left_room, &[(left.manager, "PA_manager")]);

    let now = talking_started.max(left_started) + chrono::Duration::minutes(3);
    let outcome = reconcile::reconcile_open_calls(&test.state, now).await;
    assert_eq!(outcome.closed_missed, 0, "{outcome:?}");
    assert!(!outcome.changed(), "{outcome:?}");
    assert_eq!(end_state(&test.pool, talking_id).await, (false, None));
    assert_eq!(end_state(&test.pool, left_id).await, (false, None));

    // Nor while LiveKit is down.
    test.livekit.set_down(true);
    let outcome = reconcile::reconcile_open_calls(&test.state, now).await;
    assert!(outcome.livekit_unreachable, "{outcome:?}");
    assert!(!outcome.changed(), "{outcome:?}");
    assert_eq!(end_state(&test.pool, talking_id).await, (false, None));
    assert_eq!(end_state(&test.pool, left_id).await, (false, None));
}

/// Makes every presence write of a session whose id starts with
/// `PA_unwritable` fail (this test's own database only).
async fn refuse_presence_writes_of_unwritable_sessions(pool: &PgPool) {
    sqlx::query(
        r#"CREATE FUNCTION test_refuse_unwritable_presence() RETURNS trigger AS $$
           BEGIN
               IF NEW.session_id LIKE 'PA_unwritable%' THEN
                   RAISE EXCEPTION 'synthetic presence write failure';
               END IF;
               RETURN NEW;
           END;
           $$ LANGUAGE plpgsql"#,
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER test_refuse_unwritable_presence
         BEFORE INSERT OR UPDATE ON video_call_presence
         FOR EACH ROW EXECUTE FUNCTION test_refuse_unwritable_presence()",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_connected_staff_member_keeps_the_call_open_when_the_presence_write_fails() {
    let Some(test) = video_test().await else {
        return;
    };
    refuse_presence_writes_of_unwritable_sessions(&test.pool).await;

    // (6) The manager left, came back on a new connection whose join
    // webhook was lost, and the presence write of that connection fails.
    let returned = patient_case(&test, "video-unwritable-back").await;
    let (returned_id, returned_room) = connected_call(&test, &returned).await;
    let left_at = Utc::now();
    lifecycle::record_leave(
        &test.state,
        returned_id,
        returned.manager,
        Some("PA_manager"),
        left_at,
    )
    .await
    .unwrap();
    test.livekit.set_room(
        &returned_room,
        &[
            (returned.manager, "PA_unwritable_back"),
            (returned.portal, "PA_portal"),
        ],
    );

    // (4a) and the no-answer rule: the manager and the patient are both
    // connected, but the presence write of the manager's connection fails:
    // the database says staff never entered and only one person ever did.
    let fresh = patient_case(&test, "video-unwritable-first").await;
    let (fresh_id, fresh_room) = rung_call(&test, &fresh).await;
    test.livekit.set_room(
        &fresh_room,
        &[
            (fresh.manager, "PA_unwritable_first"),
            (fresh.portal, "PA_freshportal"),
        ],
    );
    let started = staff_joined_at(&test.pool, fresh_id).await;

    let now = started.max(left_at) + chrono::Duration::seconds(150);
    let outcome = reconcile::reconcile_open_calls(&test.state, now).await;
    assert_eq!(outcome.closed_missed, 0, "{outcome:?}");
    assert_eq!(outcome.closed_staff_left, 0, "{outcome:?}");
    assert_eq!(outcome.failed_calls, 2, "{outcome:?}");
    assert_eq!(end_state(&test.pool, returned_id).await, (false, None));
    assert_eq!(end_state(&test.pool, fresh_id).await, (false, None));
    assert_eq!(
        presence(&test.pool, fresh_id).await,
        vec![(fresh.portal, "PA_freshportal".to_string(), true)]
    );

    // Once LiveKit no longer lists the manager, the staff rules apply again.
    test.livekit.set_room(&fresh_room, &[]);
    let outcome = reconcile::reconcile_open_calls(&test.state, now).await;
    assert!(end_state(&test.pool, fresh_id).await.0, "{outcome:?}");
}

#[tokio::test]
async fn a_participant_with_an_unreadable_role_is_not_taken_for_a_stranger() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-odd-role").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    // The role check is a constraint of the table; lift it for this
    // synthetic row only (this test's own database).
    let constraints: Vec<String> = sqlx::query_scalar(
        "SELECT conname::text FROM pg_constraint
         WHERE conrelid = 'users'::regclass AND contype = 'c'
           AND pg_get_constraintdef(oid) ILIKE '%role%'",
    )
    .fetch_all(&test.pool)
    .await
    .unwrap();
    for constraint in constraints {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE users DROP CONSTRAINT \"{constraint}\""
        )))
        .execute(&test.pool)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE users SET role = 'retired_role' WHERE id = $1")
        .bind(case.portal)
        .execute(&test.pool)
        .await
        .unwrap();

    // Security hardening (fail-closed): a participant whose stored role is unknown/unreadable
    // is actively removed from the room (counted as participant removal, not stranger) and presence closed.
    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.strangers_removed, 0, "{outcome:?}");
    assert_eq!(outcome.participants_removed, 2, "{outcome:?}");
    assert!(
        removed_identities(&test.livekit).contains(&case.portal),
        "{outcome:?}"
    );
    assert!(
        open_sessions(&test.pool, call_id, case.portal)
            .await
            .is_empty()
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
}

#[tokio::test]
async fn a_webhook_event_whose_handling_failed_is_handled_on_livekits_retry() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-hook-retry").await;
    let (call_id, room) = rung_call(&test, &case).await;
    refuse_presence_writes_of_unwritable_sessions(&test.pool).await;
    let joined = participant_event(
        "participant_joined",
        &room,
        &case.manager.to_string(),
        "PA_unwritable_retry",
        Utc::now(),
    );
    assert_eq!(
        send_webhook(&test.app, &joined).await,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(presence(&test.pool, call_id).await.is_empty());

    sqlx::query("DROP TRIGGER test_refuse_unwritable_presence ON video_call_presence")
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(send_webhook(&test.app, &joined).await, StatusCode::OK);
    assert_eq!(
        presence(&test.pool, call_id).await,
        vec![(case.manager, "PA_unwritable_retry".to_string(), true)]
    );

    // Handled once, the same event is ignored: it would write the row again.
    sqlx::query("DELETE FROM video_call_presence WHERE call_id = $1")
        .bind(call_id)
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(send_webhook(&test.app, &joined).await, StatusCode::OK);
    assert!(presence(&test.pool, call_id).await.is_empty());
}
