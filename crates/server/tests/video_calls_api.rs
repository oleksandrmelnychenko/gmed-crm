//! Video calls (owner 2026-12-13, docs/superpowers/specs/2026-12-13-video-calls-design.md):
//! the feature stays off until all three `GMED_LIVEKIT_*` values are set.

use crate::support;

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use axum::{Extension, Router};
use secrecy::SecretString;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
use gmed_server::config::VideoConfig;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

fn synthetic_video_config() -> VideoConfig {
    VideoConfig {
        livekit_url: "http://127.0.0.1:9".into(),
        api_key: "test-key".into(),
        api_secret: SecretString::from(
            "fake-livekit-secret-for-integration-tests-0000".to_string(),
        ),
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
