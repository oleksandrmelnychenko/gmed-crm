//! Integration tests for video call maximum-privacy hardening (E2EE keys,
//! explicit LiveKit room creation, per-session-family revocation, webhook IP &
//! replay defense, open-call cap) and consented AES-256-GCM recordings + full
//! `/video-calls` CRUD & GDPR Art. 17 cleanup.

use std::path::PathBuf;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::Utc;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
use gmed_server::video::reconcile;

use crate::video_calls_api::{
    VideoTest, api_request, audit_count, call_api, call_id_of, connected_call, join, patient_case,
    removed_identities, room_name, seed_patient_assignment, seed_user, sign_in, unique_tag,
    video_test,
};

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const LIVEKIT_KEY: &str = "test-key";
const LIVEKIT_SECRET: &str = "fake-livekit-secret-for-integration-tests-0000";

async fn sign_in_with_family(pool: &sqlx::PgPool, user_id: Uuid, role: &str) -> (Uuid, String) {
    let family: Uuid =
        sqlx::query_scalar("INSERT INTO token_families (user_id) VALUES ($1) RETURNING id")
            .bind(user_id)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO refresh_tokens (family_id, token_hash, expires_at)
         VALUES ($1, $2, now() + interval '1 hour')",
    )
    .bind(family)
    .bind(format!("video-privacy-test-{}", Uuid::new_v4().simple()))
    .execute(pool)
    .await
    .unwrap();
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, family).unwrap();
    (family, format!("Bearer {token}"))
}

fn sign_webhook_header(body: &[u8]) -> String {
    let sha = STANDARD.encode(Sha256::digest(body));
    let now = Utc::now().timestamp();
    let claims = json!({
        "iss": LIVEKIT_KEY,
        "nbf": now - 5,
        "exp": now + 60,
        "sha256": sha,
    });
    let key = EncodingKey::from_secret(LIVEKIT_SECRET.as_bytes()).unwrap();
    let jwt = jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &key).unwrap();
    format!("Bearer {jwt}")
}

fn synthetic_webm_bytes() -> Vec<u8> {
    // EBML header magic (0x1A 0x45 0xDF 0xA3) + synthetic payload
    let mut data = vec![0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81, 0x01];
    data.extend_from_slice(b"gmed-synthetic-encrypted-recording-payload-0123456789abcdef");
    data
}

fn build_recording_multipart(
    boundary: &str,
    filename: &str,
    content_type: &str,
    payload: &[u8],
    duration_seconds: u32,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"duration_seconds\"\r\n\r\n{duration_seconds}\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(payload);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

async fn upload_recording(
    test: &VideoTest,
    call_id: Uuid,
    bearer: &str,
    filename: &str,
    content_type: &str,
    payload: &[u8],
    duration_seconds: u32,
) -> (StatusCode, Value) {
    let boundary = "----GmedRecTestBoundary987654";
    let body =
        build_recording_multipart(boundary, filename, content_type, payload, duration_seconds);
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/video-calls/{call_id}/recordings"))
        .header(header::AUTHORIZATION, bearer)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = test.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

#[tokio::test]
async fn join_creates_room_issues_e2ee_key_and_revokes_only_bound_session_family() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "e2ee-family").await;
    let (family_a, bearer_a) =
        sign_in_with_family(&test.pool, case.manager, "patient_manager").await;
    let (_family_b, _bearer_b) =
        sign_in_with_family(&test.pool, case.manager, "patient_manager").await;

    let (status, created) = call_api(
        &test.app,
        "POST",
        "",
        &bearer_a,
        Some(json!({ "user_ids": [case.portal], "patient_id": case.patient })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);

    // Manager joins using session family A
    let (status, joined_mgr) = join(&test.app, &bearer_a, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined_mgr}");
    let key_mgr = joined_mgr["e2ee_key"]
        .as_str()
        .expect("e2ee_key must be returned on join");
    let raw_key = STANDARD.decode(key_mgr).expect("base64 e2ee key");
    assert_eq!(raw_key.len(), 32, "E2EE key must be 256-bit");

    // LiveKit received explicit CreateRoom with max_participants = 6
    let room = room_name(&test.pool, call_id).await;
    let create_calls = test.livekit.calls("CreateRoom");
    assert!(
        create_calls
            .iter()
            .any(|c| c["name"] == room && c["max_participants"] == 6),
        "expected CreateRoom({room}, max=6), got {create_calls:?}"
    );

    // Patient joins and receives the exact same E2EE key
    let (status, joined_pt) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined_pt}");
    assert_eq!(joined_pt["e2ee_key"].as_str(), Some(key_mgr));

    // Verify encrypted E2EE key in DB and bound session_family_id on manager participant
    let (ct, bound_family): (Option<Vec<u8>>, Option<Uuid>) = sqlx::query_as(
        "SELECT c.e2ee_key_ciphertext, p.session_family_id
         FROM video_calls c
         JOIN video_call_participants p ON p.call_id = c.id AND p.user_id = $2
         WHERE c.id = $1",
    )
    .bind(call_id)
    .bind(case.manager)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    let ct = ct.expect("encrypted e2ee key stored");
    assert_ne!(ct, raw_key, "e2ee key must be encrypted at rest");
    assert_eq!(bound_family, Some(family_a));

    // Simulate both users live in LiveKit, then revoke ONLY session family A while family B stays active
    test.livekit
        .set_room(&room, &[(case.manager, "PA_mgr"), (case.portal, "PA_pt")]);
    sqlx::query(
        "INSERT INTO video_call_presence (call_id, user_id, session_id, joined_at)
         VALUES ($1, $2, 'PA_mgr', now()), ($1, $3, 'PA_pt', now())",
    )
    .bind(call_id)
    .bind(case.manager)
    .bind(case.portal)
    .execute(&test.pool)
    .await
    .unwrap();

    sqlx::query("UPDATE token_families SET is_revoked = true WHERE id = $1")
        .bind(family_a)
        .execute(&test.pool)
        .await
        .unwrap();

    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.participants_removed, 1, "{outcome:?}");
    assert!(
        removed_identities(&test.livekit).contains(&case.manager),
        "revoking bound family A must kick manager even while family B is active"
    );
}

#[tokio::test]
async fn webhook_rejects_external_forwarded_ip_and_deduplicates_replayed_events() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "webhook-defense").await;
    let (status, created) = call_api(
        &test.app,
        "POST",
        "",
        &case.manager_bearer,
        Some(json!({ "user_ids": [case.portal], "patient_id": case.patient })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let room = room_name(&test.pool, call_id).await;

    let payload = serde_json::to_vec(&json!({
        "id": "EV_replay_defense_001",
        "event": "participant_joined",
        "createdAt": Utc::now().timestamp(),
        "room": { "name": room },
        "participant": { "sid": "PA_replay_1", "identity": case.manager.to_string() }
    }))
    .unwrap();
    let auth = sign_webhook_header(&payload);

    // External client IP via X-Forwarded-For must be refused with 404
    let ext_req = Request::builder()
        .method("POST")
        .uri("/api/v1/public/livekit/webhook")
        .header(header::AUTHORIZATION, &auth)
        .header("x-forwarded-for", "203.0.113.42")
        .body(Body::from(payload.clone()))
        .unwrap();
    let ext_resp = test.app.clone().oneshot(ext_req).await.unwrap();
    assert_eq!(ext_resp.status(), StatusCode::NOT_FOUND);

    // Internal request succeeds and creates presence
    let ok_req = Request::builder()
        .method("POST")
        .uri("/api/v1/public/livekit/webhook")
        .header(header::AUTHORIZATION, &auth)
        .body(Body::from(payload.clone()))
        .unwrap();
    let ok_resp = test.app.clone().oneshot(ok_req).await.unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);

    // Delete the presence row manually and replay the exact same event ID:
    // the replay cache must drop it cleanly without re-inserting presence.
    sqlx::query("DELETE FROM video_call_presence WHERE call_id = $1")
        .bind(call_id)
        .execute(&test.pool)
        .await
        .unwrap();

    let replay_req = Request::builder()
        .method("POST")
        .uri("/api/v1/public/livekit/webhook")
        .header(header::AUTHORIZATION, &auth)
        .body(Body::from(payload))
        .unwrap();
    let replay_resp = test.app.clone().oneshot(replay_req).await.unwrap();
    assert_eq!(replay_resp.status(), StatusCode::OK);

    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM video_call_presence WHERE call_id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(count, 0, "replayed webhook event.id must be ignored");
}

#[tokio::test]
async fn open_call_cap_rejects_eleventh_concurrent_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("call-cap");
    let caller = seed_user(&test.pool, &format!("{tag}-caller"), "patient_manager").await;
    let caller_bearer = sign_in(&test.pool, caller, "patient_manager").await;

    for i in 0..10 {
        let peer = seed_user(&test.pool, &format!("{tag}-p{i}"), "interpreter").await;
        let (status, body) = call_api(
            &test.app,
            "POST",
            "",
            &caller_bearer,
            Some(json!({ "user_ids": [peer] })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "call {i}: {body}");
    }

    let extra_peer = seed_user(&test.pool, &format!("{tag}-extra"), "interpreter").await;
    let (status, body) = call_api(
        &test.app,
        "POST",
        "",
        &caller_bearer,
        Some(json!({ "user_ids": [extra_peer] })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["code"], "video_call_too_many_open_calls", "{body}");
}

#[tokio::test]
async fn a_withdrawal_during_upload_prevents_the_recording_commit() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "rec-withdraw").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let (status, request) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/recording/request"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{request}");
    let version = request["recording"]["requested_at"].as_str().unwrap();
    let consent_path = format!("/{call_id}/recording/consent?requested_at={version}");
    let (status, granted) = call_api(
        &test.app,
        "POST",
        &consent_path,
        &case.portal_bearer,
        Some(json!({ "consent": "granted" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{granted}");
    assert_eq!(granted["recording"]["all_present_consented"], true);

    // The body is polled after the initial request check. Withdraw through the
    // API before delivering its first bytes, without relying on a timed sleep.
    let app = test.app.clone();
    let bearer = case.portal_bearer.clone();
    let boundary = "GmedRecordingRace";
    let media = futures_util::stream::once(async move {
        let (status, declined) = call_api(
            &app,
            "POST",
            &consent_path,
            &bearer,
            Some(json!({ "consent": "declined" })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{declined}");
        let bytes = build_recording_multipart(
            boundary,
            "synthetic.webm",
            "video/webm",
            &synthetic_webm_bytes(),
            2,
        );
        Ok::<_, std::io::Error>(bytes)
    });
    let upload = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/video-calls/{call_id}/recordings?requested_at={version}"
        ))
        .header(header::AUTHORIZATION, &case.manager_bearer)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from_stream(media))
        .unwrap();
    let response = test.app.clone().oneshot(upload).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM video_call_recordings WHERE call_id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
}

/// The manager's upload of `payload` with the people the recorder paused for.
async fn upload_paused_for(
    test: &VideoTest,
    call_id: Uuid,
    bearer: &str,
    payload: &[u8],
    paused_for: Value,
) -> (StatusCode, Value) {
    let boundary = "----GmedRecPausedBoundary";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"paused_for\"\r\n\r\n{paused_for}\r\n"
    )
    .into_bytes();
    body.extend(build_recording_multipart(
        boundary,
        "call.webm",
        "video/webm",
        payload,
        7,
    ));
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/video-calls/{call_id}/recordings"))
        .header(header::AUTHORIZATION, bearer)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = test.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// A colleague invited to the call; `present` puts them into the room.
async fn seed_call_colleague(
    test: &VideoTest,
    call_id: Uuid,
    patient: Uuid,
    invited_by: Uuid,
    present: bool,
) -> (Uuid, String) {
    let tag = unique_tag("rec-colleague");
    let user = seed_user(&test.pool, &tag, "patient_manager").await;
    seed_patient_assignment(&test.pool, patient, user, test.admin_id).await;
    sqlx::query(
        "INSERT INTO video_call_participants (call_id, user_id, invited_by)
         VALUES ($1, $2, $3)",
    )
    .bind(call_id)
    .bind(user)
    .bind(invited_by)
    .execute(&test.pool)
    .await
    .unwrap();
    if present {
        sqlx::query(
            "INSERT INTO video_call_presence (call_id, user_id, session_id, joined_at)
             VALUES ($1, $2, $3, now())",
        )
        .bind(call_id)
        .bind(user)
        .bind(format!("PA_{}", user.simple()))
        .execute(&test.pool)
        .await
        .unwrap();
    }
    (user, sign_in(&test.pool, user, "patient_manager").await)
}

async fn request_and_grant_recording(
    test: &VideoTest,
    call_id: Uuid,
    requester: &str,
    others: &[&str],
) {
    let path = format!("/{call_id}/recording/request");
    let (status, body) = call_api(&test.app, "POST", &path, requester, None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let path = format!("/{call_id}/recording/consent");
    for bearer in others {
        let granted = Some(json!({ "consent": "granted" }));
        let (status, body) = call_api(&test.app, "POST", &path, bearer, granted, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

#[tokio::test]
async fn a_newcomer_without_an_answer_is_saved_as_paused_not_as_consenting() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "rec-paused").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let manager = case.manager_bearer.as_str();
    request_and_grant_recording(&test, call_id, manager, &[&case.portal_bearer]).await;
    let (newcomer, _) = seed_call_colleague(&test, call_id, case.patient, case.manager, true).await;
    let webm = synthetic_webm_bytes();

    // Not named, or a list that is no list: refused.
    let (status, body) = upload_paused_for(&test, call_id, manager, &webm, json!([])).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = upload_paused_for(&test, call_id, manager, &webm, json!("all")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let listed = json!([newcomer]);
    let (status, saved) = upload_paused_for(&test, call_id, manager, &webm, listed.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    assert_eq!(saved["consent_count"], 2, "{saved}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT consent_snapshot FROM video_call_recordings WHERE call_id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    let entry = snapshot
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["user_id"] == json!(newcomer))
        .unwrap_or_else(|| panic!("newcomer in {snapshot}"));
    assert_eq!(entry["paused"], true);
    assert!(entry["consented_at"].is_null(), "{entry}");

    // The same bytes once more (the first answer got lost) stay one recording.
    let (status, again) = upload_paused_for(&test, call_id, manager, &webm, listed.clone()).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], saved["id"]);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM video_call_recordings WHERE call_id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(count, 1);

    // A refusal is never overridden by the list.
    sqlx::query(
        "UPDATE video_call_participants SET recording_consent = 'declined',
                recording_consent_at = now()
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(newcomer)
    .execute(&test.pool)
    .await
    .unwrap();
    let mut other = webm.clone();
    other.push(0);
    let (status, body) = upload_paused_for(&test, call_id, manager, &other, listed).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // Up to an hour after the call the file is still accepted, then not.
    sqlx::query(
        "UPDATE video_call_participants SET recording_consent = 'granted'
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(newcomer)
    .execute(&test.pool)
    .await
    .unwrap();
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/end"),
        manager,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for (minutes, expected) in [(70, StatusCode::CONFLICT), (50, StatusCode::CREATED)] {
        sqlx::query(
            "UPDATE video_calls SET ended_at = now() - make_interval(mins => $2) WHERE id = $1",
        )
        .bind(call_id)
        .bind(minutes)
        .execute(&test.pool)
        .await
        .unwrap();
        let (status, body) = upload_paused_for(&test, call_id, manager, &other, json!([])).await;
        assert_eq!(status, expected, "{minutes}: {body}");
    }
}

#[tokio::test]
async fn only_the_requester_stops_a_recording_while_in_the_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "rec-stop").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let (_, present) = seed_call_colleague(&test, call_id, case.patient, case.manager, true).await;
    let (_, absent) = seed_call_colleague(&test, call_id, case.patient, case.manager, false).await;
    let request = format!("/{call_id}/recording/request");
    let cancel = format!("/{call_id}/recording/cancel");
    let (status, started) = call_api(
        &test.app,
        "POST",
        &request,
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");

    for path in [&request, &cancel] {
        let (status, body) = call_api(&test.app, "POST", path, &present, None, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path}: {body}");
        assert_eq!(body["code"], "video_call_recording_by_other", "{body}");
    }
    let requester: Option<Uuid> =
        sqlx::query_scalar("SELECT recording_requested_by FROM video_calls WHERE id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(requester, Some(case.manager));

    // The requester is gone: a colleague in the call may stop it, one outside not.
    sqlx::query(
        "UPDATE video_call_presence SET left_at = now() WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(case.manager)
    .execute(&test.pool)
    .await
    .unwrap();
    let (status, body) = call_api(&test.app, "POST", &cancel, &absent, None, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = call_api(&test.app, "POST", &cancel, &present, None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["recording"]["requested_by"].is_null(), "{body}");
}

#[tokio::test]
async fn a_pending_file_survives_a_colleagues_stop_but_not_a_withdrawal() {
    let Some(test) = video_test().await else {
        return;
    };
    // Stopped, or replaced by the colleague's own request; then maybe withdrawn.
    for (action, withdraw) in [
        ("cancel", false),
        ("request", false),
        ("cancel", true),
        ("request", true),
    ] {
        let case = patient_case(&test, "rec-kept").await;
        let (call_id, _room) = connected_call(&test, &case).await;
        let (colleague_id, colleague) =
            seed_call_colleague(&test, call_id, case.patient, case.manager, true).await;
        let manager = case.manager_bearer.as_str();
        request_and_grant_recording(&test, call_id, manager, &[&case.portal_bearer, &colleague])
            .await;
        let requested_at: chrono::DateTime<Utc> =
            sqlx::query_scalar("SELECT recording_requested_at FROM video_calls WHERE id = $1")
                .bind(call_id)
                .fetch_one(&test.pool)
                .await
                .unwrap();
        let version = requested_at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
        sqlx::query(
            "UPDATE video_call_presence SET left_at = now() WHERE call_id = $1 AND user_id = $2",
        )
        .bind(call_id)
        .bind(case.manager)
        .execute(&test.pool)
        .await
        .unwrap();
        let path = format!("/{call_id}/recording/{action}");
        let (status, body) = call_api(&test.app, "POST", &path, &colleague, None, None).await;
        assert_eq!(status, StatusCode::OK, "{action}: {body}");
        if withdraw {
            // The running request when there is one, else the ended one by its time.
            let path = if action == "cancel" {
                format!("/{call_id}/recording/consent?requested_at={version}")
            } else {
                format!("/{call_id}/recording/consent")
            };
            let declined = Some(json!({ "consent": "declined" }));
            let (status, body) = call_api(
                &test.app,
                "POST",
                &path,
                &case.portal_bearer,
                declined,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{action}: {body}");
        }

        let boundary = "GmedKeptRequest";
        let upload = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/video-calls/{call_id}/recordings?requested_at={version}"
            ))
            .header(header::AUTHORIZATION, manager)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(build_recording_multipart(
                boundary,
                "call.webm",
                "video/webm",
                &synthetic_webm_bytes(),
                5,
            )))
            .unwrap();
        let status = test.app.clone().oneshot(upload).await.unwrap().status();
        let snapshot: Option<Value> = sqlx::query_scalar(
            "SELECT consent_snapshot FROM video_call_recordings WHERE call_id = $1",
        )
        .bind(call_id)
        .fetch_optional(&test.pool)
        .await
        .unwrap();
        if withdraw {
            assert_eq!(status, StatusCode::FORBIDDEN, "{action}");
            assert!(snapshot.is_none(), "{action}");
            continue;
        }
        assert_eq!(status, StatusCode::CREATED, "{action}");
        // The consents of the ended request, not what the colleague's stop or request left.
        let snapshot = snapshot.unwrap();
        let entries = snapshot.as_array().unwrap();
        assert_eq!(entries.len(), 3, "{snapshot}");
        for person in [case.manager, case.portal, colleague_id] {
            let entry = entries
                .iter()
                .find(|entry| entry["user_id"] == json!(person))
                .unwrap_or_else(|| panic!("{person} in {snapshot}"));
            assert!(entry["consented_at"].is_string(), "{entry}");
        }
    }
}

#[tokio::test]
async fn invited_staff_who_never_joined_cannot_open_or_delete_a_recording() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "rec-absent").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let manager = case.manager_bearer.as_str();
    request_and_grant_recording(&test, call_id, manager, &[&case.portal_bearer]).await;
    let (status, saved) =
        upload_paused_for(&test, call_id, manager, &synthetic_webm_bytes(), json!([])).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    let recording = format!("/{call_id}/recordings/{}", saved["id"].as_str().unwrap());
    let (absent_id, absent) =
        seed_call_colleague(&test, call_id, case.patient, case.manager, false).await;
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/end"),
        manager,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let details = format!("/{call_id}/details");
    let (status, seen) = call_api(&test.app, "GET", &details, &absent, None, None).await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    assert_eq!(seen["recordings"], json!([]));
    assert_eq!(seen["can_delete"], false);
    let stream = format!("{recording}/stream");
    let call = format!("/{call_id}");
    // Also as the initiator: the others' recording does not go with the call.
    for initiator in [case.manager, absent_id] {
        sqlx::query("UPDATE video_calls SET created_by = $2 WHERE id = $1")
            .bind(call_id)
            .bind(initiator)
            .execute(&test.pool)
            .await
            .unwrap();
        for (method, path) in [("GET", &stream), ("DELETE", &recording), ("DELETE", &call)] {
            let (status, body) = call_api(&test.app, method, path, &absent, None, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {body}");
        }
    }
    let (status, body) = call_api(&test.app, "DELETE", &recording, manager, None, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    // Without a recording the initiator may delete the call.
    let (status, body) = call_api(&test.app, "DELETE", &call, &absent, None, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

#[tokio::test]
async fn a_repeated_clinical_entry_is_written_once() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "clinical-repeat").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let path = format!("/{call_id}/clinical-entries");
    let id = Uuid::new_v4();
    let entry = json!({ "id": id, "target": "complaints", "text": "Husten" });
    for expected in [StatusCode::CREATED, StatusCode::OK] {
        let sent = Some(entry.clone());
        let (status, body) =
            call_api(&test.app, "POST", &path, &case.manager_bearer, sent, None).await;
        assert_eq!(status, expected, "{body}");
        assert_eq!(body["id"], json!(id));
    }
    let written: Vec<String> =
        sqlx::query_scalar("SELECT beschreibung FROM symptome WHERE patient_id = $1")
            .bind(case.patient)
            .fetch_all(&test.pool)
            .await
            .unwrap();
    assert_eq!(written, ["Husten"]);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log
         WHERE entity_id = $1 AND action = 'video_call_clinical_entry_added'",
    )
    .bind(case.patient)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // The id of an entry says nothing about another text or another person.
    let (_, colleague) =
        seed_call_colleague(&test, call_id, case.patient, case.manager, true).await;
    let changed = json!({ "id": id, "target": "complaints", "text": "Fieber" });
    for (bearer, sent) in [(&case.manager_bearer, changed), (&colleague, entry)] {
        let (status, body) = call_api(&test.app, "POST", &path, bearer, Some(sent), None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["code"], "video_call_clinical_entry_conflict");
    }
}

#[tokio::test]
async fn the_daily_sweep_removes_only_old_recording_files_without_a_row() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "rec-orphan").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let manager = case.manager_bearer.as_str();
    request_and_grant_recording(&test, call_id, manager, &[&case.portal_bearer]).await;
    let (status, saved) =
        upload_paused_for(&test, call_id, manager, &synthetic_webm_bytes(), json!([])).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");

    let dir = PathBuf::from("uploads/video-recordings");
    let known = dir.join(format!("{}.enc", saved["id"].as_str().unwrap()));
    let orphan = dir.join(format!("{}.enc", Uuid::new_v4()));
    let partial = dir.join(format!("{}.tmp", Uuid::new_v4()));
    let fresh = dir.join(format!("{}.enc", Uuid::new_v4()));
    let two_days_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 86_400);
    for path in [&orphan, &partial, &fresh] {
        std::fs::write(path, b"synthetic").unwrap();
    }
    for path in [&known, &orphan, &partial] {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(two_days_ago)
            .unwrap();
    }

    gmed_server::video::privacy::sweep_orphan_recordings(&test.pool, std::time::SystemTime::now())
        .await
        .unwrap();
    assert!(known.exists());
    assert!(fresh.exists());
    assert!(!orphan.exists());
    assert!(!partial.exists());
    std::fs::remove_file(&fresh).unwrap();
}

#[tokio::test]
async fn a_key_that_video_data_still_needs_is_not_reported_as_safe_to_retire() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "video-key").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let old_key_id: String =
        sqlx::query_scalar("SELECT e2ee_key_id FROM video_calls WHERE id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    let rotated = gmed_server::crypto::KeyRegistry::from_pairs(
        vec![
            (old_key_id.clone(), [0u8; 32]),
            ("video-new".to_string(), [7u8; 32]),
        ],
        "video-new".to_string(),
    )
    .unwrap();
    let report = gmed_server::routes::key_rotation::collect_key_distribution(&test.pool, &rotated)
        .await
        .unwrap();
    assert!(
        report["by_store"]["video_calls_media_keys"][&old_key_id].as_i64() >= Some(1),
        "{report}"
    );
    assert!(
        !report["safe_to_retire_keys"]
            .as_array()
            .unwrap()
            .contains(&json!(old_key_id)),
        "{report}"
    );
}

#[tokio::test]
async fn consented_encrypted_recording_upload_playback_range_and_delete() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "rec-flow").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let webm = synthetic_webm_bytes();

    // 1. Upload without unanimous consent must be refused (403)
    let (status, body) = upload_recording(
        &test,
        call_id,
        &case.manager_bearer,
        "call.webm",
        "video/webm",
        &webm,
        12,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(
        body["code"], "video_call_recording_consent_required",
        "{body}"
    );

    // 2. Staff requests recording; patient declines -> request cleared
    let (status, req_view) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/recording/request"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{req_view}");
    assert_eq!(req_view["recording"]["requested_by"], json!(case.manager));
    assert_eq!(req_view["recording"]["all_present_consented"], json!(false));

    let (status, dec_view) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/recording/consent"),
        &case.portal_bearer,
        Some(json!({ "consent": "declined" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dec_view}");
    assert!(dec_view["recording"]["requested_by"].is_null());

    // 3. Request again -> patient grants consent -> all_present_consented = true
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/recording/request"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, ok_view) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/recording/consent"),
        &case.portal_bearer,
        Some(json!({ "consent": "granted" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok_view}");
    assert_eq!(ok_view["recording"]["all_present_consented"], json!(true));

    // Old consent dialogs and delayed stop requests cannot change a newer request.
    for (action, payload) in [
        ("consent", Some(json!({ "consent": "declined" }))),
        ("cancel", None),
    ] {
        let path = format!("/{call_id}/recording/{action}?requested_at=2001-01-01T00%3A00%3A00Z");
        let (status, body) = call_api(
            &test.app,
            "POST",
            &path,
            &case.manager_bearer,
            payload,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }

    // 4. Invalid magic bytes rejected (422)
    let (status, bad_body) = upload_recording(
        &test,
        call_id,
        &case.manager_bearer,
        "fake.webm",
        "video/webm",
        b"not a real video container payload!!",
        5,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_body}");

    // 5. Valid WebM upload succeeds and is stored encrypted with GMEDENC2 on disk
    let (status, created_rec) = upload_recording(
        &test,
        call_id,
        &case.manager_bearer,
        "call.webm",
        "video/webm",
        &webm,
        42,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created_rec}");
    let rec_id = Uuid::parse_str(created_rec["id"].as_str().unwrap()).unwrap();
    assert_eq!(created_rec["duration_seconds"], 42);
    assert_eq!(created_rec["consent_count"], 2);

    let storage_key: String =
        sqlx::query_scalar("SELECT storage_key FROM video_call_recordings WHERE id = $1")
            .bind(rec_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    let blob_path = PathBuf::from("uploads/video-recordings").join(&storage_key);
    let on_disk = std::fs::read(&blob_path).expect("encrypted blob on disk");
    assert!(
        on_disk.starts_with(b"GMEDENC2"),
        "recording must be AES-256-GCM sealed with GMEDENC2 header"
    );
    assert!(
        !on_disk.windows(4).any(|w| w == [0x1A, 0x45, 0xDF, 0xA3]),
        "plaintext media bytes must never appear on disk"
    );

    // 6. Patient cannot stream staff recording (403)
    let pt_stream = Request::builder()
        .method("GET")
        .uri(format!(
            "/api/v1/video-calls/{call_id}/recordings/{rec_id}/stream"
        ))
        .header(header::AUTHORIZATION, &case.portal_bearer)
        .body(Body::empty())
        .unwrap();
    let pt_resp = test.app.clone().oneshot(pt_stream).await.unwrap();
    assert_eq!(pt_resp.status(), StatusCode::FORBIDDEN);

    // 7. Staff streams full recording (200) with inline & no-store headers
    let full_req = Request::builder()
        .method("GET")
        .uri(format!(
            "/api/v1/video-calls/{call_id}/recordings/{rec_id}/stream"
        ))
        .header(header::AUTHORIZATION, &case.manager_bearer)
        .body(Body::empty())
        .unwrap();
    let full_resp = test.app.clone().oneshot(full_req).await.unwrap();
    assert_eq!(full_resp.status(), StatusCode::OK);
    assert_eq!(
        full_resp
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .unwrap(),
        "inline"
    );
    assert_eq!(
        full_resp.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store, private"
    );
    let streamed = axum::body::to_bytes(full_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(streamed.as_ref(), webm.as_slice());

    // 8. HTTP Range request returns 206 Partial Content with exact slice
    let range_req = Request::builder()
        .method("GET")
        .uri(format!(
            "/api/v1/video-calls/{call_id}/recordings/{rec_id}/stream"
        ))
        .header(header::AUTHORIZATION, &case.manager_bearer)
        .header(header::RANGE, "bytes=0-15")
        .body(Body::empty())
        .unwrap();
    let range_resp = test.app.clone().oneshot(range_req).await.unwrap();
    assert_eq!(range_resp.status(), StatusCode::PARTIAL_CONTENT);
    let partial = axum::body::to_bytes(range_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(partial.as_ref(), &webm[0..=15]);

    let played_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log
         WHERE entity_type = 'video_call_recording' AND entity_id = $1 AND action = 'video_call_recording_played'",
    )
    .bind(rec_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(
        played_audits, 2,
        "both full playback and range playback must be durably audited"
    );

    // 9. Delete recording removes DB row, audits deletion, and wipes .enc file
    let (status, _) = call_api(
        &test.app,
        "DELETE",
        &format!("/{call_id}/recordings/{rec_id}"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        !blob_path.exists(),
        "encrypted blob must be deleted from disk"
    );
    let deleted_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log
         WHERE entity_type = 'video_call_recording' AND entity_id = $1 AND action = 'video_call_recording_deleted'",
    )
    .bind(rec_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(deleted_audits, 1);
}

#[tokio::test]
async fn video_call_crud_encrypted_notes_ceo_scope_delete_and_gdpr_erasure() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "crud-flow").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let ceo_id = seed_user(&test.pool, &unique_tag("crud-ceo"), "ceo").await;
    let ceo_bearer = sign_in(&test.pool, ceo_id, "ceo").await;

    // 1. PATCH title + notes encrypts them and audits only changed_fields (never plaintext!)
    let secret_title = "Критическая диагностика сердца";
    let secret_notes = "Пациент подтвердил приём препарата X, назначен контроль.";
    let (status, updated) = call_api(
        &test.app,
        "PATCH",
        &format!("/{call_id}"),
        &case.manager_bearer,
        Some(json!({ "title": secret_title, "notes": secret_notes })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["title"], secret_title);
    assert_eq!(updated["notes"], secret_notes);

    // Audit entry must not contain plaintext title or notes
    let audit_rows: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(new_value::text, '') || COALESCE(context::text, '')
         FROM audit_log WHERE entity_id = $1 AND action = 'video_call_updated'",
    )
    .bind(call_id)
    .fetch_all(&test.pool)
    .await
    .unwrap();
    assert_eq!(audit_rows.len(), 1);
    assert!(!audit_rows[0].contains(secret_title));
    assert!(!audit_rows[0].contains(secret_notes));

    // An edit that started from older notes is refused and writes nothing.
    let (status, body) = call_api(
        &test.app,
        "PATCH",
        &format!("/{call_id}"),
        &case.manager_bearer,
        Some(json!({ "notes": "Overwritten", "notes_base": "" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "video_call_notes_changed");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE entity_id = $1 AND action = 'video_call_updated'",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // From the current notes it is saved.
    let secret_notes = format!("{secret_notes}\nВторая строка");
    let (status, updated) = call_api(
        &test.app,
        "PATCH",
        &format!("/{call_id}"),
        &case.manager_bearer,
        Some(json!({ "notes": secret_notes, "notes_base": updated["notes"] })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["notes"], json!(secret_notes));

    // 2. GET /recent?scope=all: forbidden for non-CEO, allowed for CEO
    let (status, _) = call_api(
        &test.app,
        "GET",
        "/recent?scope=all",
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, ceo_recent) = call_api(
        &test.app,
        "GET",
        "/recent?scope=all&search=%D0%B4%D0%B8%D0%B0%D0%B3%D0%BD%D0%BE%D1%81%D1%82%D0%B8%D0%BA%D0%B0",
        &ceo_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ceo_recent}");
    let listed = ceo_recent["calls"].as_array().unwrap();
    assert!(
        listed
            .iter()
            .any(|c| c["id"] == json!(call_id) && c["has_notes"] == false),
        "CEO scope=all search should find the call by encrypted title: {listed:?}"
    );

    // Even staff with company-wide access have a separate notebook.
    let path = format!("/{call_id}/details");
    let (status, other) = call_api(&test.app, "GET", &path, &ceo_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(other["title"], secret_title);
    for field in ["notes", "notes_updated_at", "notes_updated_by_name"] {
        assert!(other[field].is_null(), "{field} leaked");
    }
    let (status, own) = call_api(
        &test.app,
        "PATCH",
        &path,
        &ceo_bearer,
        Some(json!({"notes": "CEO only", "notes_base": "", "user_id": case.manager})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert_eq!(own["notes"], "CEO only");
    let (status, mine) = call_api(&test.app, "GET", &path, &case.manager_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine["notes"], secret_notes);
    assert_eq!(mine["notes_updated_at"], updated["notes_updated_at"]);
    let (status, changed) = call_api(
        &test.app,
        "PATCH",
        &path,
        &ceo_bearer,
        Some(json!({"title": "Updated title"})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["notes"], "CEO only");
    assert_eq!(changed["notes_updated_at"], own["notes_updated_at"]);
    let (status, cleared) = call_api(
        &test.app,
        "PATCH",
        &path,
        &ceo_bearer,
        Some(json!({"notes": null, "notes_base": "CEO only"})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(cleared["notes"].is_null());
    assert!(cleared["notes_updated_at"].is_null());
    assert_eq!(cleared["title"], "Updated title");
    let (status, mine) = call_api(&test.app, "GET", &path, &case.manager_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine["notes"], secret_notes);
    assert_eq!(mine["title"], "Updated title");
    let (status, recent) = call_api(
        &test.app,
        "GET",
        "/recent",
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        recent["calls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == json!(call_id) && c["has_notes"] == true)
    );
    let (status, _) = call_api(&test.app, "GET", &path, &case.portal_bearer, None, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 3. DELETE on open call is refused (409)
    let (status, body) = call_api(
        &test.app,
        "DELETE",
        &format!("/{call_id}"),
        &ceo_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // End the call, then CEO deletes it (204)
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

    let (status, _) = call_api(
        &test.app,
        "DELETE",
        &format!("/{call_id}"),
        &ceo_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_deleted").await,
        1
    );

    let (status, _) = call_api(
        &test.app,
        "GET",
        &format!("/{call_id}/details"),
        &ceo_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM video_call_personal_notes WHERE call_id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(remaining, 0);

    // 4. GDPR Art. 17 erasure deletes open patient call, wipes .enc blob, and calls DeleteRoom
    let (gdpr_call_id, gdpr_room) = connected_call(&test, &case).await;
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{gdpr_call_id}/recording/request"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{gdpr_call_id}/recording/consent"),
        &case.portal_bearer,
        Some(json!({ "consent": "granted" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, rec) = upload_recording(
        &test,
        gdpr_call_id,
        &case.manager_bearer,
        "gdpr.webm",
        "video/webm",
        &synthetic_webm_bytes(),
        9,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rec}");
    let gdpr_rec_id = Uuid::parse_str(rec["id"].as_str().unwrap()).unwrap();
    let gdpr_storage_key: String =
        sqlx::query_scalar("SELECT storage_key FROM video_call_recordings WHERE id = $1")
            .bind(gdpr_rec_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    let gdpr_blob = PathBuf::from("uploads/video-recordings").join(&gdpr_storage_key);
    assert!(gdpr_blob.exists());

    // Close the synthetic active portal order seeded by patient_case so GDPR Art. 17
    // erasure is not blocked by open business rules, then run the compliance register flow.
    sqlx::query("UPDATE orders SET status = 'completed' WHERE patient_id = $1")
        .bind(case.patient)
        .execute(&test.pool)
        .await
        .unwrap();

    // Invoke GDPR Art. 17 erasure through the real compliance privacy-request register
    let create_req = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/admin/compliance/patient/{}/privacy-requests",
            case.patient
        ))
        .header(header::AUTHORIZATION, &ceo_bearer)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "request_type": "erasure",
                "source": "admin_intake",
                "reason": "Synthetic GDPR Art. 17 erasure test",
            })
            .to_string(),
        ))
        .unwrap();
    let create_resp = test.app.clone().oneshot(create_req).await.unwrap();
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let create_bytes = axum::body::to_bytes(create_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let create_body: Value = serde_json::from_slice(&create_bytes).unwrap();
    let request_id = create_body["id"].as_str().unwrap();

    let review_req = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/admin/compliance/privacy-requests/{request_id}/review"
        ))
        .header(header::AUTHORIZATION, &ceo_bearer)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "action": "approve" }).to_string()))
        .unwrap();
    let review_resp = test.app.clone().oneshot(review_req).await.unwrap();
    assert_eq!(review_resp.status(), StatusCode::OK);

    let erase_req = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/admin/compliance/privacy-requests/{request_id}/execute"
        ))
        .header(header::AUTHORIZATION, &ceo_bearer)
        .body(Body::empty())
        .unwrap();
    let erase_resp = test.app.clone().oneshot(erase_req).await.unwrap();
    assert_eq!(erase_resp.status(), StatusCode::OK);

    assert!(
        !gdpr_blob.exists(),
        "GDPR erasure must delete encrypted recording blob"
    );
    let deleted_rooms = test.livekit.calls("DeleteRoom");
    assert!(
        deleted_rooms.iter().any(|c| c["room"] == gdpr_room),
        "GDPR erasure must tear down live LiveKit room {gdpr_room}: {deleted_rooms:?}"
    );
}

#[tokio::test]
async fn call_notes_go_into_the_medical_record_and_stay_linked_to_the_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "clinical-entry").await;
    let (call_id, _room) = connected_call(&test, &case).await;
    let path = format!("/{call_id}/clinical-entries");

    sqlx::query(
        "INSERT INTO patient_clinical_narrative
             (id, patient_id, anamnese_aktuelle, beurteilung, anamnese_at, is_active)
         VALUES ($1, $2, 'Alter Befund', 'Bleibt', now() - interval '40 days', true)",
    )
    .bind(Uuid::new_v4())
    .bind(case.patient)
    .execute(&test.pool)
    .await
    .unwrap();

    for (target, text) in [
        ("complaints", "- Kopfschmerzen\n\n- Schwindel"),
        ("anamnese_aktuelle", "Seit drei Tagen Fieber"),
        ("diagnosis", "Migräne"),
    ] {
        let (status, body) = call_api(
            &test.app,
            "POST",
            &path,
            &case.manager_bearer,
            Some(json!({ "target": target, "text": text })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{target}: {body}");
    }

    let complaints: Vec<String> = sqlx::query_scalar(
        "SELECT beschreibung FROM symptome WHERE patient_id = $1 ORDER BY sort_order",
    )
    .bind(case.patient)
    .fetch_all(&test.pool)
    .await
    .unwrap();
    assert_eq!(complaints, ["Kopfschmerzen", "Schwindel"]);
    let (current, assessment): (String, String) = sqlx::query_as(
        "SELECT anamnese_aktuelle, beurteilung FROM patient_clinical_narrative
         WHERE patient_id = $1 AND is_active",
    )
    .bind(case.patient)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    let today = gmed_server::app_time::today().format("%d.%m.%Y");
    assert_eq!(
        current,
        format!("Alter Befund\n{today}: Seit drei Tagen Fieber")
    );
    assert_eq!(assessment, "Bleibt");
    let (label, certainty): (String, String) =
        sqlx::query_as("SELECT label, certainty FROM patient_diagnoses WHERE patient_id = $1")
            .bind(case.patient)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(
        (label.as_str(), certainty.as_str()),
        ("Migräne", "verdacht")
    );

    // The patient does not see it until staff release it; a save that does not
    // name the mark keeps it hidden.
    let diagnoses_path = format!("/patients/{}/diagnoses", case.patient);
    let (_, record) = api_request(
        &test.app,
        "GET",
        &format!("/patients/{}/clinical", case.patient),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(
        record["diagnoses"][0]["hidden_from_patient"], true,
        "{record}"
    );
    let id = record["diagnoses"][0]["id"].clone();
    for (hidden, visible) in [(None, false), (Some(false), true), (Some(true), false)] {
        let mut item = json!({
            "id": id, "kind": "secondary", "label": "Migräne", "certainty": "verdacht"
        });
        if let Some(hidden) = hidden {
            item["hidden_from_patient"] = json!(hidden);
        }
        let (status, body) = api_request(
            &test.app,
            "POST",
            &diagnoses_path,
            &case.manager_bearer,
            Some(json!({ "items": [item] })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, mine) = api_request(
            &test.app,
            "GET",
            "/me/clinical",
            &case.portal_bearer,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{mine}");
        assert_eq!(
            mine.to_string().contains("Migräne"),
            visible,
            "{hidden:?}: {mine}"
        );
    }

    // Readable later with the call.
    let (status, details) = call_api(
        &test.app,
        "GET",
        &format!("/{call_id}/details"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{details}");
    let targets: Vec<&str> = details["clinical_entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["target"].as_str().unwrap())
        .collect();
    assert_eq!(targets, ["complaints", "anamnese_aktuelle", "diagnosis"]);
    assert_eq!(
        details["clinical_entries"][1]["text"],
        "Seit drei Tagen Fieber"
    );

    // Audited without the text; the patient's own login has no way in.
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(new_value::text, '') || COALESCE(context::text, '')
         FROM audit_log WHERE entity_id = $1 AND action = 'video_call_clinical_entry_added'",
    )
    .bind(case.patient)
    .fetch_all(&test.pool)
    .await
    .unwrap();
    assert_eq!(audited.len(), 3);
    assert!(audited.iter().all(|row| !row.contains("Fieber")));
    let entry = json!({ "target": "complaints", "text": "X" });
    let (status, _) = call_api(
        &test.app,
        "POST",
        &path,
        &case.portal_bearer,
        Some(entry.clone()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Without an active anamnesis the text starts a new one.
    sqlx::query("UPDATE patient_clinical_narrative SET is_active = false WHERE patient_id = $1")
        .bind(case.patient)
        .execute(&test.pool)
        .await
        .unwrap();
    let (status, body) = call_api(
        &test.app,
        "POST",
        &path,
        &case.manager_bearer,
        Some(json!({ "target": "anamnese_familie", "text": "Vater: Hypertonie" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let family: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT anamnese_familie FROM patient_clinical_narrative
         WHERE patient_id = $1 AND is_active",
    )
    .bind(case.patient)
    .fetch_all(&test.pool)
    .await
    .unwrap();
    assert_eq!(family, [Some("Vater: Hypertonie".to_string())]);

    // An interpreter in the call neither writes into the record nor sees the entries.
    let tag = unique_tag("clinical-entry-int");
    let interpreter = seed_user(&test.pool, &tag, "interpreter").await;
    seed_patient_assignment(&test.pool, case.patient, interpreter, test.admin_id).await;
    sqlx::query(
        "INSERT INTO video_call_participants (call_id, user_id, invited_by)
         VALUES ($1, $2, $3)",
    )
    .bind(call_id)
    .bind(interpreter)
    .bind(case.manager)
    .execute(&test.pool)
    .await
    .unwrap();
    let bearer = sign_in(&test.pool, interpreter, "interpreter").await;
    let (status, body) = call_api(&test.app, "POST", &path, &bearer, Some(entry), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, details) = call_api(
        &test.app,
        "GET",
        &format!("/{call_id}/details"),
        &bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{details}");
    assert_eq!(details["clinical_entries"], json!([]));
}

#[tokio::test]
async fn conference_chat_requires_actual_attendance_and_preserves_the_join_boundary() {
    use gmed_server::video::lifecycle::record_join;
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-chat").await;
    let staff = seed_user(&test.pool, &unique_tag("chat-peer"), "interpreter").await;
    seed_patient_assignment(&test.pool, case.patient, staff, test.admin_id).await;
    let invited = sign_in(&test.pool, staff, "interpreter").await;
    let manager = &case.manager_bearer;
    let patient = &case.portal_bearer;
    let scope = Some(case.patient);
    let (status, body) = call_api(
        &test.app,
        "POST",
        "",
        manager,
        Some(json!({"user_ids":[case.portal,staff]})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = call_id_of(&body);
    let path = format!("/{id}/chat");
    let msg = |text: &str| Some(json!({"text":text,"client_id":Uuid::new_v4()}));
    assert_eq!(
        call_api(&test.app, "GET", &path, manager, None, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    record_join(&test.state, id, case.manager, "mgr", Utc::now())
        .await
        .unwrap();
    assert_eq!(
        call_api(&test.app, "POST", &path, &invited, msg("not joined"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let first = msg("Before patient");
    for _ in 0..2 {
        let (status, body) = call_api(&test.app, "POST", &path, manager, first.clone(), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    record_join(
        &test.state,
        id,
        case.portal,
        "patient",
        Utc::now() - chrono::Duration::minutes(5),
    )
    .await
    .unwrap();
    let (status, body) = call_api(&test.app, "GET", &path, patient, None, scope).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["thread"]["members"].as_array().unwrap().len(), 2);
    assert_eq!(body["messages"], json!([]));
    assert_eq!(
        call_api(&test.app, "POST", &path, manager, msg("Together"), None)
            .await
            .0,
        StatusCode::OK
    );
    record_join(&test.state, id, case.portal, "reconnect", Utc::now())
        .await
        .unwrap();
    let (_, list) = call_api(&test.app, "GET", "/chats", patient, None, scope).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["unread"], 1);
    let (_, body) = call_api(&test.app, "GET", &path, patient, None, scope).await;
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(body["messages"][0]["text"], "Together");
    let seq = &body["messages"][0]["seq"];
    assert_eq!(
        call_api(
            &test.app,
            "POST",
            &format!("{path}/read"),
            patient,
            Some(json!({"seq":seq})),
            scope
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (_, list) = call_api(&test.app, "GET", "/chats", patient, None, scope).await;
    assert_eq!(list["items"][0]["unread"], 0);
    let (status, res) = call_api(
        &test.app,
        "POST",
        &format!("/{id}/end"),
        manager,
        Some(json!({})),
        None,
    )
    .await;
    assert!(status.is_success(), "{res}");
    assert_eq!(
        call_api(&test.app, "POST", &path, patient, msg("After call"), scope)
            .await
            .0,
        StatusCode::OK
    );
    let (_, history) = call_api(&test.app, "GET", &path, manager, None, None).await;
    assert_eq!(history["messages"].as_array().unwrap().len(), 3);
    let (_, delta) = call_api(
        &test.app,
        "GET",
        &format!("{path}?after={seq}"),
        manager,
        None,
        None,
    )
    .await;
    assert_eq!(delta["messages"][0]["text"], "After call");
    let (_, page) = call_api(
        &test.app,
        "GET",
        &format!("{path}?before={seq}"),
        patient,
        None,
        scope,
    )
    .await;
    assert_eq!(page["messages"], json!([]));
    let stored: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT ciphertext FROM video_call_chat_messages WHERE call_id=$1")
            .bind(id)
            .fetch_all(&test.pool)
            .await
            .unwrap();
    assert_eq!(stored.len(), 3);
    assert!(
        stored
            .iter()
            .all(|v| !String::from_utf8_lossy(v).contains("Together"))
    );
    crate::video_calls_api::revoke_assignment(&test.pool, case.patient, case.manager).await;
    assert_eq!(
        call_api(&test.app, "GET", &path, manager, None, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call_api(&test.app, "POST", &path, manager, msg("revoked"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query("DELETE FROM video_calls WHERE id=$1")
        .bind(id)
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM video_call_chat_messages WHERE call_id=$1"
        )
        .bind(id)
        .fetch_one(&test.pool)
        .await
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn a_call_between_two_people_has_its_chat() {
    use gmed_server::video::lifecycle::record_join;
    let Some(test) = video_test().await else {
        return;
    };
    let mut people = Vec::new();
    for role in ["ceo", "concierge"] {
        let id = seed_user(&test.pool, &unique_tag(&format!("pair-{role}")), role).await;
        people.push((id, sign_in(&test.pool, id, role).await));
    }
    let [(ceo, ceo_bearer), (concierge, concierge_bearer)] = &people[..] else {
        unreachable!()
    };
    let (status, body) = call_api(
        &test.app,
        "POST",
        "",
        ceo_bearer,
        Some(json!({"user_ids":[concierge]})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = call_id_of(&body);
    let path = format!("/{id}/chat");
    let msg = |text: &str| Some(json!({"text":text,"client_id":Uuid::new_v4()}));
    // Nobody reads or writes before being in the call.
    let (status, _) = call_api(&test.app, "GET", &path, ceo_bearer, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    record_join(&test.state, id, *ceo, "ceo", Utc::now())
        .await
        .unwrap();
    // An empty chat of two does not fill the list of chats.
    let (status, body) = call_api(&test.app, "GET", "/chats", ceo_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"], json!([]));
    let (status, body) = call_api(
        &test.app,
        "POST",
        &path,
        ceo_bearer,
        msg("While ringing"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = call_api(&test.app, "GET", &path, concierge_bearer, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    record_join(&test.state, id, *concierge, "concierge", Utc::now())
        .await
        .unwrap();
    let (status, body) = call_api(
        &test.app,
        "POST",
        &path,
        concierge_bearer,
        msg("Answer"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for bearer in [ceo_bearer, concierge_bearer] {
        let (status, body) = call_api(&test.app, "GET", &path, bearer, None, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let texts: Vec<_> = body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(texts, ["While ringing", "Answer"]);
        let (_, body) = call_api(&test.app, "GET", "/chats", bearer, None, None).await;
        assert_eq!(body["items"].as_array().unwrap().len(), 1, "{body}");
    }
    let outsider = seed_user(&test.pool, &unique_tag("pair-other"), "ceo").await;
    let other = sign_in(&test.pool, outsider, "ceo").await;
    let (status, _) = call_api(&test.app, "GET", &path, &other, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn conference_chat_follows_portal_subscription_without_blocking_video() {
    use gmed_server::video::lifecycle::record_join;
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-tariff").await;
    let staff = seed_user(&test.pool, &unique_tag("conf-staff"), "interpreter").await;
    seed_patient_assignment(&test.pool, case.patient, staff, test.admin_id).await;
    let manager = &case.manager_bearer;
    let patient = &case.portal_bearer;
    let scope = Some(case.patient);
    let change_plan = |status: &'static str| {
        sqlx::query("UPDATE patient_service_packages SET status=$2 WHERE patient_id=$1")
            .bind(case.patient)
            .bind(status)
            .execute(&test.pool)
    };
    assert_eq!(change_plan("cancelled").await.unwrap().rows_affected(), 1);
    let (status, body) = call_api(
        &test.app,
        "POST",
        "",
        manager,
        Some(json!({"user_ids":[case.portal, staff]})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = call_id_of(&body);
    for (user, token, session) in [
        (case.manager, manager, "mgr"),
        (case.portal, patient, "patient"),
    ] {
        let (status, body) = join(&test.app, token, id).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        record_join(&test.state, id, user, session, Utc::now())
            .await
            .unwrap();
    }
    let path = format!("/{id}/chat");
    let read = format!("{path}/read");
    let msg = || Some(json!({"text":"Hello","client_id":Uuid::new_v4()}));
    let (status, group) = call_api(&test.app, "GET", &path, manager, None, None).await;
    assert_eq!(status, StatusCode::OK, "{group}");
    assert_eq!(group["thread"]["members"].as_array().unwrap().len(), 2);
    // In the running call everybody has the chat, with or without a plan.
    let (status, body) = call_api(&test.app, "POST", &path, patient, msg(), scope).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call_api(&test.app, "GET", &path, patient, None, scope).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    let (status, _) = call_api(&test.app, "GET", "/chats", patient, None, scope).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    sqlx::query("UPDATE video_calls SET ended_at = now(), end_reason = 'completed' WHERE id = $1")
        .bind(id)
        .execute(&test.pool)
        .await
        .unwrap();
    for (method, route, payload) in [
        ("GET", "/chats", None),
        ("GET", path.as_str(), None),
        ("POST", path.as_str(), msg()),
        ("POST", read.as_str(), Some(json!({"seq":1}))),
    ] {
        let (status, body) = call_api(&test.app, method, route, patient, payload, scope).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "subscription_required");
    }
    change_plan("paused").await.unwrap();
    let (status, body) = call_api(&test.app, "GET", &path, patient, None, scope).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn conference_chat_files_are_private_scanned_and_deleted_with_the_call() {
    use gmed_server::video::lifecycle::record_join;
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-files").await;
    let staff = seed_user(&test.pool, &unique_tag("file-peer"), "interpreter").await;
    seed_patient_assignment(&test.pool, case.patient, staff, test.admin_id).await;
    let absent = sign_in(&test.pool, staff, "interpreter").await;
    let manager = &case.manager_bearer;
    let patient = &case.portal_bearer;
    let (status, body) = call_api(
        &test.app,
        "POST",
        "",
        manager,
        Some(json!({"user_ids":[case.portal, staff]})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = call_id_of(&body);
    let path = format!("/{id}/chat");
    let files = format!("/api/v1/video-calls{path}/attachments");
    let content = "private synthetic note";
    let upload = |token: &str, client: Uuid, name: &str, text: &str| {
        let metadata = json!({"client_id":client, "text":text});
        let body = format!(
            "--test\r\nContent-Disposition: form-data; name=\"message\"\r\n\r\n{metadata}\r\n--test\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: text/plain\r\n\r\n{content}\r\n--test--\r\n"
        );
        test.app.clone().oneshot(
            Request::post(&files)
                .header(header::AUTHORIZATION, token)
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=test")
                .body(Body::from(body))
                .unwrap(),
        )
    };
    let download = |token: &str, seq: i64| {
        test.app.clone().oneshot(
            Request::get(format!("{files}/{seq}"))
                .header(header::AUTHORIZATION, token)
                .body(Body::empty())
                .unwrap(),
        )
    };
    record_join(&test.state, id, case.manager, "mgr", Utc::now())
        .await
        .unwrap();
    assert_eq!(
        upload(&absent, Uuid::new_v4(), "note.txt", "")
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert!(
        !upload(manager, Uuid::new_v4(), "bad.exe", "")
            .await
            .unwrap()
            .status()
            .is_success()
    );
    assert!(
        !upload(manager, Uuid::new_v4(), "mismatch.png", "")
            .await
            .unwrap()
            .status()
            .is_success()
    );
    assert_eq!(
        upload(manager, Uuid::new_v4(), "before.txt", "")
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    record_join(&test.state, id, case.portal, "pt", Utc::now())
        .await
        .unwrap();
    let client = Uuid::new_v4();
    for _ in 0..2 {
        assert_eq!(
            upload(manager, client, "analysis.txt", "caption")
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
    }
    let (_, history) = call_api(&test.app, "GET", &path, patient, None, Some(case.patient)).await;
    let messages = history["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["attachment_filename"], "analysis.txt");
    assert_eq!(messages[0]["attachment_size"], content.len());
    assert_eq!(messages[0]["text"], "caption");
    let seq = messages[0]["seq"].as_i64().unwrap();
    let stored:Vec<(i64,Vec<u8>,Vec<u8>)>=sqlx::query_as("SELECT seq,ciphertext,attachment_ciphertext FROM video_call_chat_messages WHERE call_id=$1 ORDER BY seq").bind(id).fetch_all(&test.pool).await.unwrap();
    assert_eq!(stored.len(), 2);
    assert!(!String::from_utf8_lossy(&stored[1].1).contains("analysis.txt"));
    assert!(!String::from_utf8_lossy(&stored[1].2).contains(content));
    assert_eq!(
        download(patient, stored[0].0).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        download(&absent, seq).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{id}/end"),
        manager,
        Some(json!({})),
        None,
    )
    .await;
    assert!(status.is_success());
    let response = download(patient, seq).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(
        axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap(),
        content
    );
    assert_eq!(
        upload(patient, Uuid::new_v4(), "reply.txt", "")
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let file_path = format!("{path}/attachments/{seq}");
    for token in [&absent, patient] {
        let (status, _) = call_api(&test.app, "DELETE", &file_path, token, None, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    assert_eq!(
        download(patient, seq).await.unwrap().status(),
        StatusCode::OK
    );
    let (_, before) = call_api(&test.app, "GET", &path, patient, None, Some(case.patient)).await;
    let reply = before["messages"][1]["seq"].as_i64().unwrap();
    assert_eq!(before["deletion_rev"], 0);
    let reply_path = format!("{path}/attachments/{reply}");
    for _ in 0..2 {
        let (status, _) = call_api(
            &test.app,
            "DELETE",
            &reply_path,
            patient,
            None,
            Some(case.patient),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let incremental = format!("{path}?after={reply}&deleted_after=0");
    let (_, delta) = call_api(&test.app, "GET", &incremental, manager, None, None).await;
    assert_eq!(delta["messages"], json!([]));
    assert_eq!(delta["deleted_attachments"], json!([reply]));
    assert_eq!(delta["deletion_rev"], 1);
    let (_, page) = call_api(&test.app, "GET", &path, manager, None, None).await;
    assert_eq!(page["messages"][2]["text"], "");
    assert_eq!(page["messages"][2]["attachment_deleted"], true);
    assert_eq!(
        download(manager, reply).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let (status, _) = call_api(&test.app, "DELETE", &file_path, manager, None, None).await;
    assert_eq!(status, StatusCode::OK);
    // A transport retry after deletion cannot reintroduce the bytes.
    assert!(
        upload(manager, client, "analysis.txt", "caption")
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let (_, page) = call_api(&test.app, "GET", &path, patient, None, Some(case.patient)).await;
    assert_eq!(page["messages"].as_array().unwrap().len(), 2);
    assert_eq!(page["messages"][0]["text"], "caption");
    assert_eq!(page["messages"][0]["attachment_deleted"], true);
    assert!(page["messages"][0]["attachment_filename"].is_null());
    assert!(!page.to_string().contains("analysis.txt"));
    assert_eq!(
        download(patient, seq).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM chat_attachment_sizes WHERE sender_id=$1"
        )
        .bind(case.manager)
        .fetch_one(&test.pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_log WHERE entity_id=$1 AND action='video_call_chat_attachment_deleted'")
        .bind(id).fetch_one(&test.pool).await.unwrap(), 2);
    let hidden_path = format!("{path}/attachments/{}", stored[0].0);
    assert_eq!(
        call_api(&test.app, "DELETE", &hidden_path, manager, None, None)
            .await
            .0,
        StatusCode::OK
    );
    let (_, visible_delta) = call_api(
        &test.app,
        "GET",
        &incremental,
        patient,
        None,
        Some(case.patient),
    )
    .await;
    assert_eq!(visible_delta["deleted_attachments"], json!([reply, seq]));
    sqlx::query("UPDATE patient_service_packages SET status='cancelled' WHERE patient_id=$1")
        .bind(case.patient)
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(
        call_api(
            &test.app,
            "DELETE",
            &reply_path,
            patient,
            None,
            Some(case.patient)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        download(patient, seq).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        upload(patient, Uuid::new_v4(), "blocked.txt", "")
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    sqlx::query("DELETE FROM video_calls WHERE id=$1")
        .bind(id)
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM chat_attachment_sizes WHERE sender_id=$1"
        )
        .bind(case.manager)
        .fetch_one(&test.pool)
        .await
        .unwrap(),
        0
    );
}
